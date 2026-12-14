//! Tests of `reading.rs`: a fake account asks to wait while a chat is previewed or counted.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tgferry_core::fake::FakeAccount;
use tgferry_core::login::Login;
use tgferry_core::paths::AppPaths;
use tgferry_core::traits::TransferError;

use super::*;
use crate::dto::{ContentType, CountRequest, CountState, CountStatus, PreviewRequest};
use crate::session::{DemoSession, Factory};

/// A logged-in demo account whose first history pages fail with `script`, one failure per page.
fn app(dir: &std::path::Path, script: Vec<TransferError>) -> App {
    let factory: Factory = Box::new(move |_| {
        let mut fake = FakeAccount::demo();
        fake.history_script.extend(script.iter().cloned());
        let mut session = DemoSession::with_account(fake);
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    App::with_factory(AppPaths::under(dir), factory, true, Duration::ZERO)
}

fn flood(seconds: u32) -> Vec<TransferError> {
    vec![TransferError::FloodWait { seconds }]
}

fn request() -> PreviewRequest {
    PreviewRequest {
        from: 1,
        kinds: vec![ContentType::Text, ContentType::Photo],
        copy_without_label: false,
        range: crate::dto::RangeRequest::default(),
        to: None,
    }
}

fn until<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return found;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn waiting_preview(app: &App) -> i64 {
    until(|| app.preview_wait().expect("wait").resume_at_ms)
}

fn waiting_count(app: &App) -> CountStatus {
    until(|| Some(app.count_status().expect("status")).filter(|s| s.resume_at_ms.is_some()))
}

fn texts(app: &App) -> Vec<String> {
    let log = app.inner.activity.lock().expect("log");
    log.after(0).0.into_iter().map(|e| e.text).collect()
}

#[test]
fn a_wait_during_a_preview_is_counted_down_and_the_preview_answers_after_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = Arc::new(app(dir.path(), flood(1)));
    let began = activity::now_ms();
    let asked = App::clone(&app);
    let preview = std::thread::spawn(move || asked.preview(&request()));
    // Telegram's second plus the margin: never earlier than asked.
    assert!(waiting_preview(&app) >= began + 2000);
    // The session is free during the wait.
    assert!(app.inner.session.try_lock().is_ok());
    let info = preview.join().expect("thread").expect("preview");
    assert!(activity::now_ms() - began >= 2000);
    assert!(info.complete && info.selected > 0);
    assert_eq!(app.preview_wait().expect("wait").resume_at_ms, None);
    assert!(texts(&app).contains(&"activity.preview.continued".to_owned()));
}

#[test]
fn a_cancel_ends_a_waiting_preview_at_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), flood(600));
    let asked = app.clone();
    let preview = std::thread::spawn(move || asked.preview(&request()));
    waiting_preview(&app);
    let cancelled = Instant::now();
    assert_eq!(app.preview_cancel().expect("cancel").resume_at_ms, None);
    let error = preview.join().expect("thread").expect_err("given up");
    assert!(cancelled.elapsed() < Duration::from_secs(5));
    assert_eq!(
        (error.code, error.wait_seconds),
        (ErrorCode::FloodWait, Some(600))
    );
    assert!(texts(&app).contains(&"activity.wait.cancelled".to_owned()));
}

#[test]
fn a_preview_asked_during_a_wait_does_not_ask_telegram_before_it_ends() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), flood(1));
    let asked = app.clone();
    let first = std::thread::spawn(move || asked.preview(&request()));
    let ends = waiting_preview(&app);
    app.preview(&request()).expect("second");
    assert!(activity::now_ms() >= ends);
    first.join().expect("thread").expect("first");
    // One wait asked by Telegram, not one per preview.
    let seen = texts(&app)
        .iter()
        .filter(|t| *t == "activity.wait.count")
        .count();
    assert_eq!(seen, 1);
}

#[test]
fn a_logout_ends_a_waiting_preview() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), flood(600));
    let asked = app.clone();
    let preview = std::thread::spawn(move || asked.preview(&request()));
    waiting_preview(&app);
    app.logout().expect("logout");
    preview.join().expect("thread").expect_err("given up");
}

#[test]
fn a_wait_during_a_count_is_counted_down_and_the_count_goes_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), flood(1));
    let began = activity::now_ms();
    app.count_start(&CountRequest { chat: 1 }).expect("start");
    let waiting = waiting_count(&app);
    assert_eq!(waiting.state, CountState::Running);
    assert!(waiting.resume_at_ms.expect("when") >= began + 2000);
    app.wait_count();
    let end = app.count_status().expect("status");
    assert_eq!(
        (end.state, end.resume_at_ms),
        (CountState::Complete, None),
        "{:?}",
        end.message
    );
    assert!(end.read > 0);
}

#[test]
fn a_cancel_during_a_count_wait_ends_it_as_cancelled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), flood(600));
    app.count_start(&CountRequest { chat: 1 }).expect("start");
    waiting_count(&app);
    let cancelled = Instant::now();
    app.count_cancel().expect("cancel");
    app.wait_count();
    assert!(cancelled.elapsed() < Duration::from_secs(5));
    let end = app.count_status().expect("status");
    assert_eq!(
        (end.state, end.resume_at_ms, end.message),
        (CountState::Cancelled, None, None)
    );
}

#[test]
fn another_failure_of_a_read_is_not_retried() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(
        dir.path(),
        vec![TransferError::Transient("offline".to_owned())],
    );
    let error = app.preview(&request()).expect_err("shown at once");
    assert_eq!(error.code, ErrorCode::Telegram);
}
