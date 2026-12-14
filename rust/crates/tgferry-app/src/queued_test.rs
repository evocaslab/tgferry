//! Tests of `queued.rs`: a call that finds the session taken says that it waits.

use std::time::{Duration, Instant};

use tgferry_core::fake::FakeAccount;
use tgferry_core::login::Login;
use tgferry_core::paths::AppPaths;

use super::*;
use crate::session::{DemoSession, Factory};

/// A logged-in demo account.
fn app(dir: &std::path::Path) -> App {
    let factory: Factory = Box::new(|_| {
        let mut session = DemoSession::with_account(FakeAccount::demo());
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    App::with_factory(AppPaths::under(dir), factory, true, Duration::ZERO)
}

fn texts(app: &App) -> Vec<String> {
    let log = app.inner.activity.lock().expect("log");
    log.after(0).0.into_iter().map(|e| e.text).collect()
}

fn current(app: &App) -> Option<String> {
    let log = app.inner.activity.lock().expect("log");
    log.current().map(|e| e.text)
}

#[test]
fn a_call_behind_the_session_lock_says_it_waits_and_then_goes_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path());
    // Another operation holds the session.
    let held = app.inner.session.lock().expect("session");
    let asked = app.clone();
    let call = std::thread::spawn(move || asked.account());
    let started = Instant::now();
    while current(&app).as_deref() != Some("activity.session.queued") {
        assert!(started.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!call.is_finished());
    drop(held);
    call.join().expect("thread").expect("account");
    assert!(texts(&app).contains(&"activity.session.free".to_owned()));
    assert_eq!(current(&app), None);
}

#[test]
fn a_call_that_finds_the_session_free_says_nothing_about_waiting() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path());
    app.account().expect("account");
    app.chat_overview(&crate::dto::ChatOverviewRequest { chat: 1 })
        .expect("overview");
    assert!(
        !texts(&app)
            .iter()
            .any(|t| t.starts_with("activity.session."))
    );
}
