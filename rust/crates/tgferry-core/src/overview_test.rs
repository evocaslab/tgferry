//! Tests of `overview.rs`.

use super::*;
use crate::fake::FakeAccount;
use crate::model::{ChatKind, ContentKind};
use crate::traits::page_of;

const BIG: crate::model::ChatId = 77;
const BIG_SIZE: usize = 100_000;

/// The fake with one chat of 100 000 messages (photos, every tenth a text).
fn big_account() -> FakeAccount {
    let kinds: Vec<ContentKind> = (0..BIG_SIZE)
        .map(|n| {
            if n % 10 == 0 {
                ContentKind::Text
            } else {
                ContentKind::Photo
            }
        })
        .collect();
    let mut account = FakeAccount::default();
    account.add_chat_with(BIG, "Big", ChatKind::Group, false, &kinds);
    account
}

#[test]
fn the_overview_of_a_huge_chat_never_reads_its_history_and_is_quick() {
    let mut account = big_account();
    let started = Instant::now();
    let counts = account.chat_counts(BIG).expect("counts");
    let peek = account.peek(BIG, PEEK_LIMIT).expect("peek");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(account.calls.history, 0, "the whole history was read");
    assert_eq!(counts.total, 100_000);
    assert_eq!(counts.get(ContentKind::Text), 10_000);
    assert_eq!(counts.get(ContentKind::Photo), 90_000);
    assert!(counts.exact);
    // The newest five, oldest of them first.
    let ids: Vec<_> = peek.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![99_996, 99_997, 99_998, 99_999, 100_000]);
}

#[test]
fn a_peek_downloads_nothing_and_shows_the_caption_on_one_line() {
    let mut account = FakeAccount::demo();
    if let Some(m) = account.messages.get_mut(&1).and_then(|h| h.last_mut()) {
        m.caption = Some("first line\n\n  second   line".to_owned());
    }
    let peek = account.peek(1, PEEK_LIMIT).expect("peek");
    assert_eq!(peek.len(), PEEK_LIMIT);
    assert_eq!(
        peek.last().and_then(|p| p.text.as_deref()),
        Some("first line second line")
    );
    assert_eq!(account.sent.len(), 0, "nothing downloaded or sent");
    assert_eq!(account.calls.history, 0);
}

#[test]
fn one_line_cuts_a_long_text_with_an_ellipsis_and_drops_an_empty_one() {
    assert_eq!(one_line(" \n "), None);
    let long = "word ".repeat(100);
    let cut = one_line(&long).expect("text");
    assert_eq!(cut.chars().count(), PEEK_TEXT_MAX);
    assert!(cut.ends_with("word…"), "{cut}");
    let exact = "x".repeat(PEEK_TEXT_MAX);
    assert_eq!(one_line(&exact), Some(exact.clone()));
}

#[test]
fn counters_leave_the_rest_to_text_and_are_never_exact() {
    use ContentKind::{Photo, PollOrLocation, Text, Video};
    let counts = ChatCounts::from_counters(
        50,
        &[
            (Photo, 20),
            (Video, 0),
            (PollOrLocation, 2),
            (PollOrLocation, 3),
        ],
    );
    assert_eq!(counts.get(Photo), 20);
    assert_eq!(counts.get(PollOrLocation), 5);
    assert_eq!(counts.get(Text), 25);
    assert!(!counts.kinds.contains_key(&Video));
    assert!(!counts.exact);
    // Counters that overlap and add up to more than the total: the total is at least their sum, no text.
    let over = ChatCounts::from_counters(10, &[(Photo, 8), (Video, 4)]);
    assert_eq!(over.total, 12);
    assert_eq!(over.get(Text), 0);
}

#[test]
fn pages_run_newest_first_and_end_at_the_oldest_message() {
    let mut account = FakeAccount::demo();
    let history = account.messages(1).expect("history");
    let first = page_of(&history, None, 5);
    let ids: Vec<_> = first.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![12, 11, 10, 9, 8]);
    assert_eq!(first.next, Some(8));
    let last = page_of(&history, Some(3), 5);
    let ids: Vec<_> = last.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![2, 1]);
    assert_eq!(last.next, None);
    assert_eq!(page_of(&[], None, 5), HistoryPage::default());
}

#[test]
fn a_walk_with_time_to_spare_reads_the_whole_history() {
    let mut account = big_account();
    let clock = Instant::now();
    let mut now = || clock;
    let walked = read_within(&mut account, BIG, WALK_BUDGET, &mut now).expect("walk");
    assert!(walked.complete);
    assert_eq!(walked.messages.len(), BIG_SIZE);
    assert_eq!(walked.messages.first().map(|m| m.id), Some(1));
    assert_eq!(account.calls.pages, BIG_SIZE / PAGE);
}

#[test]
fn a_slow_walk_stops_at_the_budget_with_the_newest_part_as_a_lower_bound() {
    let mut account = big_account();
    // A slow "Telegram": every page costs one second of the clock the walk reads.
    let mut clock = Instant::now();
    let mut now = || {
        let t = clock;
        clock += Duration::from_secs(1);
        t
    };
    let walked = read_within(&mut account, BIG, WALK_BUDGET, &mut now).expect("walk");
    assert!(!walked.complete);
    assert_eq!(account.calls.pages, 3);
    assert_eq!(walked.messages.len(), 3 * PAGE);
    // The newest part, oldest first.
    assert_eq!(walked.messages.last().map(|m| m.id), Some(100_000));
    assert_eq!(walked.messages.first().map(|m| m.id), Some(99_701));
    assert_eq!(account.calls.history, 0);
}

#[test]
fn a_walk_of_an_empty_chat_is_complete_after_one_page() {
    let mut account = FakeAccount::demo();
    let mut now = Instant::now;
    let walked = read_within(&mut account, 5, WALK_BUDGET, &mut now).expect("walk");
    assert!(walked.complete);
    assert_eq!(walked.messages.len(), 0);
}
