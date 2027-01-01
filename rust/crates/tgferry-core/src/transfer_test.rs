//! Tests of `transfer.rs`.

use std::time::Duration;

use super::*;
use crate::backoff::RecordingSleeper;
use crate::dedupe::Dedupe;
use crate::fake::{FakeAccount, Sent};
use crate::model::{ChatKind, ContentFilter, ContentKind, Message};
use crate::plan;
use crate::resume::MemoryStore;

const OPEN: ChatId = 1;
const PROTECTED: ChatId = 2;
const TO: ChatId = 99;

fn account() -> FakeAccount {
    use ContentKind::{Photo, Text, Video};
    let mut a = FakeAccount::default();
    a.add_chat_with(
        OPEN,
        "open",
        ChatKind::Private,
        false,
        &[Text, Photo, Video],
    );
    a.add_chat_with(
        PROTECTED,
        "protected",
        ChatKind::Channel,
        true,
        &[Photo, Text],
    );
    a.add_chat_with(TO, "destination", ChatKind::Group, false, &[]);
    a
}

fn plan_of(a: &FakeAccount, chat: ChatId, filter: &ContentFilter) -> CopyPlan {
    let info = a.chats.iter().find(|c| c.id == chat).expect("chat").clone();
    let messages = a.messages.get(&chat).cloned().expect("messages");
    plan::build(&info, &messages, filter, &Dedupe::new(), false).expect("plan")
}

fn job(plan: &CopyPlan) -> Job<'_> {
    Job {
        plan,
        to: TO,
        policy: Policy::default(),
        save_every: 2,
    }
}

fn go(
    a: &mut FakeAccount,
    plan: &CopyPlan,
    store: &mut MemoryStore,
) -> Result<(Outcome, Progress), RunError> {
    run(
        &job(plan),
        a,
        store,
        &mut RecordingSleeper::default(),
        &Control::new(),
        &mut |_| {},
    )
}

#[test]
fn an_open_chat_is_forwarded_message_by_message_in_order() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    let mut store = MemoryStore::default();
    let (out, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!(out, Outcome::Finished);
    assert_eq!((p.done, p.forwarded, p.reuploaded, p.failed), (3, 3, 0, 0));
    let sent: Vec<_> = a
        .sent
        .iter()
        .map(|s| match s {
            Sent::Forwarded { messages, to, .. } => (messages.clone(), *to),
            Sent::Copied { .. } | Sent::Album { .. } => (vec![], 0),
        })
        .collect();
    assert_eq!(sent, vec![(vec![1], TO), (vec![2], TO), (vec![3], TO)]);
    assert_eq!(store.state.done.len(), 3);
}

#[test]
fn a_restricted_chat_is_copied_not_forwarded() {
    let mut a = account();
    let plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    let (_, p) = go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!((p.forwarded, p.reuploaded), (0, 2));
    assert!(matches!(
        a.sent[0],
        Sent::Copied {
            chat: PROTECTED,
            message: 1,
            to: TO,
            ..
        }
    ));
}

#[test]
fn only_the_ticked_kinds_are_moved() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::only([ContentKind::Video]));
    let (_, p) = go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!((p.total, p.forwarded), (1, 1));
    assert_eq!(
        a.sent,
        vec![Sent::Forwarded {
            from: OPEN,
            messages: vec![3],
            to: TO
        }]
    );
}

#[test]
fn a_refused_forward_falls_back_to_a_copy_and_is_remembered() {
    let mut a = account();
    // Plan the protected chat as "forward first" although it refuses: the loop must learn it.
    let mut plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    for e in &mut plan.entries {
        e.method = Method::Forward;
    }
    let (_, p) = go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!((p.forwarded, p.reuploaded), (0, 2));
    assert!(p.forward_restricted);
    assert!(a.sent.iter().all(|s| matches!(s, Sent::Copied { .. })));
}

#[test]
fn flood_wait_is_slept_and_the_item_is_not_lost() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    a.script.push_back(TransferError::FloodWait { seconds: 5 });
    let mut sleeper = RecordingSleeper::default();
    let (out, p) = run(
        &job(&plan),
        &mut a,
        &mut MemoryStore::default(),
        &mut sleeper,
        &Control::new(),
        &mut |_| {},
    )
    .expect("run");
    assert_eq!(out, Outcome::Finished);
    assert_eq!(p.done, 3);
    assert_eq!(sleeper.waits, vec![Duration::from_secs(6)]);
}

#[test]
fn a_flood_wait_too_long_pauses_with_the_state_saved() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    a.script
        .push_back(TransferError::FloodWait { seconds: 86_400 });
    let mut store = MemoryStore::default();
    let (out, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!(out, Outcome::FloodWait { seconds: 86_400 });
    assert_eq!(p.done, 0);
    assert!(store.saves >= 1);
}

/// Records how many items each save held.
#[derive(Default)]
struct SaveLog {
    inner: MemoryStore,
    held: Vec<usize>,
}

impl ResumeStore for SaveLog {
    fn load(&self) -> Result<crate::resume::State, StoreError> {
        self.inner.load()
    }

    fn save(&mut self, state: &crate::resume::State) -> Result<(), StoreError> {
        self.held.push(state.done.len());
        self.inner.save(state)
    }
}

/// The user presses pause during the wait.
struct StoppedInTheWait(bool);

impl Sleeper for StoppedInTheWait {
    fn sleep(&mut self, _: Duration) {
        self.0 = true;
    }

    fn cancelled(&self) -> bool {
        self.0
    }
}

#[test]
fn a_wait_stopped_by_the_user_saves_first_calls_nothing_more_and_loses_nothing() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    a.flood_after = Some((2, 3600));
    let mut store = SaveLog::default();
    let policy = Policy {
        max_flood_wait: Duration::from_secs(7200),
        ..Policy::default()
    };
    let long = Job {
        policy,
        save_every: 100,
        ..job(&plan)
    };
    let (out, p) = run(
        &long,
        &mut a,
        &mut store,
        &mut StoppedInTheWait(false),
        &Control::new(),
        &mut |_| {},
    )
    .expect("run");
    assert_eq!((out, p.done), (Outcome::FloodWait { seconds: 3600 }, 2));
    // The first save holds the new send key; the second is the one before the wait: both moved items were on disk
    // while it ran.
    assert_eq!(store.held.get(..2), Some(&[0, 2][..]));
    assert_eq!(a.sent.len(), 2);

    let (out, p) = run(
        &long,
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &Control::new(),
        &mut |_| {},
    )
    .expect("resume");
    assert_eq!((out, p.done, p.already), (Outcome::Finished, 3, 2));
    assert_eq!(a.sent.len(), 3);
}

#[test]
fn stop_then_resume_moves_every_item_exactly_once() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    let mut store = MemoryStore::default();
    let control = Control::new();
    let (out, p) = run(
        &job(&plan),
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |p| {
            if p.done == 2 {
                control.request_stop();
            }
        },
    )
    .expect("run");
    assert_eq!((out, p.done), (Outcome::Interrupted, 2));
    assert_eq!(store.state.done.len(), 2);

    control.clear();
    let (out, p) = run(
        &job(&plan),
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |_| {},
    )
    .expect("resume");
    assert_eq!((out, p.done), (Outcome::Finished, 3));
    // Three messages, three sends in total: nothing twice.
    assert_eq!(a.sent.len(), 3);
}

#[test]
fn expired_media_is_recorded_and_the_run_goes_on() {
    let mut a = account();
    let mut plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    // The copy of the first message downloads a file that is gone.
    plan.entries[0].items[0].expired = true;
    a.messages.get_mut(&PROTECTED).expect("chat")[0].expired = true;
    let mut store = MemoryStore::default();
    let (out, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!(out, Outcome::Finished);
    assert_eq!((p.done, p.failed), (1, 1));
    assert_eq!(store.state.failed[0].reason, "expired");
    assert_eq!(
        p.last_failure,
        Some((store.state.failed[0].message, "expired"))
    );
}

#[test]
fn a_state_for_another_destination_is_refused() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    let mut store = MemoryStore::default();
    store.state.destination = Some(1);
    let err = go(&mut a, &plan, &mut store).expect_err("mismatch");
    assert!(matches!(
        err,
        RunError::DestinationMismatch {
            saved: 1,
            requested: TO
        }
    ));
}

#[test]
fn a_fatal_error_saves_and_stops() {
    let mut a = account();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    a.script
        .push_back(TransferError::Fatal("AUTH_KEY_UNREGISTERED".into()));
    let mut store = MemoryStore::default();
    let err = go(&mut a, &plan, &mut store).expect_err("fatal");
    assert!(matches!(err, RunError::Fatal(_)));
    assert!(store.saves >= 1);
}

#[test]
fn nothing_is_ever_deleted_from_the_source() {
    let mut a = account();
    let before = a.messages.clone();
    let plan = plan_of(&a, OPEN, &ContentFilter::all());
    go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!(a.messages, before);
}

const ALBUMS: ChatId = 7;
const ALBUMS_PROTECTED: ChatId = 8;

/// A chat with: a single photo, an album of 4 (caption on the first), a single photo, an album of 10.
fn album_account(protected: bool) -> (FakeAccount, ChatId) {
    let id = if protected { ALBUMS_PROTECTED } else { ALBUMS };
    let mut a = account();
    a.add_chat_with(
        id,
        "albums",
        ChatKind::Channel,
        protected,
        &[ContentKind::Photo],
    );
    a.add_album(id, 100, 4, Some("holiday"));
    let history = a.messages.get_mut(&id).expect("chat");
    let (next, date) = history.last().map_or((1, 0), |m| (m.id + 1, m.date + 60));
    history.push(Message {
        id: next,
        unique_id: "single-2".to_owned(),
        date,
        ..history[0].clone()
    });
    a.add_album(id, 200, 10, None);
    (a, id)
}

#[test]
fn a_forwarded_album_goes_in_one_call_with_all_its_ids_in_order() {
    let (mut a, id) = album_account(false);
    let plan = plan_of(&a, id, &ContentFilter::all());
    let (out, p) = go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!(out, Outcome::Finished);
    // 4 units (single, album of 4, single, album of 10) for 17 messages: an album counts once.
    assert_eq!((p.total, p.done, p.albums, p.forwarded), (4, 4, 2, 4));
    let sent: Vec<(usize, i32)> = a
        .sent
        .iter()
        .filter_map(|s| match s {
            Sent::Forwarded { messages, .. } => Some((messages.len(), messages[0])),
            _ => None,
        })
        .collect();
    assert_eq!(sent, vec![(1, 1), (4, 2), (1, 6), (10, 7)]);
}

#[test]
fn a_copied_album_is_one_album_send_and_a_single_image_stays_a_single_copy() {
    let (mut a, id) = album_account(true);
    let plan = plan_of(&a, id, &ContentFilter::all());
    let (_, p) = go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!((p.total, p.done, p.reuploaded), (4, 4, 4));
    assert!(matches!(a.sent[0], Sent::Copied { message: 1, .. }));
    assert!(matches!(&a.sent[1], Sent::Album { items, .. } if items.len() == 4));
    assert!(matches!(a.sent[2], Sent::Copied { message: 6, .. }));
    // Telegram's album limit: ten items in one send.
    assert!(matches!(&a.sent[3], Sent::Album { items, .. } if items.len() == 10));
}

/// The transcript of what reached the destination: one line per send, album items in order with their caption.
fn transcript(sent: &[Sent]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for s in sent {
        match s {
            Sent::Copied { message, to, .. } => {
                writeln!(out, "copy #{message} -> {to}").expect("write");
            }
            Sent::Album { items, to } => {
                writeln!(out, "album -> {to}").expect("write");
                for i in items {
                    let caption = i.caption.as_deref().unwrap_or("-");
                    writeln!(out, "  #{} caption={caption}", i.message).expect("write");
                }
            }
            Sent::Forwarded { messages, to, .. } => {
                writeln!(out, "forward {messages:?} -> {to}").expect("write");
            }
        }
    }
    out
}

#[test]
fn golden_the_album_keeps_its_order_and_its_caption_on_the_same_item() {
    let mut a = account();
    a.add_chat_with(
        ALBUMS_PROTECTED,
        "albums",
        ChatKind::Channel,
        true,
        &[ContentKind::Photo],
    );
    a.add_album(ALBUMS_PROTECTED, 100, 3, Some("holiday"));
    let plan = plan_of(&a, ALBUMS_PROTECTED, &ContentFilter::all());
    go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    assert_eq!(
        transcript(&a.sent),
        "copy #1 -> 99\nalbum -> 99\n  #2 caption=holiday\n  #3 caption=-\n  #4 caption=-\n"
    );
}

#[test]
fn a_failed_item_fails_the_whole_album_and_the_next_run_sends_all_of_it() {
    let (mut a, id) = album_account(true);
    let mut plan = plan_of(&a, id, &ContentFilter::only([ContentKind::Photo]));
    plan.entries.truncate(2);
    // The second item of the album of 4 is gone from the server.
    plan.entries[1].items[1].expired = true;
    let mut store = MemoryStore::default();
    let (_, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!((p.done, p.failed), (1, 1));
    assert!(a.sent.iter().all(|s| !matches!(s, Sent::Album { .. })));
    assert_eq!(store.state.failed.len(), 4);
    assert!(!store.state.done.contains(&(id, 2)));
    // Fixed: the same state resumes at the album and sends it whole; the single is not sent twice.
    plan.entries[1].items[1].expired = false;
    let (_, p) = go(&mut a, &plan, &mut store).expect("resume");
    assert_eq!((p.done, p.already, p.albums), (2, 1, 1));
    let albums = a
        .sent
        .iter()
        .filter(|s| matches!(s, Sent::Album { items, .. } if items.len() == 4))
        .count();
    assert_eq!(albums, 1);
    assert_eq!(a.sent.len(), 2);
}

#[test]
fn a_group_cut_by_the_date_range_is_moved_whole_or_not_at_all() {
    let (mut a, id) = album_account(true);
    let info = a.chats.iter().find(|c| c.id == id).expect("chat").clone();
    let messages = a.messages.get(&id).cloned().expect("messages");
    // Single at 60 s; album of 4 at 120..300 s; single at 360 s; album of 10 from 420 s. The range starts inside
    // the first album and ends before the second: both are dropped whole, only the single between stays.
    let limits = plan::Limits {
        since: Some(150),
        until: Some(400),
        ..plan::Limits::default()
    };
    let plan = plan::build_limited(
        &info,
        &messages,
        &ContentFilter::all(),
        &Dedupe::new(),
        false,
        &limits,
    )
    .expect("plan");
    let firsts: Vec<i32> = plan.entries.iter().map(|e| e.first().id).collect();
    assert_eq!(firsts, vec![6]);
    go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
    let moved: usize = a
        .sent
        .iter()
        .map(|s| match s {
            Sent::Album { items, .. } => items.len(),
            _ => 1,
        })
        .sum();
    assert_eq!(moved as u64, plan.messages());
}

#[test]
fn a_copied_file_reports_its_bytes_between_the_items() {
    let mut a = account();
    a.report_bytes = true;
    let plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    let mut seen = Vec::new();
    run(
        &job(&plan),
        &mut a,
        &mut MemoryStore::default(),
        &mut RecordingSleeper::default(),
        &Control::new(),
        &mut |p| seen.push(p.file),
    )
    .expect("run");
    let files: Vec<_> = seen.iter().flatten().collect();
    assert!(files.iter().any(|f| !f.upload && f.done < f.total));
    assert!(files.iter().any(|f| f.upload && f.done == f.total));
    // A handled item is reported without a file.
    assert_eq!(seen.last(), Some(&None));
}

/// A run that presses stop at the first file progress `when` accepts.
fn stopped_at(
    a: &mut FakeAccount,
    plan: &CopyPlan,
    store: &mut MemoryStore,
    when: impl Fn(&FileBytes) -> bool,
) -> (Outcome, Progress) {
    a.report_bytes = true;
    let control = Control::new();
    run(
        &job(plan),
        a,
        store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |p| {
            if p.file.as_ref().is_some_and(&when) {
                control.request_stop();
            }
        },
    )
    .expect("run")
}

/// The source message ids of the single copies and of the albums' items, in send order.
fn copied_ids(a: &FakeAccount) -> Vec<i32> {
    a.sent
        .iter()
        .flat_map(|s| match s {
            Sent::Copied { message, .. } => vec![*message],
            Sent::Album { items, .. } => items.iter().map(|item| item.message).collect(),
            Sent::Forwarded { messages, .. } => messages.clone(),
        })
        .collect()
}

#[test]
fn a_stop_in_the_middle_of_a_file_sends_nothing_of_it_and_a_resume_sends_it_once() {
    // Half way down, half way up, and after the last uploaded byte but before the send.
    let points: [fn(&FileBytes) -> bool; 3] = [
        |f| !f.upload && f.done < f.total,
        |f| f.upload && f.done < f.total,
        |f| f.upload && f.done == f.total,
    ];
    for when in points {
        let mut a = account();
        let plan = plan_of(&a, PROTECTED, &ContentFilter::all());
        let mut store = MemoryStore::default();
        let (out, p) = stopped_at(&mut a, &plan, &mut store, when);
        assert_eq!(out, Outcome::Interrupted);
        assert_eq!((p.done, p.failed), (0, 0));
        assert_eq!(a.sent, Vec::new());
        assert_eq!((store.state.done.len(), store.state.failed.len()), (0, 0));
        assert!(store.saves > 0);

        let (out, p) = go(&mut a, &plan, &mut store).expect("resume");
        assert_eq!(out, Outcome::Finished);
        assert_eq!((p.done, p.already), (2, 0));
        assert_eq!(copied_ids(&a), vec![1, 2]);
    }
}

#[test]
fn a_send_already_started_is_finished_and_counted() {
    let mut a = account();
    let plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    let mut store = MemoryStore::default();
    let control = std::sync::Arc::new(Control::new());
    a.press_in_send = Some(std::sync::Arc::clone(&control));
    let (out, p) = run(
        &job(&plan),
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |_| {},
    )
    .expect("run");
    assert_eq!(out, Outcome::Interrupted);
    assert_eq!((p.done, store.state.done.len()), (1, 1));

    a.press_in_send = None;
    let (_, p) = go(&mut a, &plan, &mut store).expect("resume");
    assert_eq!((p.done, p.already), (2, 1));
    assert_eq!(copied_ids(&a), vec![1, 2]);
}

#[test]
fn a_stop_in_an_album_sends_none_of_it_and_a_resume_sends_it_whole() {
    let (mut a, id) = album_account(true);
    let plan = plan_of(&a, id, &ContentFilter::all());
    let mut store = MemoryStore::default();
    // The first item of the plan is a single photo: stop in the upload of the album after it.
    let ups = std::cell::Cell::new(0);
    let (out, p) = stopped_at(&mut a, &plan, &mut store, |f| {
        if f.upload && f.done == f.total {
            ups.set(ups.get() + 1);
        }
        ups.get() == 3
    });
    assert_eq!(out, Outcome::Interrupted);
    assert_eq!((p.done, a.sent.len()), (1, 1));

    let (out, _) = go(&mut a, &plan, &mut store).expect("resume");
    assert_eq!(out, Outcome::Finished);
    let ids = copied_ids(&a);
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!((ids.len(), unique.len()), (16, 16));
}

#[test]
fn a_send_whose_answer_was_lost_is_not_sent_again_by_the_retry() {
    for chat in [OPEN, PROTECTED] {
        let mut a = account();
        let plan = plan_of(&a, chat, &ContentFilter::all());
        a.lost_replies = 1;
        let (out, p) = go(&mut a, &plan, &mut MemoryStore::default()).expect("run");
        assert_eq!((out, p.failed), (Outcome::Finished, 0));
        let moved: Vec<i32> = a.messages[&chat].iter().map(|m| m.id).collect();
        assert_eq!(copied_ids(&a), moved);
    }
}

#[test]
fn a_copied_album_whose_answer_was_lost_is_not_sent_again() {
    let (mut a, id) = album_account(true);
    let mut plan = plan_of(&a, id, &ContentFilter::all());
    plan.entries.remove(0);
    a.lost_replies = 1;
    let mut store = MemoryStore::default();
    let (_, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!((p.done, p.failed), (3, 0));
    assert_eq!(copied_ids(&a), (2..=16).collect::<Vec<_>>());
}

#[test]
fn the_next_run_knows_a_send_whose_answer_never_came() {
    let mut a = account();
    let plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    let mut failing = plan.clone();
    failing.entries.truncate(1);
    // Accepted at the first try, no answer, and no connection for the rest of the attempts.
    a.lost_replies = 1;
    a.offline_after_loss = Policy::default().max_attempts - 1;
    let mut store = MemoryStore::default();
    let (_, p) = go(&mut a, &failing, &mut store).expect("run");
    assert_eq!((p.done, p.failed), (0, 1));
    assert_eq!(copied_ids(&a), vec![1]);

    let (_, p) = go(&mut a, &plan, &mut store).expect("resume");
    assert_eq!((p.done, p.failed), (2, 0));
    assert_eq!(copied_ids(&a), vec![1, 2]);
    let none: [Failure; 0] = [];
    assert_eq!(store.state.failed, none);
    assert_eq!(
        crate::cleanup::deletable(
            PROTECTED,
            &a.messages[&PROTECTED],
            &ContentFilter::all(),
            &store.state,
        ),
        vec![1, 2]
    );
}

#[test]
fn an_album_forwarded_in_part_is_failed_never_moved_never_deletable_and_not_sent_again() {
    let (mut a, id) = album_account(false);
    let mut plan = plan_of(&a, id, &ContentFilter::all());
    plan.entries.truncate(2);
    plan.entries.remove(0);
    a.drop_from_forwards = 1;
    let mut store = MemoryStore::default();
    let (out, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!((out, p.done, p.failed), (Outcome::Finished, 0, 1));
    assert_eq!(p.last_failure, Some((2, "partial")));
    assert_eq!(copied_ids(&a), vec![2, 3, 4]);
    let listed: Vec<_> = store
        .state
        .failed
        .iter()
        .map(|f| (f.message, f.reason.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![
            (2, "partial"),
            (3, "partial"),
            (4, "partial"),
            (5, "partial")
        ]
    );
    let deletable = |state: &crate::resume::State, a: &FakeAccount| {
        crate::cleanup::deletable(id, &a.messages[&id], &ContentFilter::all(), state)
    };
    assert_eq!(deletable(&store.state, &a), Vec::<i32>::new());

    // The next run sends none of it again and still counts it as failed, listed once.
    let (_, p) = go(&mut a, &plan, &mut store).expect("again");
    assert_eq!((p.done, p.failed), (0, 1));
    assert_eq!(a.sent.len(), 1);
    assert_eq!(store.state.failed.len(), 4);
    assert_eq!(deletable(&store.state, &a), Vec::<i32>::new());
}

#[test]
fn a_forwarded_album_whose_answer_was_lost_is_left_to_the_user() {
    // Telegram says only that it saw these ids before, not how many messages arrived.
    let (mut a, id) = album_account(false);
    let mut plan = plan_of(&a, id, &ContentFilter::all());
    plan.entries.truncate(2);
    plan.entries.remove(0);
    a.lost_replies = 1;
    let mut store = MemoryStore::default();
    let (_, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!((p.done, p.failed), (0, 1));
    assert_eq!(a.sent.len(), 1);
    assert!(store.state.done.is_empty());
}

#[test]
fn an_item_that_fails_twice_is_listed_once_and_other_failures_stay() {
    let mut a = account();
    let mut plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    for _ in 0..Policy::default().max_attempts {
        a.script
            .push_back(TransferError::Transient("network".into()));
    }
    plan.entries[1].items[0].expired = true;
    let mut store = MemoryStore::default();
    let (_, p) = go(&mut a, &plan, &mut store).expect("run 1");
    assert_eq!((p.done, p.failed), (0, 2));

    let mut again = plan;
    again.entries.truncate(1);
    again.entries[0].items[0].expired = true;
    let (_, p) = go(&mut a, &again, &mut store).expect("run 2");
    assert_eq!((p.done, p.failed), (0, 1));
    let failed = &store.state.failed;
    assert_eq!(failed.len(), 2);
    assert!(failed.contains(&Failure {
        chat: PROTECTED,
        message: 1,
        reason: "expired".to_owned(),
    }));
    assert!(failed.contains(&Failure {
        chat: PROTECTED,
        message: 2,
        reason: "expired".to_owned(),
    }));
}

#[test]
fn succeeding_removes_only_that_chat_and_message_and_keeps_order() {
    let mut a = account();
    let mut plan = plan_of(&a, PROTECTED, &ContentFilter::all());
    plan.entries.truncate(1);
    let mut store = MemoryStore::default();
    let other_chat = Failure {
        chat: OPEN,
        message: 1,
        reason: "transient".to_owned(),
    };
    let same_item = Failure {
        chat: PROTECTED,
        message: 1,
        reason: "transient".to_owned(),
    };
    let other_message = Failure {
        chat: PROTECTED,
        message: 2,
        reason: "expired".to_owned(),
    };
    store.state.failed = vec![other_chat.clone(), same_item, other_message.clone()];

    let (out, p) = go(&mut a, &plan, &mut store).expect("run");
    assert_eq!((out, p.done, p.failed), (Outcome::Finished, 1, 0));
    assert_eq!(store.state.failed, vec![other_chat, other_message]);
}

/// A state file that cannot be written once.
#[derive(Default)]
struct FailsOnce {
    inner: MemoryStore,
    failed: bool,
}

impl ResumeStore for FailsOnce {
    fn load(&self) -> Result<crate::resume::State, StoreError> {
        self.inner.load()
    }

    fn save(&mut self, state: &crate::resume::State) -> Result<(), StoreError> {
        if !std::mem::replace(&mut self.failed, true) {
            return Err(StoreError::Io {
                path: "state.json".into(),
                source: std::io::Error::other("disk full"),
            });
        }
        self.inner.save(state)
    }
}

#[test]
fn a_save_that_fails_during_a_flood_wait_stops_the_run_and_keeps_what_was_sent() {
    let mut a = account();
    let mut plan = plan_of(&a, OPEN, &ContentFilter::all());
    plan.entries.truncate(1);
    a.script.push_back(TransferError::FloodWait { seconds: 5 });
    // With the key saved already, the first save is the one before the wait.
    let mut store = FailsOnce::default();
    store.inner.state.send_key = Some(1);

    let error = run(
        &job(&plan),
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &Control::new(),
        &mut |_| {},
    )
    .expect_err("the save failed");
    assert!(matches!(error, RunError::Store(_)), "{error:?}");
    assert_eq!(a.sent.len(), 1, "sent after the wait");
    assert!(store.inner.state.done.contains(&(OPEN, 1)), "record lost");
}
