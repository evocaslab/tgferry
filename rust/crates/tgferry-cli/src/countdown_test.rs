//! Tests of `countdown.rs`: the command line sits a long wait out and goes on.

use tgferry_core::fake::FakeAccount;
use tgferry_core::model::ContentFilter;
use tgferry_core::traits::Account;

use super::*;
use crate::{FileStore, plan};

#[test]
fn a_long_wait_is_counted_down_and_the_copy_goes_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut account = FakeAccount::demo();
    let chats = account.chats().expect("chats");
    let filter = ContentFilter::all();
    let messages = account.messages_of(1, &filter).expect("messages");
    let plan = plan::build_skipping(
        chats.first().expect("source"),
        &messages,
        &filter,
        &tgferry_core::dedupe::Dedupe::new(),
        false,
        &plan::Limits::default(),
        &tgferry_core::present::Present::default(),
    )
    .expect("plan");
    account.flood_after = Some((1, 3700));
    let mut slept = Duration::ZERO;
    let mut pause = |d: Duration| slept += d;
    let mut said = Vec::new();
    let mut out = Vec::new();
    let mut store = FileStore::new(dir.path().join("state.json"));
    let mut countdown = Countdown::new(&mut said, false, WaitLog::default(), &mut pause);
    crate::execute(
        &mut out,
        &plan,
        2,
        &mut account,
        &mut store,
        &mut countdown,
        None,
    )
    .expect("copy");
    let (said, out) = (
        String::from_utf8(said).expect("utf8"),
        String::from_utf8(out).expect("utf8"),
    );
    assert_eq!(slept, Duration::from_secs(3701), "the wait and its margin");
    assert!(
        said.contains("Telegram asked to wait 3700 s (waits in the last hour: 1)"),
        "{said}"
    );
    assert!(said.contains("your account is at risk"), "{said}");
    assert!(said.contains("continuing in 1:01:41"), "{said}");
    assert!(said.contains("continuing in 1:00\n"), "{said}");
    assert!(said.contains("Telegram's wait is over"), "{said}");
    assert!(out.starts_with("finished: "), "{out}");
}

#[test]
fn a_command_waits_as_often_as_telegram_asks_and_a_short_first_wait_is_no_risk() {
    let mut calls = 0;
    let mut pause = |_: Duration| {};
    let mut said = Vec::new();
    let mut countdown = Countdown::new(&mut said, true, WaitLog::default(), &mut pause);
    let first = tgferry_core::backoff::retry(&continuing(), &mut countdown, || {
        calls += 1;
        if calls == 1 {
            Err(tgferry_core::traits::TransferError::FloodWait { seconds: 2 })
        } else {
            Ok(calls)
        }
    });
    assert_eq!(first, Ok(2));
    let text = String::from_utf8(said.clone()).expect("utf8");
    assert!(text.contains("\rcontinuing in 0:03"), "{text}");
    assert!(!text.contains("at risk"), "{text}");

    let mut calls = 0;
    let mut countdown = Countdown::new(&mut said, false, WaitLog::default(), &mut pause);
    let many = tgferry_core::backoff::retry(&continuing(), &mut countdown, || {
        calls += 1;
        if calls <= 20 {
            Err(tgferry_core::traits::TransferError::FloodWait { seconds: 1 })
        } else {
            Ok(())
        }
    });
    assert_eq!(many, Ok(()));
}
