//! Tests of `deleting.rs`: the delete check of a long chat on the fake account.

use std::time::{Duration, Instant};

use tgferry_core::fake::FakeAccount;
use tgferry_core::login::Login;
use tgferry_core::paths::AppPaths;

use super::*;
use crate::dto::{ContentType, RangeRequest};
use crate::session::{DemoSession, Factory};

/// A logged-in demo account whose chat 1 holds several pages, each taking a moment to read.
fn long_chat(dir: &std::path::Path) -> App {
    let factory: Factory = Box::new(move |_| {
        let mut fake = FakeAccount::demo();
        let source = fake.messages.entry(1).or_default();
        let one = source.last().expect("a message").clone();
        for step in 1..=450 {
            let mut more = one.clone();
            more.id = one.id + step;
            more.unique_id = format!("more-{step}");
            source.push(more);
        }
        fake.page_delay = Duration::from_millis(100);
        let mut session = DemoSession::with_account(fake);
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    App::with_factory(AppPaths::under(dir), factory, true, Duration::ZERO)
}

#[test]
fn a_flood_wait_of_the_delete_check_shows_its_end_and_can_be_stopped() {
    let dir = tempfile::tempdir().expect("tempdir");
    // The paged run reads by search, so the scripted history failure is left for the check.
    let factory: Factory = Box::new(move |_| {
        let mut fake = FakeAccount::demo();
        fake.history_script
            .push_back(tgferry_core::traits::TransferError::FloodWait { seconds: 50 });
        let mut session = DemoSession::with_account(fake);
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
    app.transfer_start(&TransferRequest {
        from: 1,
        to: 5,
        kinds: vec![ContentType::Photo],
        copy_without_label: false,
        range: RangeRequest::default(),
        page_size: Some(20),
        search: None,
        restart: None,
        auto_continue: None,
    })
    .expect("start");
    app.wait_idle();

    let checking = app.clone();
    let check = std::thread::spawn(move || checking.delete_preview());
    let end = Instant::now() + Duration::from_secs(10);
    while app.delete_status().expect("status").resume_at_ms.is_none() {
        assert!(Instant::now() < end, "no countdown");
        std::thread::sleep(Duration::from_millis(10));
    }
    app.delete_cancel().expect("stop");
    check.join().expect("thread").expect_err("stopped");
    assert_eq!(app.delete_status().expect("status"), none());
}

#[test]
fn the_delete_check_shows_a_growing_count_and_can_be_stopped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = long_chat(dir.path());
    app.transfer_start(&TransferRequest {
        from: 1,
        to: 5,
        kinds: vec![ContentType::Photo],
        copy_without_label: false,
        range: RangeRequest::default(),
        page_size: None,
        search: None,
        restart: None,
        auto_continue: None,
    })
    .expect("start");
    app.wait_idle();
    assert_eq!(
        app.transfer_status().expect("status").state,
        TransferState::Finished
    );

    let checking = app.clone();
    let check = std::thread::spawn(move || checking.delete_preview());
    let end = Instant::now() + Duration::from_secs(10);
    while app
        .delete_status()
        .expect("status")
        .reading
        .is_none_or(|read| read < 100)
    {
        assert!(Instant::now() < end, "no count");
        std::thread::sleep(Duration::from_millis(10));
    }
    app.delete_cancel().expect("stop");
    let stopped = check.join().expect("thread").expect_err("stopped");
    assert_eq!(stopped.code, ErrorCode::Stopped);
    assert_eq!(app.delete_status().expect("status"), none());
    // The next check starts afresh and finishes.
    app.delete_preview().expect("a full check");
}

#[test]
fn a_deletion_telegram_refuses_is_reported_with_what_failed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factory: Factory = Box::new(move |_| {
        let mut fake = FakeAccount::demo();
        fake.delete_script
            .push_back(tgferry_core::traits::TransferError::Fatal(
                "MESSAGE_DELETE_FORBIDDEN".to_owned(),
            ));
        let mut session = DemoSession::with_account(fake);
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
    app.transfer_start(&TransferRequest {
        from: 1,
        to: 5,
        kinds: vec![ContentType::Photo],
        copy_without_label: false,
        range: RangeRequest::default(),
        page_size: None,
        search: None,
        restart: None,
        auto_continue: None,
    })
    .expect("start");
    app.wait_idle();
    let count = app.delete_preview().expect("check").count;
    let result = app
        .delete_run(&DeleteRequest {
            confirm_count: count,
        })
        .expect("a result, not an error");
    assert_eq!((result.deleted, result.failed), (0, count));
    assert!(
        result
            .message
            .is_some_and(|m| m.contains("MESSAGE_DELETE_FORBIDDEN"))
    );
}
