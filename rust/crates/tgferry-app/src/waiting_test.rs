//! Tests of `waiting.rs`: a fake account asks to wait.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tgferry_core::fake::FakeAccount;
use tgferry_core::login::Login;
use tgferry_core::paths::AppPaths;
use tgferry_core::traits::TransferError;

use super::*;
use crate::dto::{ActivitySince, ContentType};
use crate::session::{DemoSession, Factory};

/// A logged-in demo account whose first search pages fail with a wait of each of `waits` seconds.
fn app(dir: &std::path::Path, waits: &'static [u32]) -> App {
    slow_app(dir, waits, Duration::ZERO)
}

/// The same, taking `delay` over each item, so a run can be paused in the middle.
fn slow_app(dir: &std::path::Path, waits: &'static [u32], delay: Duration) -> App {
    let factory: Factory = Box::new(move |_| {
        let mut fake = FakeAccount::demo();
        fake.search_script.extend(
            waits
                .iter()
                .map(|&seconds| TransferError::FloodWait { seconds }),
        );
        let mut session = DemoSession::with_account(fake);
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    App::with_factory(AppPaths::under(dir), factory, true, delay)
}

/// Paged, so the wait comes from the search page and not from an earlier call.
fn request(auto_continue: Option<bool>) -> TransferRequest {
    TransferRequest {
        from: 1,
        to: 5,
        kinds: vec![ContentType::Text, ContentType::Photo, ContentType::Video],
        copy_without_label: false,
        range: crate::dto::RangeRequest::default(),
        page_size: Some(20),
        search: None,
        restart: None,
        auto_continue,
    }
}

fn status(app: &App) -> TransferStatus {
    app.transfer_status().expect("status")
}

fn until(app: &App, state: TransferState) -> TransferStatus {
    let started = Instant::now();
    loop {
        let now = status(app);
        if now.state == state {
            return now;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "still {:?}, wanted {state:?}",
            now.state
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_wait_is_counted_down_and_the_transfer_goes_on_by_itself() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[1]);
    let began = activity::now_ms();
    app.transfer_start(&request(None)).expect("start");
    let waiting = until(&app, TransferState::Waiting);
    assert_eq!(waiting.wait_seconds, Some(1));
    // Telegram's second plus the margin: never earlier than asked.
    assert!(waiting.resume_at_ms.expect("when") >= began + 2000);
    assert!(app.pending_file().exists());
    app.wait_idle();
    let end = status(&app);
    assert_eq!(end.state, TransferState::Finished);
    assert!(activity::now_ms() - began >= 2000);
    assert!(end.total > 0);
    // Each item once: done, and sent by this run exactly as often.
    assert_eq!(end.done, end.total);
    assert_eq!(end.forwarded + end.reuploaded, end.total);
    assert!(!app.pending_file().exists());
}

/// Both kinds of run count the destination while it is read, and a cancel ends that read with nothing sent.
#[test]
fn the_destination_read_of_a_run_is_counted_and_can_be_cancelled() {
    for page_size in [None, Some(20)] {
        let dir = tempfile::tempdir().expect("tempdir");
        let factory: Factory = Box::new(move |_| {
            let mut fake = FakeAccount::demo();
            let one = fake.messages[&1].last().expect("a message").clone();
            let destination = fake.messages.entry(5).or_default();
            for step in 1..=300 {
                let mut more = one.clone();
                more.chat = 5;
                more.id = step;
                more.unique_id = format!("there-{step}");
                destination.push(more);
            }
            fake.count_delay = Duration::from_millis(20);
            let mut session = DemoSession::with_account(fake);
            session.request_code("+380501234567").expect("code asked");
            session.submit_code("12345").expect("logged in");
            Ok(Box::new(session))
        });
        let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
        app.transfer_start(&TransferRequest {
            page_size,
            ..request(None)
        })
        .expect("start");
        let started = Instant::now();
        while status(&app).reading_destination.is_none_or(|n| n < 3) {
            assert!(started.elapsed() < Duration::from_secs(20), "no count");
            std::thread::sleep(Duration::from_millis(10));
        }
        app.transfer_cancel().expect("cancel");
        app.wait_idle();
        let end = status(&app);
        assert_eq!(end.state, TransferState::Idle);
        assert_eq!(end.forwarded + end.reuploaded, 0);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the whole read was sat out"
        );
    }
}

#[test]
fn a_paged_run_names_the_page_it_is_reading() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[1]);
    app.transfer_start(&request(None)).expect("start");
    // The wait holds the read of the first page, so the step is there to be seen.
    assert_eq!(until(&app, TransferState::Waiting).reading_page, Some(1));
    app.wait_idle();
    let end = status(&app);
    assert_eq!(end.state, TransferState::Finished);
    assert_eq!(end.reading_page, None);
}

#[test]
fn a_finish_and_the_end_of_a_long_wait_are_notified() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[1]);
    let shown = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&shown);
    app.set_notifier(move |_, text| seen.lock().expect("lock").push(text.to_owned()));
    let table = crate::texts::table(crate::dto::Lang::Ua);

    // A second's wait inside the run is not worth a notification; the end is.
    app.transfer_start(&request(None)).expect("start");
    until(&app, TransferState::Finished);
    app.wait_idle();
    assert_eq!(
        *shown.lock().expect("lock"),
        [table["notify.finished"].clone()]
    );

    shown.lock().expect("lock").clear();
    app.wait_over(0, Duration::from_mins(5));
    assert_eq!(
        *shown.lock().expect("lock"),
        [table["notify.resumed"].clone()]
    );
}

#[test]
fn a_long_wait_can_be_paused_resumed_and_cancelled_without_calling_early() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[3600]);
    app.transfer_start(&request(None)).expect("start");
    let waiting = until(&app, TransferState::Waiting);
    assert_eq!(
        app.transfer_start(&request(None)).expect_err("busy").code,
        ErrorCode::Busy
    );
    app.transfer_pause().expect("pause");
    app.wait_idle();
    let paused = status(&app);
    assert_eq!(paused.state, TransferState::Paused);
    assert_eq!(paused.resume_at_ms, waiting.resume_at_ms);
    assert!(!pending::load(&app.pending_file()).expect("kept").auto);

    // Resume before the time is up arms the countdown again and moves nothing.
    let armed = app.transfer_resume().expect("resume");
    assert_eq!(armed.state, TransferState::Waiting);
    assert_eq!(armed.resume_at_ms, waiting.resume_at_ms);
    assert_eq!(armed.done, 0);

    let cancelled = app.transfer_cancel().expect("cancel");
    assert_eq!(cancelled.state, TransferState::Idle);
    app.wait_idle();
    assert!(!app.pending_file().exists());
}

#[test]
fn with_continuing_off_a_long_wait_ends_the_run_and_waits_for_the_user() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[3600]);
    app.transfer_start(&request(Some(false))).expect("start");
    app.wait_idle();
    let end = status(&app);
    assert_eq!(end.state, TransferState::FloodWait);
    assert!(end.resume_at_ms.expect("when") > activity::now_ms() + 3_500_000);
    assert!(!pending::load(&app.pending_file()).expect("kept").auto);
}

#[test]
fn a_restart_keeps_the_wait_and_its_end() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first = app(dir.path(), &[3600]);
    first.transfer_start(&request(None)).expect("start");
    let waiting = until(&first, TransferState::Waiting);

    let second = app(dir.path(), &[]);
    let restored = status(&second);
    assert_eq!(restored.state, TransferState::Waiting);
    assert_eq!(restored.resume_at_ms, waiting.resume_at_ms);
    second.transfer_cancel().expect("cancel");
    second.wait_idle();
    first.transfer_cancel().expect("cancel");
    first.wait_idle();
}

#[test]
fn after_a_restart_a_wait_that_is_over_goes_on_without_a_click() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seed = app(dir.path(), &[]);
    let saved = Pending {
        request: request(None),
        status: TransferStatus {
            resume_at_ms: Some(activity::now_ms() - 1),
            ..flood_end(30)
        },
        auto: true,
    };
    pending::save(&seed.pending_file(), &saved);

    let app = app(dir.path(), &[]);
    app.wait_idle();
    let end = status(&app);
    assert_eq!(end.state, TransferState::Finished, "{:?}", end.message);
    assert_eq!(end.done, end.total);
    assert!(!app.pending_file().exists());
}

/// Put `content` where the saved transfer lives, as an older or newer release would have left it.
fn write_raw(app: &App, content: &str) {
    let file = app.pending_file();
    std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
    std::fs::write(file, content).expect("write");
}

#[test]
fn a_run_closed_in_the_middle_is_offered_for_resume_and_does_not_start_by_itself() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seed = app(dir.path(), &[]);
    let saved = Pending {
        request: request(None),
        status: TransferStatus {
            state: TransferState::Running,
            ..idle()
        },
        auto: false,
    };
    pending::save(&seed.pending_file(), &saved);

    let app = app(dir.path(), &[]);
    let restored = status(&app);
    assert_eq!(restored.state, TransferState::Paused);
    let started = app.transfer_resume().expect("resume is offered");
    assert_eq!(started.state, TransferState::Running);
    app.wait_idle();
    let end = status(&app);
    assert_eq!(end.state, TransferState::Finished, "{:?}", end.message);
    assert!(!app.pending_file().exists());
}

#[test]
fn a_started_run_is_saved_until_it_ends() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[1]);
    app.transfer_start(&request(None)).expect("start");
    let saved = pending::load(&app.pending_file()).expect("saved while it runs");
    assert_eq!(saved.request, request(None));
    app.wait_idle();
    assert!(!app.pending_file().exists());
}

#[test]
fn a_run_paused_by_the_user_is_offered_for_resume_after_a_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first = slow_app(dir.path(), &[], Duration::from_millis(50));
    first.transfer_start(&request(None)).expect("start");
    first.transfer_pause().expect("pause");
    first.wait_idle();
    assert_eq!(status(&first).state, TransferState::Paused);

    let second = app(dir.path(), &[]);
    assert_eq!(status(&second).state, TransferState::Paused);
    second.transfer_resume().expect("resume is offered");
    second.wait_idle();
    let end = status(&second);
    assert_eq!(end.state, TransferState::Finished, "{:?}", end.message);
    assert!(!second.pending_file().exists());
}

#[test]
fn a_state_file_of_a_newer_release_is_reported_and_left_untouched() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[]);
    let file = AppPaths::under(dir.path()).state_file("demo-1-5");
    std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
    let newer = format!(r#"{{"version":{}}}"#, tgferry_core::resume::FORMAT + 1);
    std::fs::write(&file, &newer).expect("write");

    app.transfer_start(&request(None)).expect("start");
    app.wait_idle();
    let said = status(&app).message.expect("said on screen");
    assert!(said.contains("newer release"), "{said}");
    assert_eq!(std::fs::read_to_string(&file).expect("kept"), newer);
}

#[test]
fn a_file_without_a_version_from_the_previous_release_loads() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seed = app(dir.path(), &[]);
    let saved = Pending {
        request: request(None),
        status: flood_end(30),
        auto: false,
    };
    let mut value = serde_json::to_value(&saved).expect("json");
    assert!(value.get("version").is_none());
    value["auto"] = false.into();
    write_raw(&seed, &value.to_string());
    assert_eq!(pending::load(&seed.pending_file()), Some(saved));
}

#[test]
fn a_saved_file_carries_the_version() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seed = app(dir.path(), &[]);
    let saved = Pending {
        request: request(None),
        status: flood_end(30),
        auto: false,
    };
    pending::save(&seed.pending_file(), &saved);
    let text = std::fs::read_to_string(seed.pending_file()).expect("read");
    assert!(
        text.contains(&format!("\"version\":{}", pending::FORMAT)),
        "{text}"
    );
}

#[test]
fn an_unreadable_or_newer_file_is_reported_and_kept_aside() {
    let newer = format!(r#"{{"version":{}}}"#, pending::FORMAT + 1);
    for (content, said) in [
        ("{not json", "activity.wait.unreadable"),
        (newer.as_str(), "activity.wait.newer"),
    ] {
        let dir = tempfile::tempdir().expect("tempdir");
        let seed = app(dir.path(), &[]);
        write_raw(&seed, content);

        let app = app(dir.path(), &[]);
        assert_eq!(status(&app).state, TransferState::Idle);
        let kept = seed.pending_file().with_extension("rejected");
        assert_eq!(std::fs::read_to_string(kept).expect("kept"), content);
        assert!(!app.pending_file().exists());
        let page = app.activity(ActivitySince { since: 0 }).expect("log");
        assert!(
            page.events.iter().any(|e| e.text.contains(said)),
            "{:?}",
            page.events
        );
    }
}

/// A demo account whose next call, the lookup of the chats, asks to wait `seconds`.
fn app_with_lookup_wait(dir: &std::path::Path, seconds: u32) -> App {
    let factory: Factory = Box::new(move |_| {
        let mut fake = FakeAccount::demo();
        fake.script.push_back(TransferError::FloodWait { seconds });
        let mut session = DemoSession::with_account(fake);
        session.request_code("+380501234567").expect("code asked");
        session.submit_code("12345").expect("logged in");
        Ok(Box::new(session))
    });
    App::with_factory(AppPaths::under(dir), factory, true, Duration::ZERO)
}

#[test]
fn a_wait_on_the_lookup_of_a_resume_is_counted_down_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seed = app(dir.path(), &[]);
    let saved = Pending {
        request: request(None),
        status: TransferStatus {
            resume_at_ms: Some(activity::now_ms() - 1),
            ..flood_end(30)
        },
        auto: true,
    };
    pending::save(&seed.pending_file(), &saved);

    let app = app_with_lookup_wait(dir.path(), 1);
    app.wait_idle();
    let end = status(&app);
    assert_eq!(end.state, TransferState::Finished, "{:?}", end.message);
}

#[test]
fn a_wait_on_the_lookup_of_a_clicked_resume_waits_for_the_user_when_continuing_is_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seed = app(dir.path(), &[]);
    let saved = Pending {
        request: request(Some(false)),
        status: TransferStatus {
            state: TransferState::Paused,
            ..flood_end(30)
        },
        auto: false,
    };
    pending::save(&seed.pending_file(), &saved);

    let app = app_with_lookup_wait(dir.path(), 600);
    let waits = app.transfer_resume().expect("a wait is not an error");
    assert_eq!(waits.state, TransferState::FloodWait);
    assert_eq!(waits.wait_seconds, Some(600));
    assert!(waits.resume_at_ms.is_some_and(|at| at > activity::now_ms()));
}

/// The waits of the last hour the status shows now.
fn waits_last_hour(app: &App) -> u32 {
    app.with_waits(idle()).waits_last_hour
}

#[test]
fn a_wait_on_the_lookup_of_a_start_reaches_the_wait_log() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app_with_lookup_wait(dir.path(), 600);
    let error = app.transfer_start(&request(None)).expect_err("a wait");
    assert_eq!(error.code, ErrorCode::FloodWait);
    assert_eq!(waits_last_hour(&app), 1);
}

#[test]
fn a_flood_wait_met_outside_a_retry_is_counted_once_and_another_error_is_not() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[]);
    let wait = ApiError {
        wait_seconds: Some(40),
        ..ApiError::new(ErrorCode::FloodWait, "wait")
    };
    let end = app.counted_flood::<()>(None, ActivityKind::Login, Err(wait));
    assert_eq!(end.expect_err("kept").wait_seconds, Some(40));
    let other = app.counted_flood::<()>(
        None,
        ActivityKind::Login,
        Err(ApiError::new(ErrorCode::Telegram, "no")),
    );
    assert!(other.is_err());
    assert_eq!(waits_last_hour(&app), 1);
}

/// A demo account whose source holds several pages, each taking a moment.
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
fn reading_a_long_chat_shows_a_growing_count_and_can_be_paused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = long_chat(dir.path());
    let unpaged = TransferRequest {
        page_size: None,
        ..request(None)
    };
    app.transfer_start(&unpaged).expect("start");
    let end = Instant::now() + Duration::from_secs(10);
    while status(&app).reading.is_none_or(|read| read < 100) {
        assert!(Instant::now() < end, "{:?}", status(&app));
        std::thread::sleep(Duration::from_millis(10));
    }
    app.transfer_pause().expect("pause");
    app.wait_idle();
    let paused = status(&app);
    assert_eq!(paused.state, TransferState::Paused);
    assert_eq!((paused.done, paused.reading), (0, None));
}

#[test]
fn repeated_waits_are_counted_and_warn_but_the_transfer_goes_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = app(dir.path(), &[1, 1, 1]);
    app.transfer_start(&request(None)).expect("start");
    let done = until(&app, TransferState::Finished);
    assert_eq!((done.waits_last_hour, done.at_risk), (3, true));
    let events = app
        .activity(crate::dto::ActivitySince { since: 0 })
        .expect("activity")
        .events;
    let told = |text: &str| events.iter().filter(|e| e.text == text).count();
    assert_eq!(
        (told("activity.wait.count"), told("activity.wait.risk")),
        (2, 1)
    );
}

/// What the status bar shows now: the newest open operation.
fn bar(app: &App) -> Option<String> {
    app.activity(crate::dto::ActivitySince { since: 0 })
        .expect("activity")
        .current
        .map(|e| e.text)
}

#[test]
fn the_status_bar_is_idle_once_a_continued_wait_has_finished() {
    let dir = tempfile::tempdir().expect("tempdir");
    // A restored wait goes on through the timer, as a wait too long to sit out inside a run does.
    let seed = app(dir.path(), &[]);
    pending::save(
        &seed.pending_file(),
        &Pending {
            request: request(None),
            status: TransferStatus {
                resume_at_ms: Some(activity::now_ms() - 1),
                ..flood_end(30)
            },
            auto: true,
        },
    );
    let app = app(dir.path(), &[]);
    app.wait_idle();
    assert_eq!(status(&app).state, TransferState::Finished);
    assert_eq!(bar(&app), None);
}

#[test]
fn a_paused_or_cancelled_wait_leaves_the_status_bar() {
    for give_up in [App::transfer_pause, App::transfer_cancel] {
        let dir = tempfile::tempdir().expect("tempdir");
        let seed = app(dir.path(), &[]);
        pending::save(
            &seed.pending_file(),
            &Pending {
                request: request(None),
                status: TransferStatus {
                    resume_at_ms: Some(activity::now_ms() + 3_600_000),
                    ..flood_end(3600)
                },
                auto: true,
            },
        );
        let app = app(dir.path(), &[]);
        assert_eq!(bar(&app).as_deref(), Some("activity.wait.restored"));
        give_up(&app).expect("given up");
        app.wait_idle();
        assert_eq!(bar(&app), None);
    }
}

#[test]
fn a_real_app_paces_its_calls_also_when_a_wait_is_restored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let seed = App::with_factory(
        paths.clone(),
        crate::session::demo_factory(),
        false,
        Duration::ZERO,
    );
    pending::save(
        &seed.pending_file(),
        &Pending {
            request: request(None),
            status: TransferStatus {
                resume_at_ms: Some(activity::now_ms() + 3_600_000),
                ..flood_end(3600)
            },
            auto: true,
        },
    );
    let app = App::with_delay(paths, false, Duration::ZERO);
    assert_eq!(status(&app).state, TransferState::Waiting);
    assert!(app.inner.pace.is_some(), "no call spacing");
    app.transfer_cancel().expect("cancel");
}
