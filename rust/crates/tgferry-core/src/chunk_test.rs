//! Tests of `chunk.rs`.

use std::collections::BTreeSet;

use super::*;
use crate::backoff::RecordingSleeper;
use crate::fake::{FakeAccount, Sent};
use crate::model::{ChatInfo, ChatKind, ContentKind};
use crate::resume::MemoryStore;

const SRC: ChatId = 1;
const TO: ChatId = 99;

#[test]
fn a_fatal_error_while_the_destination_is_read_fails_the_run_and_sends_nothing() {
    let mut a = account(3);
    a.script
        .push_back(TransferError::Fatal("CHAT_ADMIN_REQUIRED".to_owned()));
    let source = src(&a);
    let query = everything();
    let mut store = MemoryStore::default();
    let error = run(
        &job(&source, &query, 20),
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &Control::new(),
        &mut |_| {},
    )
    .expect_err("fatal");
    assert!(
        matches!(&error, ChunkError::Call(TransferError::Fatal(m)) if m == "CHAT_ADMIN_REQUIRED"),
        "{error:?}"
    );
    assert!(a.sent.is_empty());
    assert!(a.script.is_empty());
}

fn account(photos: usize) -> FakeAccount {
    let mut a = FakeAccount::default();
    a.add_chat(SRC, "source", ChatKind::Group, false, photos);
    a.add_chat(TO, "destination", ChatKind::Group, false, 0);
    a
}

fn job<'a>(source: &'a ChatInfo, query: &'a Query, page_size: usize) -> ChunkJob<'a> {
    ChunkJob {
        source,
        to: TO,
        query,
        page_size,
        copy_without_label: false,
        policy: Policy::default(),
        restart: false,
    }
}

fn src(a: &FakeAccount) -> ChatInfo {
    a.chats
        .iter()
        .find(|c| c.id == SRC)
        .expect("source")
        .clone()
}

fn everything() -> Query {
    Query::of_kinds(ContentFilter::all())
}

fn go(
    a: &mut FakeAccount,
    query: &Query,
    page: usize,
    store: &mut MemoryStore,
    control: &Control,
) -> (Outcome, Progress, ChunkStats) {
    let source = src(a);
    let j = job(&source, query, page);
    run(
        &j,
        a,
        store,
        &mut RecordingSleeper::default(),
        control,
        &mut |_| {},
    )
    .expect("run")
}

fn forwarded(a: &FakeAccount) -> Vec<MessageId> {
    a.sent
        .iter()
        .flat_map(|s| match s {
            Sent::Forwarded { messages, .. } => messages.clone(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn a_search_picks_by_text_dates_and_kind_and_never_lists_the_chat() {
    let mut a = account(0);
    a.add_chat_with(
        2,
        "mixed",
        ChatKind::Group,
        false,
        &[
            ContentKind::Photo,
            ContentKind::Video,
            ContentKind::Photo,
            ContentKind::Photo,
        ],
    );
    if let Some(history) = a.messages.get_mut(&2) {
        history[0].caption = Some("Holiday in Lviv".to_owned());
        history[2].caption = Some("holiday at home".to_owned());
        history[3].caption = Some("work".to_owned());
    }
    let query = Query {
        filter: ContentFilter::only([ContentKind::Photo]),
        since: Some(120),
        until: Some(3 * 60),
        text: Some("HOLIDAY".to_owned()),
    };
    let page = a.messages_page(2, &query, None, 10).expect("page");
    // Message 1 is before `since`, 2 is a video, 3 matches, 4 is after `until`.
    assert_eq!(page.messages.iter().map(|m| m.id).collect::<Vec<_>>(), [3]);
    assert_eq!(page.next, None);
    assert_eq!((a.calls.search_pages, a.calls.history), (1, 0));
}

#[test]
fn a_page_says_where_the_next_one_starts() {
    let a = account(7);
    let history = a.messages.get(&SRC).expect("history");
    let first = page_after(history, &everything(), None, 3);
    assert_eq!(first.messages.len(), 3);
    assert_eq!(first.next, Some(3));
    let last = page_after(history, &everything(), Some(4), 3);
    assert_eq!(
        last.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        [5, 6, 7]
    );
    assert_eq!(last.next, None);
}

#[test]
fn a_big_chat_is_copied_page_by_page_in_bounded_memory() {
    let mut a = account(200_000);
    let mut store = MemoryStore::default();
    let (outcome, progress, stats) = go(&mut a, &everything(), 500, &mut store, &Control::new());
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(progress.done, 200_000);
    assert_eq!(progress.chunk, 400);
    assert_eq!(forwarded(&a).len(), 200_000);
    assert!(stats.max_resident <= 500, "held {}", stats.max_resident);
    assert_eq!(stats.pages, 400);
    // The source was only asked for pages, never listed whole.
    assert_eq!(a.calls.history, 0);
}

#[test]
fn a_stopped_run_resumes_from_its_cursor_and_copies_nothing_twice() {
    let mut a = account(300);
    let mut store = MemoryStore::default();
    let control = Control::new();
    let query = everything();
    let source = src(&a);
    let j = job(&source, &query, 40);
    let (outcome, first, _) = run(
        &j,
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |p| {
            if p.done >= 100 {
                control.request_stop();
            }
        },
    )
    .expect("first run");
    assert_eq!(outcome, Outcome::Interrupted);
    assert!(first.done >= 100 && first.done < 300);
    let cursor = store.state.cursor.clone().expect("a cursor was saved");
    assert!(cursor.after > 0 && cursor.after <= i32::try_from(first.done).expect("small"));

    let (outcome, second, stats) = go(&mut a, &query, 40, &mut store, &Control::new());
    assert_eq!(outcome, Outcome::Finished);
    // The second run starts at the cursor: it reads fewer pages than a whole run and moves only the rest.
    assert!(stats.pages < 8, "pages {}", stats.pages);
    let ids = forwarded(&a);
    let unique: BTreeSet<_> = ids.iter().collect();
    assert_eq!(ids.len(), 300, "every message once");
    assert_eq!(unique.len(), 300, "no message twice");
    assert_eq!(first.done + second.done, 300);
}

#[test]
fn a_cursor_of_another_query_is_ignored() {
    let mut a = account(60);
    let mut store = MemoryStore::default();
    let (_, _, _) = go(&mut a, &everything(), 20, &mut store, &Control::new());
    assert!(store.state.cursor.is_some());
    let other = Query {
        text: Some("x".to_owned()),
        ..everything()
    };
    let (_, progress, stats) = go(&mut a, &other, 20, &mut store, &Control::new());
    assert_eq!((progress.total, stats.pages), (0, 1));
}

#[test]
fn an_album_is_never_split_between_two_pages() {
    let mut a = account(18);
    a.add_album(SRC, 7, 6, None);
    a.add_chat(5, "x", ChatKind::Group, false, 0);
    let mut store = MemoryStore::default();
    // 18 photos, then an album of 6 (ids 19..=24); a page of 20 ends inside it.
    let (outcome, progress, _) = go(&mut a, &everything(), 20, &mut store, &Control::new());
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(progress.done, 19, "18 photos and one album");
    assert_eq!(progress.albums, 1);
    let albums: Vec<_> = a
        .sent
        .iter()
        .filter_map(|s| match s {
            Sent::Forwarded { messages, .. } if messages.len() > 1 => Some(messages.len()),
            _ => None,
        })
        .collect();
    assert_eq!(albums, [6]);
}

/// The old way, for the memory comparison written in the backlog item: `/usr/bin/time -v cargo test ... --ignored`.
#[test]
#[ignore = "a measurement, not a check"]
fn whole_plan_of_a_big_chat_for_the_memory_comparison() {
    let mut a = account(100_000);
    let info = src(&a);
    let all = a.messages(SRC).expect("all");
    let plan =
        plan::build(&info, &all, &ContentFilter::all(), &Dedupe::new(), false).expect("plan");
    let job = Job {
        plan: &plan,
        to: TO,
        policy: Policy::default(),
        save_every: 5_000,
    };
    let (outcome, _) = transfer::run(
        &job,
        &mut a,
        &mut MemoryStore::default(),
        &mut RecordingSleeper::default(),
        &Control::new(),
        &mut |_| {},
    )
    .expect("run");
    assert_eq!(outcome, Outcome::Finished);
}

#[test]
fn a_dry_run_counts_by_pages_and_moves_nothing() {
    let a_account = account(2_000);
    let mut a = a_account.clone();
    let store = MemoryStore::default();
    let query = everything();
    let source = src(&a_account);
    let found = survey(
        &job(&source, &query, 300),
        &mut a,
        &store,
        &mut RecordingSleeper::default(),
    )
    .expect("survey");
    assert_eq!(found.messages, 2_000);
    assert!(found.stats.max_resident <= 300);
    assert_eq!(a.sent.len(), 0);
    assert!(store.state.cursor.is_none());
}

#[test]
fn a_failed_page_fetch_is_waited_out_and_nothing_is_copied_twice() {
    let mut a = account(50);
    a.search_script = [
        TransferError::FloodWait { seconds: 30 },
        TransferError::Transient("net".into()),
    ]
    .into();
    let source = src(&a);
    let query = everything();
    let mut sleeper = RecordingSleeper::default();
    let (outcome, _, _) = run(
        &job(&source, &query, MIN_PAGE),
        &mut a,
        &mut MemoryStore::default(),
        &mut sleeper,
        &Control::new(),
        &mut |_| {},
    )
    .expect("run");
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(sleeper.waits.len(), 2);
    let moved = forwarded(&a);
    assert_eq!(moved.len(), 50);
    assert_eq!(moved.iter().collect::<BTreeSet<_>>().len(), 50);
}

#[test]
fn a_page_flood_wait_above_the_cap_pauses_the_run_and_keeps_the_cursor() {
    let mut a = account(50);
    let query = everything();
    let saved = Cursor {
        chat: SRC,
        query: query.key(),
        after: 10,
    };
    let mut store = MemoryStore::default();
    store.state.cursor = Some(saved.clone());
    a.search_script = [TransferError::FloodWait { seconds: 7200 }].into();
    let (outcome, _, _) = go(&mut a, &query, MIN_PAGE, &mut store, &Control::new());
    assert_eq!(outcome, Outcome::FloodWait { seconds: 7200 });
    assert_eq!(store.state.cursor, Some(saved));
    assert_eq!(forwarded(&a), Vec::<MessageId>::new());
}

#[test]
fn a_flood_wait_halves_the_next_page_only() {
    let mut a = account(200);
    a.search_script = [TransferError::FloodWait { seconds: 30 }].into();
    let (outcome, progress, stats) = go(
        &mut a,
        &everything(),
        100,
        &mut MemoryStore::default(),
        &Control::new(),
    );
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(progress.done, 200);
    // 100, then 50, then the full size again for the last 50: without the wait there are two pages.
    assert_eq!(stats.pages, 3);
}

#[test]
fn a_page_whose_messages_all_fail_does_not_stop_the_run() {
    let mut a = account(3 * MIN_PAGE);
    a.unforwardable = a.messages[&SRC]
        .iter()
        .take(MIN_PAGE)
        .map(|m| m.id)
        .collect();
    let mut store = MemoryStore::default();
    let (outcome, progress, _) = go(&mut a, &everything(), MIN_PAGE, &mut store, &Control::new());
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!((progress.failed, progress.done), (MIN_PAGE, 2 * MIN_PAGE));
    // The cursor stays before the failed page, so the next run tries it again.
    assert_eq!(store.state.cursor, None);
}

#[test]
fn a_stop_while_reading_the_destination_ends_the_run_and_the_dry_run() {
    let mut a = account(5);
    a.add_chat(TO, "destination", ChatKind::Group, false, 3);
    let mut store = MemoryStore::default();
    let query = everything();
    let source = src(&a);
    let j = job(&source, &query, 40);
    let control = Control::new();
    let mut counts = Vec::new();
    let (outcome, progress, _) = run_watched(
        &j,
        &mut a,
        &mut store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |event| {
            if let Event::DestinationRead { messages } = event {
                counts.push(messages);
                control.request_stop();
            }
        },
    )
    .expect("run");
    assert_eq!((outcome, progress.done), (Outcome::Interrupted, 0));
    assert_eq!(counts, vec![1]);
    assert!(a.sent.is_empty() && store.state.cursor.is_none());

    let stopped = survey_watched(
        &j,
        &mut a,
        &store,
        &mut RecordingSleeper::default(),
        &control,
        &mut |_| {},
    );
    assert!(matches!(stopped, Err(ChunkError::Stopped)));
}
