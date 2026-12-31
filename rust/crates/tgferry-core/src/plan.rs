//! The transfer plan: which messages of one chat to move, in which order, by which method. Built from data only (a dry
//! run); the same data gives the preview the user sees before pressing Start.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::dedupe::Dedupe;
use crate::model::{ALBUM_MAX, ChatInfo, ChatKind, ContentFilter, ContentStats, Message};
use crate::present::Present;

/// How one message travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Server-side forward (the source label stays); falls back to [`Method::Reupload`] when Telegram refuses.
    Forward,
    /// Download and send again as a copy, without the source label (restricted chats, or by choice).
    Reupload,
}

/// One planned unit: a single message, or an album (messages that share a `grouped_id`) that is never split.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    /// The messages of the unit, oldest first; never empty. More than one means an album.
    pub items: Vec<Message>,
    /// First method to try.
    pub method: Method,
}

impl PlanEntry {
    /// The first message of the unit (the album's anchor and the resume point).
    ///
    /// # Panics
    /// Never for an entry [`build`] made: its `items` are not empty.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "an entry is made by `build` from a non-empty unit"
    )]
    pub fn first(&self) -> &Message {
        self.items.first().expect("a plan entry has an item")
    }

    /// The unit is an album of two or more items.
    #[must_use]
    pub fn is_album(&self) -> bool {
        self.items.len() > 1
    }

    /// Bytes of all items.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|m| m.size).sum()
    }
}

/// Limits that cut the plan. A cut falls between units, never inside an album.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    /// Only units whose first message was sent at or after this time (Unix seconds).
    pub since: Option<i64>,
    /// Only units whose first message was sent at or before this time (Unix seconds).
    pub until: Option<i64>,
    /// Stop before the unit that would take the plan over this many messages.
    pub max_messages: Option<u64>,
    /// Stop before the unit that would take the plan over this many bytes.
    pub max_bytes: Option<u64>,
}

/// Why the text of a limit is not usable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LimitsError {
    /// A date is not `YYYY-MM-DD`.
    #[error("{0:?} is not a date; write it as YYYY-MM-DD")]
    BadDate(String),
    /// The range ends before it starts.
    #[error("the start date {since} is after the end date {until}")]
    SinceAfterUntil {
        /// The start as given.
        since: String,
        /// The end as given.
        until: String,
    },
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Midnight UTC (Unix seconds) at the start of a `YYYY-MM-DD` date.
fn day_start(text: &str) -> Result<i64, LimitsError> {
    let bad = || LimitsError::BadDate(text.to_owned());
    let mut parts = text.trim().splitn(3, '-');
    let mut number = |digits: usize| -> Result<i64, LimitsError> {
        let part = parts.next().ok_or_else(bad)?;
        if part.len() != digits || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        part.parse().map_err(|_| bad())
    };
    let (year, month, day) = (number(4)?, number(2)?, number(2)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let longest = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return Err(bad()),
    };
    if !(1..=longest).contains(&day) {
        return Err(bad());
    }
    Ok(days_from_civil(year, month, day) * 86_400)
}

impl Limits {
    /// Limits from user text: `since` and `until` are `YYYY-MM-DD` (UTC; `until` is inclusive, to the end of that
    /// day); an empty text counts as absent.
    ///
    /// # Errors
    /// A date that is not `YYYY-MM-DD`, or `since` after `until`.
    pub fn from_text(
        since: Option<&str>,
        until: Option<&str>,
        max_messages: Option<u64>,
        max_bytes: Option<u64>,
    ) -> Result<Self, LimitsError> {
        fn given(t: Option<&str>) -> Option<&str> {
            t.map(str::trim).filter(|t| !t.is_empty())
        }
        let (since_text, until_text) = (given(since), given(until));
        let from = since_text.map(day_start).transpose()?;
        let to = until_text
            .map(|t| day_start(t).map(|d| d + 86_399))
            .transpose()?;
        if let (Some(f), Some(u), Some(st), Some(ut)) = (from, to, since_text, until_text)
            && f > u
        {
            return Err(LimitsError::SinceAfterUntil {
                since: st.to_owned(),
                until: ut.to_owned(),
            });
        }
        Ok(Self {
            since: from,
            until: to,
            max_messages,
            max_bytes,
        })
    }

    fn admits_date(&self, date: i64) -> bool {
        self.since.is_none_or(|s| date >= s) && self.until.is_none_or(|u| date <= u)
    }
}

/// Why no plan can be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    /// Secret chats live on one device only and cannot be moved.
    #[error("secret chats cannot be moved")]
    SecretChat,
    /// No content kind is ticked.
    #[error("no content type is selected")]
    NoKinds,
}

/// The whole plan and what was left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyPlan {
    /// The method every entry starts with: the mode the preview names.
    pub mode: Method,
    /// Messages to move, in the original order (oldest first).
    pub entries: Vec<PlanEntry>,
    /// Left out: the same file already planned or moved.
    pub skipped_duplicates: u64,
    /// Left out: the file expired on the server (lost).
    pub skipped_expired: u64,
    /// Total bytes of the planned messages.
    pub bytes: u64,
    /// Left out: units after the cut of a count or size limit.
    #[serde(default)]
    pub skipped_by_limit: u64,
    /// Left out: the file is already in the destination chat (found in its recent history, not moved by this tool);
    /// an album counts all its items, and only when every one of them is there.
    #[serde(default)]
    pub skipped_present: u64,
}

impl CopyPlan {
    /// Planned messages (an album counts all its items).
    #[must_use]
    pub fn messages(&self) -> u64 {
        self.entries.iter().map(|e| count_of(e.items.len())).sum()
    }

    /// Planned albums.
    #[must_use]
    pub fn albums(&self) -> u64 {
        count_of(self.entries.iter().filter(|e| e.is_album()).count())
    }
}

/// The method a chat will use: forward, unless the chat restricts saving or the user wants copies without the label.
#[must_use]
pub fn mode_for(chat: &ChatInfo, copy_without_label: bool) -> Method {
    if chat.protected || copy_without_label {
        Method::Reupload
    } else {
        Method::Forward
    }
}

/// Plan the move of the messages of `chat` that `filter` allows. `known` holds unique ids moved by earlier runs.
///
/// Messages are taken in id order (the original order); the first message of a file wins. Messages that share a
/// `grouped_id` form one album at the place of its first message, at most [`ALBUM_MAX`] items to a unit. An expired or
/// duplicate item is left out of its album (and counted); the rest still travels together.
///
/// # Errors
/// A secret chat, or a filter with no kind.
pub fn build(
    chat: &ChatInfo,
    messages: &[Message],
    filter: &ContentFilter,
    known: &Dedupe,
    copy_without_label: bool,
) -> Result<CopyPlan, PlanError> {
    build_limited(
        chat,
        messages,
        filter,
        known,
        copy_without_label,
        &Limits::default(),
    )
}

/// [`build`] with `limits`: a date range keeps or drops a whole album by its first message; a count or size limit
/// stops before the unit that would pass it (the first unit is always taken, so a run makes progress).
///
/// # Errors
/// A secret chat, or a filter with no kind.
pub fn build_limited(
    chat: &ChatInfo,
    messages: &[Message],
    filter: &ContentFilter,
    known: &Dedupe,
    copy_without_label: bool,
    limits: &Limits,
) -> Result<CopyPlan, PlanError> {
    build_skipping(
        chat,
        messages,
        filter,
        known,
        copy_without_label,
        limits,
        &Present::default(),
    )
}

/// A plan that moves nothing.
const fn empty_plan(mode: Method) -> CopyPlan {
    CopyPlan {
        mode,
        entries: Vec::new(),
        skipped_duplicates: 0,
        skipped_expired: 0,
        bytes: 0,
        skipped_by_limit: 0,
        skipped_present: 0,
    }
}

/// Keep only the items whose unit falls inside `limits`: an album is kept or dropped whole by its first message.
/// `items` must be in id order (oldest first).
fn in_date_range<'a>(mut items: Vec<&'a Message>, limits: &Limits) -> Vec<&'a Message> {
    if limits.since.is_none() && limits.until.is_none() {
        return items;
    }
    let mut album_date: BTreeMap<i64, i64> = BTreeMap::new();
    for item in &items {
        if let Some(group) = item.grouped_id {
            album_date.entry(group).or_insert(item.date);
        }
    }
    items.retain(|item| {
        let date = item
            .grouped_id
            .and_then(|g| album_date.get(&g).copied())
            .unwrap_or(item.date);
        limits.admits_date(date)
    });
    items
}

/// [`build_limited`] that also leaves out what `present` says the destination already holds (a window of its recent
/// history, see [`crate::present`]): a file with the same unique id, or the same size and file name, and an album only
/// when every one of its members is there (a partly present album is moved whole). The count goes to
/// [`CopyPlan::skipped_present`]. Still a pure function of its arguments.
///
/// # Errors
/// A secret chat, or a filter with no kind.
pub fn build_skipping(
    chat: &ChatInfo,
    messages: &[Message],
    filter: &ContentFilter,
    known: &Dedupe,
    copy_without_label: bool,
    limits: &Limits,
    present: &Present,
) -> Result<CopyPlan, PlanError> {
    if chat.kind == ChatKind::Secret {
        return Err(PlanError::SecretChat);
    }
    if filter.is_empty() {
        return Err(PlanError::NoKinds);
    }
    let mut seen = known.clone();
    let mut plan = empty_plan(mode_for(chat, copy_without_label));
    let mut items: Vec<&Message> = messages.iter().filter(|m| filter.allows(m.kind)).collect();
    items.sort_by_key(|m| m.id);
    let items = in_date_range(items, limits);
    // An album is present only when all its members are; one that is not is moved whole.
    let mut album_present: BTreeMap<i64, bool> = BTreeMap::new();
    for item in &items {
        if let Some(group) = item.grouped_id {
            let all = album_present.entry(group).or_insert(true);
            *all &= present.holds(item);
        }
    }
    let mut units: Vec<Vec<Message>> = Vec::new();
    let mut open_albums: BTreeMap<i64, usize> = BTreeMap::new();
    for item in items {
        let at_destination = item.grouped_id.map_or_else(
            || present.holds(item),
            |g| album_present.get(&g).copied().unwrap_or(false),
        );
        if item.expired {
            plan.skipped_expired += 1;
        } else if at_destination {
            plan.skipped_present += 1;
        } else if !seen.insert(&item.unique_id) {
            plan.skipped_duplicates += 1;
        } else if let Some(at) = item
            .grouped_id
            .and_then(|g| open_albums.get(&g).copied())
            .filter(|at| units.get(*at).is_some_and(|u| u.len() < ALBUM_MAX))
        {
            if let Some(unit) = units.get_mut(at) {
                unit.push(item.clone());
            }
        } else {
            if let Some(g) = item.grouped_id {
                open_albums.insert(g, units.len());
            }
            units.push(vec![item.clone()]);
        }
    }
    let mut messages_planned = 0_u64;
    let total_units = units.len();
    for (at, unit) in units.into_iter().enumerate() {
        let entry = PlanEntry {
            items: unit,
            method: plan.mode,
        };
        let (count, bytes) = (count_of(entry.items.len()), entry.bytes());
        let over = limits
            .max_messages
            .is_some_and(|max| messages_planned + count > max)
            || limits.max_bytes.is_some_and(|max| plan.bytes + bytes > max);
        if over && !plan.entries.is_empty() {
            plan.skipped_by_limit = count_of(total_units - at);
            break;
        }
        messages_planned += count;
        plan.bytes += bytes;
        plan.entries.push(entry);
    }
    Ok(plan)
}

fn count_of(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// What the user sees before pressing Start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// Which mode applies to this chat.
    pub mode: Method,
    /// Count and size per kind of the whole chat (the tick list).
    pub kinds: ContentStats,
    /// Messages the ticked kinds would move.
    pub selected: u64,
    /// Their size in bytes.
    pub selected_bytes: u64,
    /// Ticked messages left out because the file expired.
    pub expired: u64,
    /// Ticked messages left out because the same file is already moved or planned.
    pub duplicates: u64,
    /// Of `selected`, the albums (each of 2 or more items) that travel as one unit.
    pub albums: u64,
    /// Messages inside those albums.
    pub album_items: u64,
    /// Units left out by a count or size limit.
    pub skipped_by_limit: u64,
    /// Ticked messages left out because the destination chat already holds the file (see [`CopyPlan::skipped_present`]).
    #[serde(default)]
    pub at_destination: u64,
}

/// The preview of moving `messages` of `chat`; reads nothing from Telegram.
///
/// # Errors
/// A secret chat.
pub fn preview(
    chat: &ChatInfo,
    messages: &[Message],
    filter: &ContentFilter,
    known: &Dedupe,
    copy_without_label: bool,
) -> Result<Preview, PlanError> {
    preview_limited(
        chat,
        messages,
        filter,
        known,
        copy_without_label,
        &Limits::default(),
    )
}

/// [`preview`] with `limits`: the counts are those of the limited plan; `kinds` still counts the whole chat.
///
/// # Errors
/// A secret chat.
pub fn preview_limited(
    chat: &ChatInfo,
    messages: &[Message],
    filter: &ContentFilter,
    known: &Dedupe,
    copy_without_label: bool,
    limits: &Limits,
) -> Result<Preview, PlanError> {
    preview_skipping(
        chat,
        messages,
        filter,
        known,
        copy_without_label,
        limits,
        &Present::default(),
    )
}

/// [`preview_limited`] that also leaves out what the destination already holds ([`build_skipping`]).
///
/// A filter with no kind is not refused here: the counts per kind are what the user ticks from, and the selection is
/// then empty. Only a plan to run ([`build_skipping`]) needs a kind.
///
/// # Errors
/// A secret chat.
pub fn preview_skipping(
    chat: &ChatInfo,
    messages: &[Message],
    filter: &ContentFilter,
    known: &Dedupe,
    copy_without_label: bool,
    limits: &Limits,
    present: &Present,
) -> Result<Preview, PlanError> {
    let plan = if filter.is_empty() && chat.kind != ChatKind::Secret {
        empty_plan(mode_for(chat, copy_without_label))
    } else {
        build_skipping(
            chat,
            messages,
            filter,
            known,
            copy_without_label,
            limits,
            present,
        )?
    };
    let mut kinds = ContentStats::default();
    for m in messages {
        kinds.add(m.kind, m.size);
    }
    Ok(Preview {
        mode: plan.mode,
        kinds,
        selected: plan.messages(),
        selected_bytes: plan.bytes,
        skipped_by_limit: plan.skipped_by_limit,
        expired: plan.skipped_expired,
        duplicates: plan.skipped_duplicates,
        at_destination: plan.skipped_present,
        albums: plan.albums(),
        album_items: plan
            .entries
            .iter()
            .filter(|e| e.is_album())
            .map(|e| count_of(e.items.len()))
            .sum(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChatId, ContentKind};
    use crate::traits::Account;

    fn chat(id: ChatId, kind: ChatKind, protected: bool) -> ChatInfo {
        ChatInfo {
            id,
            title: format!("chat {id}"),
            username: None,
            kind,
            protected,
            content: ContentStats::default(),
            member: true,
            deleted: false,
            pinned: false,
        }
    }

    fn msg(chat: ChatId, id: i32, uid: &str, kind: ContentKind, expired: bool) -> Message {
        Message {
            chat,
            id,
            unique_id: uid.to_owned(),
            kind,
            size: 10,
            expired,
            grouped_id: None,
            date: 0,
            caption: None,
            file_name: None,
        }
    }

    fn photo(id: i32, uid: &str) -> Message {
        msg(1, id, uid, ContentKind::Photo, false)
    }

    #[test]
    fn plan_keeps_the_original_order_and_skips_duplicates_and_expired() {
        let messages = vec![
            photo(5, "b"),
            photo(2, "a"),
            msg(1, 9, "x", ContentKind::Photo, true),
            photo(7, "a"),
        ];
        let plan = build(
            &chat(1, ChatKind::Private, false),
            &messages,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
        )
        .expect("plan");
        let order: Vec<i32> = plan.entries.iter().map(|e| e.first().id).collect();
        assert_eq!(order, vec![2, 5]);
        assert_eq!(plan.mode, Method::Forward);
        assert_eq!(
            (plan.skipped_duplicates, plan.skipped_expired, plan.bytes),
            (1, 1, 20)
        );
    }

    #[test]
    fn only_the_ticked_kinds_are_planned_and_text_and_media_stay_in_order() {
        let messages = vec![
            msg(1, 1, "1", ContentKind::Text, false),
            msg(1, 2, "2", ContentKind::Photo, false),
            msg(1, 3, "3", ContentKind::Video, false),
            msg(1, 4, "4", ContentKind::Text, false),
            msg(1, 5, "5", ContentKind::Document, false),
        ];
        let c = chat(1, ChatKind::Group, false);
        let ids = |f: &ContentFilter| -> Vec<i32> {
            build(&c, &messages, f, &Dedupe::new(), false)
                .expect("plan")
                .entries
                .iter()
                .map(|e| e.first().id)
                .collect()
        };
        assert_eq!(ids(&ContentFilter::all()), vec![1, 2, 3, 4, 5]);
        assert_eq!(
            ids(&ContentFilter::only([
                ContentKind::Photo,
                ContentKind::Text
            ])),
            vec![1, 2, 4]
        );
        assert_eq!(
            ids(&ContentFilter::only([ContentKind::Audio])),
            Vec::<i32>::new()
        );
    }

    #[test]
    fn restricted_chats_and_the_toggle_pick_copy_otherwise_forward() {
        let open = chat(1, ChatKind::Private, false);
        let restricted = chat(2, ChatKind::Channel, true);
        assert_eq!(mode_for(&open, false), Method::Forward);
        assert_eq!(mode_for(&open, true), Method::Reupload);
        assert_eq!(mode_for(&restricted, false), Method::Reupload);
        let plan = build(
            &restricted,
            &[photo(1, "a")],
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
        )
        .expect("plan");
        assert!(plan.entries.iter().all(|e| e.method == Method::Reupload));
    }

    #[test]
    fn secret_chats_and_an_empty_filter_are_refused() {
        let secret = chat(3, ChatKind::Secret, false);
        assert_eq!(
            build(&secret, &[], &ContentFilter::all(), &Dedupe::new(), false),
            Err(PlanError::SecretChat)
        );
        assert_eq!(
            build(
                &chat(1, ChatKind::Private, false),
                &[],
                &ContentFilter::only([]),
                &Dedupe::new(),
                false
            ),
            Err(PlanError::NoKinds)
        );
    }

    #[test]
    fn a_preview_with_no_kind_still_counts_the_chat_so_the_user_can_tick() {
        let p = preview(
            &chat(1, ChatKind::Private, false),
            &[photo(1, "a"), photo(2, "b")],
            &ContentFilter::only([]),
            &Dedupe::new(),
            false,
        )
        .expect("counts");
        assert_eq!(p.kinds.get(ContentKind::Photo).count, 2);
        assert_eq!((p.selected, p.selected_bytes, p.albums), (0, 0, 0));
    }

    #[test]
    fn ids_moved_by_an_earlier_run_are_skipped() {
        let mut known = Dedupe::new();
        known.insert("a");
        let plan = build(
            &chat(1, ChatKind::Private, false),
            &[photo(1, "a"), photo(2, "b")],
            &ContentFilter::all(),
            &known,
            false,
        )
        .expect("plan");
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(plan.entries[0].first().unique_id, "b");
    }

    #[test]
    fn the_preview_counts_every_kind_and_the_selection_and_names_the_mode() {
        let messages = vec![
            msg(1, 1, "1", ContentKind::Text, false),
            photo(2, "2"),
            msg(1, 3, "3", ContentKind::Video, false),
        ];
        let p = preview(
            &chat(2, ChatKind::Channel, true),
            &messages,
            &ContentFilter::only([ContentKind::Photo, ContentKind::Video]),
            &Dedupe::new(),
            false,
        )
        .expect("preview");
        assert_eq!(p.mode, Method::Reupload);
        assert_eq!(p.kinds.total(), 3);
        assert_eq!((p.selected, p.selected_bytes), (2, 20));
        assert_eq!((p.albums, p.album_items), (0, 0));
    }

    /// `count` photos of one album, ids from `first`, one minute apart from `date`.
    fn album(group: i64, first: i32, count: i32, date: i64) -> Vec<Message> {
        (0..count)
            .map(|n| Message {
                grouped_id: Some(group),
                date: date + i64::from(n) * 60,
                ..photo(first + n, &format!("g{group}-{n}"))
            })
            .collect()
    }

    fn plan_of(messages: &[Message], limits: &Limits) -> CopyPlan {
        build_limited(
            &chat(1, ChatKind::Private, false),
            messages,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
            limits,
        )
        .expect("plan")
    }

    fn shape(plan: &CopyPlan) -> Vec<Vec<i32>> {
        plan.entries
            .iter()
            .map(|e| e.items.iter().map(|m| m.id).collect())
            .collect()
    }

    #[test]
    fn an_album_of_four_and_a_single_image_are_two_units_in_order() {
        let mut messages = album(7, 2, 4, 1000);
        messages.insert(0, photo(1, "single"));
        let plan = plan_of(&messages, &Limits::default());
        assert_eq!(shape(&plan), vec![vec![1], vec![2, 3, 4, 5]]);
        assert_eq!((plan.messages(), plan.albums()), (5, 1));
        assert!(!plan.entries[0].is_album() && plan.entries[1].is_album());
    }

    #[test]
    fn an_album_of_ten_stays_whole_and_a_longer_run_is_chunked_at_the_telegram_limit() {
        let plan = plan_of(&album(7, 1, 10, 0), &Limits::default());
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(plan.entries[0].items.len(), 10);
        let plan = plan_of(&album(8, 1, 12, 0), &Limits::default());
        assert_eq!(
            shape(&plan).iter().map(Vec::len).collect::<Vec<_>>(),
            [10, 2]
        );
    }

    #[test]
    fn an_album_split_by_other_messages_still_travels_together_at_its_first_place() {
        let mut messages = album(7, 1, 2, 0);
        messages.push(photo(3, "x"));
        messages.extend(album(7, 4, 1, 0).into_iter().map(|m| Message {
            unique_id: "late".to_owned(),
            ..m
        }));
        let plan = plan_of(&messages, &Limits::default());
        assert_eq!(shape(&plan), vec![vec![1, 2, 4], vec![3]]);
    }

    #[test]
    fn a_date_range_keeps_or_drops_a_whole_album_by_its_first_message() {
        // Album A: 1000, 1060, 1120, 1180. Album B: 5000.. . The range starts inside A and ends inside B.
        let mut messages = album(1, 1, 4, 1000);
        messages.extend(album(2, 5, 4, 5000));
        let inside_b = Limits {
            since: Some(1060),
            until: Some(5060),
            ..Limits::default()
        };
        assert_eq!(
            shape(&plan_of(&messages, &inside_b)),
            vec![vec![5, 6, 7, 8]]
        );
        let from_a = Limits {
            since: Some(1000),
            until: Some(1060),
            ..Limits::default()
        };
        assert_eq!(shape(&plan_of(&messages, &from_a)), vec![vec![1, 2, 3, 4]]);
    }

    #[test]
    fn a_duplicate_outside_the_date_range_does_not_hide_one_inside_it() {
        let mut messages = vec![
            Message {
                date: 100,
                ..photo(1, "u1")
            },
            Message {
                date: 200,
                ..photo(2, "u1")
            },
        ];
        let limits = Limits {
            since: Some(150),
            ..Limits::default()
        };
        let plan = plan_of(&messages, &limits);
        assert_eq!(shape(&plan), vec![vec![2]]);
        assert_eq!(plan.skipped_duplicates, 0);

        // A second copy inside the range is still counted as a duplicate; one after `until` is not.
        messages.push(Message {
            date: 250,
            ..photo(3, "u1")
        });
        messages.push(Message {
            date: 400,
            ..photo(4, "u1")
        });
        let bounded = Limits {
            since: Some(150),
            until: Some(300),
            ..Limits::default()
        };
        let plan = plan_of(&messages, &bounded);
        assert_eq!(shape(&plan), vec![vec![2]]);
        assert_eq!(plan.skipped_duplicates, 1);
    }

    #[test]
    fn an_album_stays_a_unit_and_is_not_hidden_by_an_out_of_range_twin() {
        // Album 1 starts before `since` (100, 160), so it is dropped whole even though item 2 is after `since`.
        // Album 2 starts inside the range (200, 260), so it is kept whole even though item 4 is after `until`,
        // and item 3 shares its unique id with item 2 of the dropped album.
        let mut messages = album(1, 1, 2, 100);
        let mut second = album(2, 3, 2, 200);
        second[0].unique_id.clone_from(&messages[1].unique_id);
        messages.extend(second);
        let limits = Limits {
            since: Some(150),
            until: Some(220),
            ..Limits::default()
        };
        let plan = plan_of(&messages, &limits);
        assert_eq!(shape(&plan), vec![vec![3, 4]]);
        assert_eq!(plan.skipped_duplicates, 0);

        // An out-of-range single message must not hide a member of an in-range album either.
        let earlier = Message {
            date: 100,
            ..photo(1, "g2-0")
        };
        let mut with_single = vec![earlier];
        with_single.extend(album(2, 2, 2, 200));
        let plan = plan_of(&with_single, &limits);
        assert_eq!(shape(&plan), vec![vec![2, 3]]);
        assert_eq!(plan.skipped_duplicates, 0);
    }

    #[test]
    fn a_count_or_size_limit_cuts_between_albums_never_inside() {
        let mut messages = album(1, 1, 4, 0);
        messages.extend(album(2, 5, 4, 0));
        messages.push(photo(9, "tail"));
        let by_count = Limits {
            max_messages: Some(6),
            ..Limits::default()
        };
        let plan = plan_of(&messages, &by_count);
        assert_eq!(shape(&plan), vec![vec![1, 2, 3, 4]]);
        assert_eq!(plan.skipped_by_limit, 2);
        let by_size = Limits {
            max_bytes: Some(85),
            ..Limits::default()
        };
        assert_eq!(shape(&plan_of(&messages, &by_size)).len(), 2);
        // An album bigger than the limit is still taken alone: the run must make progress.
        let tiny = Limits {
            max_messages: Some(1),
            ..Limits::default()
        };
        assert_eq!(shape(&plan_of(&messages, &tiny)), vec![vec![1, 2, 3, 4]]);
    }

    #[test]
    fn an_expired_or_duplicate_item_leaves_its_album_and_the_rest_stays_together() {
        let mut messages = album(1, 1, 3, 0);
        messages[1].expired = true;
        let plan = plan_of(&messages, &Limits::default());
        assert_eq!(shape(&plan), vec![vec![1, 3]]);
        assert_eq!(plan.skipped_expired, 1);
    }

    #[test]
    fn the_preview_counts_an_album_once_and_its_items_as_files() {
        let mut messages = album(1, 1, 4, 0);
        messages.push(photo(5, "single"));
        let p = preview(
            &chat(1, ChatKind::Private, false),
            &messages,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
        )
        .expect("preview");
        assert_eq!((p.selected, p.albums, p.album_items), (5, 1, 4));
    }

    const DEST: ChatId = 9;

    /// The plan of `source` into a destination chat that already holds `at_destination`, read through the fake client
    /// the way a run reads it.
    fn plan_into(
        source: &[Message],
        at_destination: Vec<Message>,
    ) -> (CopyPlan, crate::fake::FakeAccount) {
        let mut account = crate::fake::FakeAccount::default();
        account.messages.insert(DEST, at_destination);
        let present = crate::present::read(&mut account, DEST).expect("destination window");
        let plan = build_skipping(
            &chat(1, ChatKind::Private, false),
            source,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
            &Limits::default(),
            &present,
        )
        .expect("plan");
        (plan, account)
    }

    /// A file of the source with a name and a size, and the message of the same file in the destination.
    fn document(chat: ChatId, id: i32, uid: &str, name: &str) -> Message {
        Message {
            chat,
            kind: ContentKind::Document,
            size: 500,
            file_name: Some(name.to_owned()),
            ..msg(chat, id, uid, ContentKind::Document, false)
        }
    }

    #[test]
    fn a_file_with_the_same_unique_id_in_the_destination_is_skipped() {
        let source = [photo(1, "a"), photo(2, "b")];
        let (plan, _) = plan_into(&source, vec![msg(DEST, 40, "a", ContentKind::Photo, false)]);
        assert_eq!(shape(&plan), vec![vec![2]]);
        assert_eq!((plan.skipped_present, plan.skipped_duplicates), (1, 0));
    }

    #[test]
    fn a_re_uploaded_copy_with_a_new_id_is_found_by_size_and_name() {
        let source = [
            document(1, 1, "doc:1", "a.pdf"),
            document(1, 2, "doc:2", "b.pdf"),
            document(1, 3, "doc:3", "c.pdf"),
        ];
        let at_destination = vec![
            document(DEST, 10, "doc:77", "a.pdf"),
            // Same name, another size: not the same file.
            Message {
                size: 501,
                ..document(DEST, 11, "doc:78", "b.pdf")
            },
        ];
        let (plan, _) = plan_into(&source, at_destination);
        assert_eq!(shape(&plan), vec![vec![2], vec![3]]);
        assert_eq!(plan.skipped_present, 1);
    }

    #[test]
    fn an_album_is_skipped_only_when_every_member_is_in_the_destination() {
        let mut source = album(7, 1, 3, 0);
        source.push(photo(4, "single"));
        let mut copies: Vec<Message> = album(7, 20, 3, 0)
            .into_iter()
            .map(|m| Message { chat: DEST, ..m })
            .collect();
        // Every member there: the album is skipped, the single still moves.
        let (plan, _) = plan_into(&source, copies.clone());
        assert_eq!(shape(&plan), vec![vec![4]]);
        assert_eq!(plan.skipped_present, 3);
        // One member missing: the whole album moves again, nothing of it is counted as present.
        copies.pop();
        let (plan, _) = plan_into(&source, copies);
        assert_eq!(shape(&plan), vec![vec![1, 2, 3], vec![4]]);
        assert_eq!(plan.skipped_present, 0);
    }

    #[test]
    fn an_empty_destination_skips_nothing() {
        let source = [photo(1, "a"), photo(2, "b")];
        let (plan, account) = plan_into(&source, Vec::new());
        assert_eq!((plan.messages(), plan.skipped_present), (2, 0));
        assert_eq!(account.calls.recent_messages, 1);
    }

    #[test]
    fn only_the_newest_window_of_the_destination_is_read() {
        let mut account = crate::fake::FakeAccount::default();
        let history: Vec<Message> = (1..=5)
            .map(|n| msg(DEST, n, &format!("u{n}"), ContentKind::Photo, false))
            .collect();
        account.messages.insert(DEST, history);
        let window = account.recent_messages(DEST, 2).expect("window");
        assert_eq!(window.iter().map(|m| m.id).collect::<Vec<_>>(), [4, 5]);
        // A window wider than the history is the whole history.
        let window = account.recent_messages(DEST, 2000).expect("window");
        assert_eq!(window.len(), 5);
    }

    #[test]
    fn the_preview_counts_what_the_destination_already_holds() {
        let source = [photo(1, "a"), photo(2, "b"), photo(3, "c")];
        let present = Present::from_messages(&[msg(DEST, 5, "b", ContentKind::Photo, false)]);
        let p = preview_skipping(
            &chat(1, ChatKind::Private, false),
            &source,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
            &Limits::default(),
            &present,
        )
        .expect("preview");
        assert_eq!((p.selected, p.at_destination, p.duplicates), (2, 1, 0));
        // Without a window the old preview is unchanged.
        let p = preview(
            &chat(1, ChatKind::Private, false),
            &source,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
        )
        .expect("preview");
        assert_eq!((p.selected, p.at_destination), (3, 0));
    }

    #[test]
    fn dates_become_utc_seconds_and_until_runs_to_the_end_of_its_day() {
        let l = Limits::from_text(Some("1970-01-02"), Some("2024-02-29"), Some(3), None)
            .expect("limits");
        assert_eq!(l.since, Some(86_400));
        // 2024-02-29 00:00 UTC is 1_709_164_800.
        assert_eq!(l.until, Some(1_709_164_800 + 86_399));
        assert_eq!((l.max_messages, l.max_bytes), (Some(3), None));
        let same_day = Limits::from_text(Some("2024-02-29"), Some("2024-02-29"), None, None)
            .expect("same day");
        assert_eq!(
            same_day.until.map(|u| u - same_day.since.unwrap_or(0)),
            Some(86_399)
        );
        assert_eq!(
            Limits::from_text(Some(" "), None, None, None).expect("blank"),
            Limits::default()
        );
    }

    #[test]
    fn a_bad_date_or_a_backwards_range_is_refused() {
        for bad in [
            "2024-13-01",
            "2023-02-29",
            "2024-2-1",
            "yesterday",
            "2024-01",
            "2024-01-01-01",
        ] {
            assert_eq!(
                Limits::from_text(Some(bad), None, None, None),
                Err(LimitsError::BadDate(bad.to_owned())),
                "{bad}"
            );
        }
        let err = Limits::from_text(Some("2024-03-02"), Some("2024-03-01"), None, None)
            .expect_err("backwards");
        assert!(matches!(err, LimitsError::SinceAfterUntil { .. }));
        assert!(err.to_string().contains("2024-03-02"));
    }

    #[test]
    fn the_preview_counts_only_the_range_and_still_lists_the_whole_chat() {
        let mut messages = Vec::new();
        for (id, day) in [(1, 1), (2, 2), (3, 3)] {
            let mut m = photo(id, &format!("u{id}"));
            m.date = day * 86_400 + 100;
            messages.push(m);
        }
        let limits =
            Limits::from_text(Some("1970-01-02"), Some("1970-01-02"), None, None).expect("limits");
        let p = preview_limited(
            &chat(1, ChatKind::Private, false),
            &messages,
            &ContentFilter::all(),
            &Dedupe::new(),
            false,
            &limits,
        )
        .expect("preview");
        assert_eq!((p.selected, p.selected_bytes), (1, 10));
        assert_eq!(p.kinds.get(ContentKind::Photo).count, 3);
    }
}
