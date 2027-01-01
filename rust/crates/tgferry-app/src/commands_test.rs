//! Tests of `commands.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use tgferry_core::login::{Login, LoginStep};
use tgferry_core::paths::AppPaths;
use tgferry_core::traits::{Account, CallResult, TransferError};

use super::*;

const ALL: [&str; 10] = [
    "text",
    "photo",
    "video",
    "document",
    "voice_note",
    "audio",
    "sticker_gif",
    "link",
    "poll_or_location",
    "other",
];

fn demo_app(dir: &std::path::Path) -> App {
    App::with_delay(AppPaths::under(dir), true, Duration::ZERO)
}

fn call(app: &App, name: &str, v: Value) -> Value {
    dispatch(app, name, v).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn code_of(app: &App, name: &str, v: Value) -> ErrorCode {
    dispatch(app, name, v).expect_err(name).code
}

fn log_in(app: &App) {
    call(app, "login_phone", json!({"phone": "+380501234567"}));
    call(app, "login_code", json!({"secret": "12345"}));
}

fn preview(app: &App, from: i64, kinds: &[&str], copy: bool) -> Value {
    call(
        app,
        "preview",
        json!({"from": from, "kinds": kinds, "copy_without_label": copy}),
    )
}

fn start(app: &App, from: i64, to: i64, kinds: &[&str]) -> Value {
    call(
        app,
        "transfer_start",
        json!({"from": from, "to": to, "kinds": kinds, "copy_without_label": false}),
    )
}

fn field(v: &Value, key: &str) -> Value {
    v[key].clone()
}

#[test]
fn command_names_are_unique_snake_case() {
    let mut names: Vec<_> = COMMANDS.iter().map(|c| c.name).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(before, names.len());
    assert!(
        names
            .iter()
            .all(|n| n.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
    );
}

#[test]
fn an_unknown_command_and_bad_arguments_are_coded_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    assert_eq!(
        code_of(&app, "nope", Value::Null),
        ErrorCode::UnknownCommand
    );
    assert_eq!(
        code_of(
            &app,
            "preview",
            json!({"from": 1, "kinds": ["nonsense"], "copy_without_label": false})
        ),
        ErrorCode::Invalid
    );
}

#[test]
fn chats_and_previews_need_the_account_logged_in() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    assert_eq!(
        code_of(&app, "chat_search", json!({"query": ""})),
        ErrorCode::NotLoggedIn
    );
    assert_eq!(
        code_of(
            &app,
            "preview",
            json!({"from": 1, "kinds": ["text"], "copy_without_label": false})
        ),
        ErrorCode::NotLoggedIn
    );
}

#[cfg(not(feature = "mtproto"))]
#[test]
fn real_mode_without_keys_asks_for_them_and_then_says_not_implemented() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::with_delay(AppPaths::under(dir.path()), false, Duration::ZERO);
    let phone = json!({"phone": "+380000000000"});
    assert_eq!(
        code_of(&app, "login_phone", phone.clone()),
        ErrorCode::NoCredentials
    );
    call(
        &app,
        "credentials_save",
        json!({"api_id": 1, "api_hash": "abababababababab"}),
    );
    assert_eq!(
        code_of(&app, "login_phone", phone),
        ErrorCode::NotImplemented
    );
}

#[test]
fn one_login_with_2fa_then_chats_with_counts_per_type() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    call(&app, "login_phone", json!({"phone": "+380501234567"}));
    assert_eq!(
        code_of(&app, "login_code", json!({"secret": "00000"})),
        ErrorCode::Telegram
    );
    let after = call(&app, "login_code", json!({"secret": "22222"}));
    assert_eq!(after["state"], "password_needed");
    let done = call(&app, "login_password", json!({"secret": "demo"}));
    assert_eq!(done["state"], "logged_in");
    assert_eq!(call(&app, "account", Value::Null)["state"], "logged_in");

    let recent = call(&app, "chat_search", json!({"query": ""}));
    assert_eq!(
        (field(&recent, "found_by"), field(&recent, "min_query")),
        (json!("recent"), json!(2))
    );
    let chats = recent["chats"].as_array().expect("array");
    assert_eq!(chats.len(), 5);
    let family = &chats[0];
    assert_eq!(family["total"], 12);
    assert_eq!(family["kinds"].as_array().map(Vec::len), Some(10));
    let photos = family["kinds"]
        .as_array()
        .and_then(|k| k.iter().find(|r| r["kind"] == "photo"))
        .expect("photo row");
    assert_eq!(
        (field(photos, "count"), field(photos, "bytes")),
        (json!(3), json!(3000))
    );

    assert_eq!(call(&app, "logout", Value::Null)["state"], "logged_out");
    assert_eq!(
        code_of(&app, "chat_search", json!({"query": ""})),
        ErrorCode::NotLoggedIn
    );
}

/// An app that is not the demo one (it minds the session file), over the fake account.
fn keeping_app(paths: AppPaths) -> App {
    App::with_factory(paths, crate::session::demo_factory(), false, Duration::ZERO)
}

fn write(file: &std::path::Path, content: &str) {
    std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
    std::fs::write(file, content).expect("write");
}

#[test]
fn an_unreadable_config_at_start_keeps_the_saved_session() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    write(&paths.config_file(), "stay_logged_in: [not a bool");
    write(&paths.session_file(), "session");
    let _app = keeping_app(paths.clone());
    assert!(paths.session_file().exists());
}

#[test]
fn a_logout_that_cannot_remove_the_session_file_says_so() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let app = keeping_app(paths.clone());
    // A folder where the file should be: removing it as a file fails.
    std::fs::create_dir_all(paths.session_file()).expect("folder");
    assert_eq!(
        app.logout().expect_err("not removed").code,
        ErrorCode::Files
    );
}

#[test]
fn the_preview_shows_counts_the_selection_and_the_mode() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);

    let p = preview(&app, 1, &ALL, false);
    assert_eq!(
        (field(&p, "selected"), field(&p, "mode")),
        (json!(12), json!("forward"))
    );
    assert_eq!(p["restricted"], false);

    let media = preview(&app, 1, &["photo", "video"], false);
    assert_eq!(
        (field(&media, "selected"), field(&media, "selected_bytes")),
        (json!(4), json!(8000))
    );

    let copy = preview(&app, 1, &["text"], true);
    assert_eq!(
        (field(&copy, "mode"), field(&copy, "restricted")),
        (json!("copy"), json!(false))
    );

    let restricted = preview(&app, 3, &["photo"], false);
    assert_eq!(
        (field(&restricted, "mode"), field(&restricted, "restricted")),
        (json!("copy"), json!(true))
    );

    let bad = |from: i64, kinds: &[&str]| {
        code_of(
            &app,
            "preview",
            json!({"from": from, "kinds": kinds, "copy_without_label": false}),
        )
    };
    // Nothing ticked still answers the counts per type (the screen ticks from them); Start is what refuses it.
    let none = preview(&app, 1, &[], false);
    assert_eq!(field(&none, "selected"), json!(0));
    assert_ne!(field(&none, "kinds"), json!([]));
    assert_eq!(bad(4, &["photo"]), ErrorCode::SecretChat);
    assert_eq!(bad(77, &["photo"]), ErrorCode::UnknownChat);
    assert_eq!(p["complete"], true);
}

/// An app over the demo account plus chat 9 with `messages` photos, each history page taking `page_delay`; the
/// shared counter of history reads.
fn long_chat_app(
    dir: &std::path::Path,
    messages: usize,
    page_delay: Duration,
) -> (App, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let shared = Arc::clone(&reads);
    let factory: crate::session::Factory = Box::new(move |_| {
        let mut fake = tgferry_core::fake::FakeAccount::demo();
        fake.add_chat(
            9,
            "Long chat",
            tgferry_core::model::ChatKind::Group,
            false,
            messages,
        );
        fake.reads = Arc::clone(&shared);
        fake.page_delay = page_delay;
        Ok(Box::new(crate::session::DemoSession::with_account(fake)))
    });
    let app = App::with_factory(AppPaths::under(dir), factory, true, Duration::ZERO);
    log_in(&app);
    (app, reads)
}

/// Poll the count until it is no longer running; every status seen.
fn count_until_done(app: &App) -> Vec<Value> {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut seen = Vec::new();
    loop {
        let s = call(app, "count_status", Value::Null);
        let running = s["state"] == "running";
        seen.push(s);
        if !running {
            return seen;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the count never ended"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Chats 20 and 21: the source holds two repeats of its first file, three expired messages and one the destination has.
fn left_out_app(dir: &std::path::Path) -> App {
    let factory: crate::session::Factory = Box::new(move |_| {
        let mut fake = tgferry_core::fake::FakeAccount::demo();
        for (id, title, messages) in [(20, "Source", 7), (21, "Destination", 1)] {
            fake.add_chat(
                id,
                title,
                tgferry_core::model::ChatKind::Group,
                false,
                messages,
            );
        }
        let there = fake.messages[&21][0].unique_id.clone();
        if let Some(source) = fake.messages.get_mut(&20) {
            // Two repeats of the first file, three expired ones, one the destination has.
            let first = source[0].unique_id.clone();
            source[1].unique_id.clone_from(&first);
            source[2].unique_id = first;
            for message in &mut source[3..6] {
                message.expired = true;
            }
            source[6].unique_id = there;
        }
        Ok(Box::new(crate::session::DemoSession::with_account(fake)))
    });
    App::with_factory(AppPaths::under(dir), factory, true, Duration::ZERO)
}

#[test]
fn the_status_counts_each_reason_a_message_is_left_out_for() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = left_out_app(dir.path());
    log_in(&app);
    start(&app, 20, 21, &ALL);
    app.wait_idle();
    let s = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (
            field(&s, "skipped_repeated"),
            field(&s, "skipped_expired"),
            field(&s, "skipped_present")
        ),
        (json!(2), json!(3), json!(1))
    );
}

#[test]
fn count_all_runs_in_the_background_and_a_counted_chat_is_not_read_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (app, reads) = long_chat_app(dir.path(), 100_000, Duration::from_millis(1));
    let asked = std::time::Instant::now();
    let started = call(&app, "count_start", json!({"chat": 9}));
    assert!(
        asked.elapsed() < Duration::from_millis(500),
        "count_start waits for nothing"
    );
    assert_eq!(
        (field(&started, "state"), field(&started, "expected")),
        (json!("running"), json!(100_000))
    );
    let seen = count_until_done(&app);
    let counts: Vec<u64> = seen.iter().filter_map(|s| s["read"].as_u64()).collect();
    assert!(counts.windows(2).all(|w| w[0] <= w[1]), "{counts:?}");
    assert!(
        counts.iter().any(|n| *n > 0 && *n < 100_000),
        "the status grows while the walk runs"
    );
    let ended = seen.last().expect("a status");
    assert_eq!(
        (field(ended, "state"), field(ended, "read")),
        (json!("complete"), json!(100_000))
    );
    app.wait_count();

    let read_so_far = reads.load(Ordering::Relaxed);
    let p = preview(&app, 9, &ALL, false);
    assert_eq!(
        (field(&p, "selected"), field(&p, "complete")),
        (json!(100_000), json!(true))
    );
    let list = call(
        &app,
        "plan_list",
        json!({"from": 9, "kinds": ["photo"], "copy_without_label": false, "max_messages": 3}),
    );
    assert_eq!(list["complete"], true);
    assert_eq!(
        reads.load(Ordering::Relaxed),
        read_so_far,
        "the counted chat is not read again"
    );
    let again = call(&app, "count_start", json!({"chat": 9}));
    assert_eq!(
        (field(&again, "state"), field(&again, "read")),
        (json!("complete"), json!(100_000))
    );
}

#[test]
fn cancel_stops_the_count_keeps_what_it_read_and_a_new_count_continues_from_there() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (app, reads) = long_chat_app(dir.path(), 100_000, Duration::from_millis(20));
    call(&app, "count_start", json!({"chat": 9}));
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while call(&app, "count_status", Value::Null)["read"] == 0 {
        assert!(std::time::Instant::now() < deadline, "no page was read");
        std::thread::sleep(Duration::from_millis(5));
    }
    call(&app, "count_cancel", Value::Null);
    app.wait_count();
    let stopped = call(&app, "count_status", Value::Null);
    let read = stopped["read"].as_u64().expect("read");
    assert_eq!(stopped["state"], "cancelled");
    assert!(read > 0 && read < 100_000, "{read}");

    let before = reads.load(Ordering::Relaxed);
    let p = preview(&app, 9, &["photo"], false);
    assert_eq!(
        (field(&p, "selected"), field(&p, "complete")),
        (json!(read), json!(false))
    );
    assert_eq!(
        reads.load(Ordering::Relaxed),
        before,
        "the preview takes what the count read"
    );

    let resumed = call(&app, "count_start", json!({"chat": 9}));
    assert_eq!(
        resumed["read"], read,
        "a new count starts from what was read"
    );
    call(&app, "count_cancel", Value::Null);
    app.wait_count();
    assert_eq!(
        call(&app, "count_status", Value::Null)["state"],
        "cancelled"
    );
}

#[test]
fn a_second_preview_reads_nothing_until_a_transfer_or_a_logout_changes_the_chat() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (app, reads) = long_chat_app(dir.path(), 3, Duration::ZERO);
    preview(&app, 1, &ALL, false);
    let once = reads.load(Ordering::Relaxed);
    preview(&app, 1, &["photo"], true);
    call(
        &app,
        "plan_list",
        json!({"from": 1, "kinds": ALL, "copy_without_label": false}),
    );
    assert_eq!(reads.load(Ordering::Relaxed), once);

    start(&app, 1, 5, &["photo"]);
    app.wait_idle();
    let after_transfer = reads.load(Ordering::Relaxed);
    preview(&app, 1, &ALL, false);
    assert!(
        reads.load(Ordering::Relaxed) > after_transfer,
        "a transfer from the chat reads it again"
    );

    call(&app, "logout", Value::Null);
    log_in(&app);
    let after_login = reads.load(Ordering::Relaxed);
    preview(&app, 1, &ALL, false);
    assert!(reads.load(Ordering::Relaxed) > after_login);
}

#[test]
fn the_overview_shows_counts_and_the_five_newest_messages_oldest_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    assert_eq!(
        code_of(&app, "chat_overview", json!({"chat": 1})),
        ErrorCode::NotLoggedIn
    );
    log_in(&app);
    let o = call(&app, "chat_overview", json!({"chat": 1}));
    assert_eq!(
        (field(&o, "chat"), field(&o, "total")),
        (json!(1), json!(12))
    );
    assert_eq!(o["exact"], true);
    let photos = o["kinds"]
        .as_array()
        .and_then(|k| k.iter().find(|r| r["kind"] == "photo"))
        .expect("photo row");
    assert_eq!(photos["count"], 3);
    assert!(
        o["kinds"]
            .as_array()
            .expect("kinds")
            .iter()
            .all(|r| r["count"].as_u64() > Some(0))
    );
    let recent = o["recent"].as_array().expect("recent");
    assert_eq!(recent.len(), 5);
    let ids: Vec<i64> = recent.iter().filter_map(|m| m["id"].as_i64()).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "oldest first: {ids:?}");
    assert_eq!(
        code_of(&app, "chat_overview", json!({"chat": 77})),
        ErrorCode::UnknownChat
    );
}

#[test]
fn the_preview_and_the_start_take_a_date_range_and_refuse_a_backwards_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    // The demo history is sent within the first day of 1970.
    let ask = |name: &str, range: Value| {
        let mut v = json!({"from": 1, "to": 5, "kinds": ALL, "copy_without_label": false});
        v.as_object_mut()
            .expect("object")
            .extend(range.as_object().expect("range").clone());
        dispatch(&app, name, v)
    };
    let day = ask(
        "preview",
        json!({"since": "1970-01-01", "until": "1970-01-01"}),
    )
    .expect("day");
    assert_eq!(day["selected"], 12);
    // The destination (chat 5) is named and empty: nothing is already there, and the field is in the answer.
    assert_eq!(day["at_destination"], 0);
    let after = ask("preview", json!({"since": "1970-01-02", "until": ""})).expect("after");
    assert_eq!(after["selected"], 0);
    let capped = ask("preview", json!({"max_messages": 5})).expect("capped");
    assert_eq!(
        (&capped["selected"], &capped["skipped_by_limit"]),
        (&json!(5), &json!(7))
    );
    for name in ["preview", "transfer_start"] {
        let backwards = ask(name, json!({"since": "1970-01-03", "until": "1970-01-02"}));
        assert_eq!(backwards.expect_err(name).code, ErrorCode::BadDateRange);
        let garbage = ask(name, json!({"since": "soon"}));
        assert_eq!(garbage.expect_err(name).code, ErrorCode::BadDateRange);
    }
    ask(
        "transfer_start",
        json!({"until": "1970-01-01", "max_messages": 4}),
    )
    .expect("start");
    app.wait_idle();
    assert_eq!(call(&app, "transfer_status", Value::Null)["total"], 4);
}

#[test]
fn the_plan_list_has_one_line_per_unit_and_follows_the_limits() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    assert_eq!(
        code_of(
            &app,
            "plan_list",
            json!({"from": 1, "kinds": ALL, "copy_without_label": false})
        ),
        ErrorCode::NotLoggedIn
    );
    log_in(&app);
    let list = |extra: Value| {
        let mut v = json!({"from": 1, "kinds": ALL, "copy_without_label": false});
        v.as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("extra").clone());
        dispatch(&app, "plan_list", v)
    };
    let all = list(json!({})).expect("list");
    let units = all["units"].as_u64().expect("units");
    assert_eq!(all["lines"].as_array().expect("lines").len() as u64, units);
    assert_eq!(all["more"], 0);
    let first = all["lines"][0].as_str().expect("line");
    assert!(first.contains(" bytes"), "{first}");
    // With the (empty) destination named the list reads its window and keeps the preview's counts.
    let to_five = list(json!({"to": 5})).expect("with destination");
    assert_eq!(to_five["units"], all["units"]);
    let capped = list(json!({"max_messages": 2})).expect("capped");
    assert!(capped["units"].as_u64().expect("units") <= 2);
    assert_eq!(
        code_of(
            &app,
            "plan_list",
            json!({"from": 1, "kinds": [], "copy_without_label": false})
        ),
        ErrorCode::NoKinds
    );
    assert_eq!(
        list(json!({"since": "1970-01-03", "until": "1970-01-02"}))
            .expect_err("backwards")
            .code,
        ErrorCode::BadDateRange
    );
}

#[test]
fn a_report_is_saved_only_after_a_run_ended_under_a_plain_json_or_csv_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    let save = |name: &str| dispatch(&app, "report_save", json!({"file_name": name}));
    assert_eq!(
        save("r.json").expect_err("none yet").code,
        ErrorCode::NoReport
    );
    start(&app, 1, 5, &ALL);
    app.wait_idle();
    for bad in ["", "r.txt", "r", "../r.json", "sub/r.json", "..", ".json"] {
        assert_eq!(
            save(bad).expect_err(bad).code,
            ErrorCode::BadReportName,
            "{bad:?}"
        );
    }
    let json_path = save("r.json").expect("json")["path"]
        .as_str()
        .expect("path")
        .to_owned();
    assert!(json_path.ends_with("r.json"), "{json_path}");
    let text = std::fs::read_to_string(&json_path).expect("file");
    let v: Value = serde_json::from_str(&text).expect("valid json");
    assert_eq!(v["destination"], 5);
    assert_eq!(v["outcome"], "finished");
    assert_eq!(v["moved"].as_array().expect("moved").len(), 12);
    let csv_path = save("r.csv").expect("csv")["path"]
        .as_str()
        .expect("path")
        .to_owned();
    let csv = std::fs::read_to_string(csv_path).expect("file");
    assert!(csv.starts_with("section,message_id,album_first_id,detail"));
    call(&app, "transfer_reset", Value::Null);
    assert_eq!(save("r.json").expect_err("reset").code, ErrorCode::NoReport);
}

#[test]
fn a_page_by_page_run_keeps_a_report_that_can_be_saved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    let save = |name: &str| dispatch(&app, "report_save", json!({"file_name": name}));
    assert_eq!(
        save("p.json").expect_err("none yet").code,
        ErrorCode::NoReport
    );
    start_paged(&app, &json!({"page_size": 20}));
    app.wait_idle();
    let path = save("p.json").expect("saved")["path"]
        .as_str()
        .expect("path")
        .to_owned();
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("file")).expect("json");
    assert_eq!(v["destination"], 5);
    assert_eq!(v["outcome"], "finished");
    assert_eq!(v["moved"].as_array().expect("moved").len(), 12);
    assert_eq!(v["failed"], json!([]));
}

#[test]
fn a_transfer_needs_two_different_real_chats_and_a_ticked_type() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    let bad = |from: i64, to: i64, kinds: &[&str]| {
        code_of(
            &app,
            "transfer_start",
            json!({"from": from, "to": to, "kinds": kinds, "copy_without_label": false}),
        )
    };
    assert_eq!(bad(1, 1, &["text"]), ErrorCode::SameChat);
    assert_eq!(bad(1, 77, &["text"]), ErrorCode::UnknownChat);
    assert_eq!(bad(4, 5, &["text"]), ErrorCode::SecretChat);
    assert_eq!(bad(1, 4, &["text"]), ErrorCode::SecretChat);
    assert_eq!(bad(1, 5, &[]), ErrorCode::NoKinds);
}

#[test]
fn a_chat_moves_to_another_chat_of_the_same_account_and_resume_repeats_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    start(&app, 1, 5, &ALL);
    app.wait_idle();
    let status = call(&app, "transfer_status", Value::Null);
    assert_eq!(status["state"], "finished");
    assert_eq!(
        (field(&status, "done"), field(&status, "total")),
        (json!(12), json!(12))
    );
    assert_eq!(
        (field(&status, "forwarded"), field(&status, "reuploaded")),
        (json!(12), json!(0))
    );

    // A second run resumes from the state file: everything is already done.
    call(&app, "transfer_resume", Value::Null);
    app.wait_idle();
    let again = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (field(&again, "state"), field(&again, "forwarded")),
        (json!("finished"), json!(0))
    );
}

fn start_paged(app: &App, extra: &Value) -> Value {
    let mut request = json!({"from": 1, "to": 5, "kinds": ALL, "copy_without_label": false});
    for (key, value) in extra.as_object().expect("object") {
        request[key] = value.clone();
    }
    call(app, "transfer_start", request)
}

#[test]
fn a_paged_transfer_searches_by_page_and_a_second_run_copies_nothing_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    // A search nothing matches moves nothing.
    start_paged(&app, &json!({"search": "no-such-text-anywhere"}));
    app.wait_idle();
    let none = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (field(&none, "state"), field(&none, "done")),
        (json!("finished"), json!(0))
    );

    // A page size alone reads the chat by pages and moves everything.
    start_paged(&app, &json!({"page_size": 20}));
    app.wait_idle();
    let all = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (field(&all, "state"), field(&all, "done")),
        (json!("finished"), json!(12))
    );

    // The same run again copies nothing twice; a restart reads from the oldest message and still copies nothing.
    for extra in [
        json!({"page_size": 20}),
        json!({"page_size": 20, "restart": true}),
    ] {
        start_paged(&app, &extra);
        app.wait_idle();
        let again = call(&app, "transfer_status", Value::Null);
        assert_eq!(
            (
                field(&again, "state"),
                field(&again, "forwarded"),
                field(&again, "reuploaded")
            ),
            (json!("finished"), json!(0), json!(0))
        );
    }
}

#[test]
fn a_paged_run_counts_what_it_left_out_as_a_run_planned_at_once_does() {
    let counts = |page: Option<u32>| {
        let dir = tempfile::tempdir().expect("tempdir");
        let app = left_out_app(dir.path());
        log_in(&app);
        // The second run meets what the first one moved: that is no duplicate.
        let mut runs = Vec::new();
        for _ in 0..2 {
            let mut request =
                json!({"from": 20, "to": 21, "kinds": ALL, "copy_without_label": false});
            if let Some(size) = page {
                request["page_size"] = json!(size);
                // Without this the second run goes on from the saved position and reads nothing.
                request["restart"] = json!(true);
            }
            call(&app, "transfer_start", request);
            app.wait_idle();
            let s = call(&app, "transfer_status", Value::Null);
            runs.push((
                field(&s, "skipped_repeated"),
                field(&s, "skipped_expired"),
                field(&s, "skipped_present"),
            ));
        }
        runs
    };
    assert_eq!(counts(Some(2)), counts(None));
}

#[test]
fn a_page_size_or_a_search_cannot_be_combined_with_a_limit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    for extra in [
        json!({"page_size": 20, "max_messages": 3}),
        json!({"search": "x", "max_bytes": 100}),
    ] {
        let mut request = json!({"from": 1, "to": 5, "kinds": ALL, "copy_without_label": false});
        for (key, value) in extra.as_object().expect("object") {
            request[key] = value.clone();
        }
        assert_eq!(code_of(&app, "transfer_start", request), ErrorCode::Invalid);
    }
}

#[test]
fn only_the_ticked_types_move_and_a_restricted_chat_is_copied() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    start(&app, 3, 5, &["photo", "video"]);
    app.wait_idle();
    let status = call(&app, "transfer_status", Value::Null);
    assert_eq!(status["state"], "finished");
    // Chat 3 has 3 photos and 2 videos among 7 messages; the restricted chat is copied, never forwarded.
    assert_eq!(
        (
            field(&status, "total"),
            field(&status, "reuploaded"),
            field(&status, "forwarded")
        ),
        (json!(5), json!(5), json!(0))
    );
}

#[test]
fn pause_stops_the_transfer_and_resume_finishes_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::with_delay(AppPaths::under(dir.path()), true, Duration::from_millis(20));
    log_in(&app);
    start(&app, 1, 5, &ALL);
    call(&app, "transfer_pause", Value::Null);
    app.wait_idle();
    let paused = call(&app, "transfer_status", Value::Null);
    assert_eq!(paused["state"], "paused");
    assert!(paused["done"].as_u64().unwrap_or(99) < 12);
    call(&app, "transfer_resume", Value::Null);
    app.wait_idle();
    let done = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (field(&done, "state"), field(&done, "done")),
        (json!("finished"), json!(12))
    );
}

#[test]
fn logging_out_and_in_again_works_and_the_status_carries_progress_numbers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    call(&app, "logout", Value::Null);
    assert_eq!(call(&app, "account", Value::Null)["state"], "logged_out");
    log_in(&app);
    start(&app, 3, 5, &["photo", "video"]);
    app.wait_idle();
    let s = call(&app, "transfer_status", Value::Null);
    assert_eq!(s["state"], "finished");
    assert_eq!(
        (field(&s, "skipped_repeated"), field(&s, "already_done")),
        (json!(0), json!(0))
    );
    assert_eq!(field(&s, "bytes_done"), field(&s, "bytes_total"));
    assert!(s["bytes_total"].as_u64().unwrap_or(0) > 0);
    assert_eq!(s["eta_seconds"], Value::Null);
    // Running it again finds everything moved already.
    call(&app, "transfer_resume", Value::Null);
    app.wait_idle();
    let again = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (field(&again, "already_done"), field(&again, "forwarded")),
        (json!(5), json!(0))
    );
}

#[test]
fn stay_logged_in_is_a_saved_setting_and_off_forgets_the_session_at_the_next_start() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    assert_eq!(call(&app, "settings", Value::Null)["stay_logged_in"], true);
    let saved = call(&app, "settings_save", json!({"stay_logged_in": false}));
    assert_eq!(saved["stay_logged_in"], false);

    let paths = AppPaths::under(dir.path());
    paths.ensure().expect("folders");
    std::fs::create_dir_all(paths.data.join("sessions")).expect("sessions folder");
    std::fs::write(paths.session_file(), b"x").expect("fake session");
    let _kept_while_demo = demo_app(dir.path());
    assert!(paths.session_file().exists());
    let _real = App::with_delay(paths.clone(), false, Duration::ZERO);
    assert!(!paths.session_file().exists());

    call(&app, "settings_save", json!({"stay_logged_in": true}));
    std::fs::write(paths.session_file(), b"x").expect("fake session");
    let _again = App::with_delay(paths.clone(), false, Duration::ZERO);
    assert!(paths.session_file().exists());
}

fn ids_of(found: &Value) -> Vec<i64> {
    found["chats"].as_array().map_or_else(Vec::new, |c| {
        c.iter().filter_map(|r| r["id"].as_i64()).collect()
    })
}

#[test]
fn the_pickers_search_by_title_reference_or_short_text_and_a_miss_is_empty() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    let search = |q: &str| call(&app, "chat_search", json!({ "query": q }));
    let by_title = search("old fr");
    assert_eq!(
        (field(&by_title, "found_by"), ids_of(&by_title)),
        (json!("search"), vec![2])
    );
    let by_link = search("https://t.me/archive_chat");
    assert_eq!(
        (field(&by_link, "found_by"), ids_of(&by_link)),
        (json!("reference"), vec![5])
    );
    let by_id = search("3");
    assert_eq!(by_id["chats"][0]["protected"], true);
    let short = search("a");
    assert_eq!(short["found_by"], "too_short");
    assert!(ids_of(&short).contains(&5));
    assert_eq!(ids_of(&search("@nobody_here")), Vec::<i64>::new());
    assert_eq!(ids_of(&search("two words")), Vec::<i64>::new());
}

fn texts_of(page: &Value) -> Vec<(String, String)> {
    page["events"].as_array().map_or_else(Vec::new, |events| {
        events
            .iter()
            .map(|e| {
                (
                    e["text"].as_str().unwrap_or_default().to_owned(),
                    e["phase"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    })
}

fn has(page: &Value, text: &str, phase: &str) -> bool {
    texts_of(page).contains(&(text.to_owned(), phase.to_owned()))
}

#[test]
fn the_activity_shows_connecting_login_steps_and_the_transfer_without_secrets() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    let empty = call(&app, "activity", json!({"since": 0}));
    assert_eq!(empty["connection"], "not_connected");
    assert_eq!(empty["current"], Value::Null);
    assert_eq!(empty["events"], json!([]));

    log_in(&app);
    start(&app, 1, 5, &ALL);
    app.wait_idle();
    let page = call(&app, "activity", json!({"since": 0}));
    assert_eq!(page["connection"], "connected");
    assert_eq!(page["login"], "logged_in");
    assert_eq!(page["current"], Value::Null, "nothing runs any more");
    for (text, phase) in [
        ("activity.connect", "start"),
        ("activity.connect.demo", "ok"),
        ("activity.login.code_request", "start"),
        ("activity.login.code_sent", "ok"),
        ("activity.login.done", "ok"),
        ("activity.transfer.started", "ok"),
        ("activity.transfer.planned", "progress"),
        ("activity.transfer.finished", "ok"),
    ] {
        assert!(
            has(&page, text, phase),
            "{text} {phase} in {:?}",
            texts_of(&page)
        );
    }
    let json = page.to_string();
    assert!(!json.contains("+380501234567"), "no phone number");
    assert!(!json.contains("12345\""), "no login code");
    // Polled reads are not news.
    call(&app, "transfer_status", Value::Null);
    call(&app, "account", Value::Null);
    let next = page["next"].clone();
    let later = call(&app, "activity", json!({"since": next}));
    assert_eq!(later["events"], json!([]));
}

#[test]
fn a_failed_command_is_an_error_event_with_its_code_and_detail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    call(&app, "logout", Value::Null);
    assert_eq!(
        code_of(&app, "chat_search", json!({"query": ""})),
        ErrorCode::NotLoggedIn
    );
    let page = call(&app, "activity", json!({"since": 0}));
    assert_eq!(page["login"], "logged_out");
    let last = page["events"]
        .as_array()
        .and_then(|e| e.last())
        .cloned()
        .unwrap_or_default();
    assert_eq!(last["kind"], "chats");
    assert_eq!(last["phase"], "error");
    assert_eq!(last["code"], "not_logged_in");
    assert_eq!(last["args"], json!(["not_logged_in"]));
    assert_eq!(last["detail"], "log in first");
    // The start and the error share one operation; the reconnect after the logout is its own one in between.
    let events = page["events"].as_array().cloned().unwrap_or_default();
    let same_op: Vec<_> = events
        .iter()
        .filter(|e| e["op"] == last["op"])
        .map(|e| e["phase"].clone())
        .collect();
    assert_eq!(same_op, vec![json!("start"), json!("error")]);
    assert_eq!(events[events.len() - 2]["text"], "activity.connect.demo");
}

#[test]
fn a_session_that_cannot_open_shows_a_failed_connection() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factory: crate::session::Factory =
        Box::new(|_| Err(ApiError::new(ErrorCode::Telegram, "network unreachable")));
    let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
    assert_eq!(
        code_of(&app, "login_phone", json!({"phone": "+380501234567"})),
        ErrorCode::Telegram
    );
    let page = call(&app, "activity", json!({"since": 0}));
    assert_eq!(page["connection"], "failed");
    assert!(has(&page, "activity.connect", "start"));
    assert!(has(&page, "activity.failed", "error"));
    assert!(!page.to_string().contains("+380501234567"));
}

#[test]
fn a_flood_wait_on_search_is_its_own_coded_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factory: crate::session::Factory = Box::new(|_| {
        let mut fake = tgferry_core::fake::FakeAccount::demo();
        fake.script
            .push_back(tgferry_core::traits::TransferError::FloodWait { seconds: 9 });
        Ok(Box::new(crate::session::DemoSession::with_account(fake)))
    });
    let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
    log_in(&app);
    // The search sits the wait out; a user who gives it up gets the coded error.
    let asked = app.clone();
    let search = std::thread::spawn(move || code_of(&asked, "chat_search", json!({"query": ""})));
    let began = std::time::Instant::now();
    while call(&app, "preview_wait", json!({}))["resume_at_ms"].is_null() {
        assert!(began.elapsed() < Duration::from_secs(20), "no wait seen");
        std::thread::sleep(Duration::from_millis(10));
    }
    call(&app, "preview_cancel", json!({}));
    assert_eq!(search.join().expect("thread"), ErrorCode::FloodWait);
    assert_eq!(
        ids_of(&call(&app, "chat_search", json!({"query": ""}))).len(),
        5
    );
}

#[test]
fn a_chat_the_account_is_not_in_is_shown_marked_but_is_never_a_source_or_destination() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factory: crate::session::Factory = Box::new(|_| {
        let mut fake = tgferry_core::fake::FakeAccount::demo();
        fake.add_stranger(
            77,
            "Family recipes",
            tgferry_core::model::ChatKind::Channel,
            2,
        );
        fake.add_stranger(
            78,
            "Family stranger",
            tgferry_core::model::ChatKind::Private,
            1,
        );
        Ok(Box::new(crate::session::DemoSession::with_account(fake)))
    });
    let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
    log_in(&app);
    let found = call(&app, "chat_search", json!({"query": "family"}));
    let marks: Vec<(Value, Value)> = found["chats"]
        .as_array()
        .expect("chats")
        .iter()
        .map(|c| (field(c, "id"), field(c, "member")))
        .collect();
    assert_eq!(
        marks,
        [
            (json!(1), json!(true)),
            (json!(77), json!(false)),
            (json!(78), json!(false))
        ]
    );
    let start_code = |from: i64, to: i64| {
        code_of(
            &app,
            "transfer_start",
            json!({"from": from, "to": to, "kinds": ["photo"], "copy_without_label": false}),
        )
    };
    assert_eq!(
        start_code(1, 78),
        ErrorCode::NotMember,
        "a stranger as destination"
    );
    assert_eq!(
        start_code(77, 5),
        ErrorCode::NotMember,
        "a channel never joined as source"
    );
    assert_eq!(
        code_of(
            &app,
            "preview",
            json!({"from": 77, "kinds": ["photo"], "copy_without_label": false})
        ),
        ErrorCode::NotMember
    );
    assert_eq!(call(&app, "transfer_status", Value::Null)["state"], "idle");
}

#[test]
fn a_chat_list_without_counts_says_so_and_the_preview_reads_the_chat() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factory: crate::session::Factory = Box::new(|_| {
        let mut fake = tgferry_core::fake::FakeAccount::demo();
        for c in &mut fake.chats {
            c.content = tgferry_core::model::ContentStats::default();
        }
        Ok(Box::new(crate::session::DemoSession::with_account(fake)))
    });
    let app = App::with_factory(AppPaths::under(dir.path()), factory, false, Duration::ZERO);
    log_in(&app);
    let chats = call(&app, "chat_search", json!({"query": ""}));
    let first = &chats["chats"][0];
    assert_eq!(
        (field(first, "counted"), field(first, "total")),
        (json!(false), json!(0))
    );
    let p = preview(&app, 1, &ALL, false);
    assert_eq!(p["selected"], 12);
}

#[test]
fn deleting_needs_a_finished_transfer_and_the_confirmed_count() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    assert_eq!(
        code_of(&app, "delete_preview", Value::Null),
        ErrorCode::NotFinished
    );
    assert_eq!(
        code_of(&app, "delete_run", json!({"confirm_count": 0})),
        ErrorCode::NotFinished
    );
    start(&app, 3, 5, &["photo", "video"]);
    app.wait_idle();

    let info = call(&app, "delete_preview", Value::Null);
    assert_eq!(
        (field(&info, "count"), field(&info, "title")),
        (json!(5), json!("Protected channel"))
    );
    assert_eq!(
        code_of(&app, "delete_run", json!({"confirm_count": 4})),
        ErrorCode::ConfirmMismatch
    );
    // Nothing was deleted by the refused call.
    assert_eq!(call(&app, "delete_preview", Value::Null)["count"], 5);

    let done = call(&app, "delete_run", json!({"confirm_count": 5}));
    assert_eq!(
        (
            field(&done, "requested"),
            field(&done, "deleted"),
            field(&done, "failed")
        ),
        (json!(5), json!(5), json!(0))
    );
    assert_eq!(call(&app, "delete_preview", Value::Null)["count"], 0);
    // Only the ticked types went: the other messages of the chat are still there.
    let listing = call(&app, "chat_search", json!({"query": "protected"}));
    assert_eq!(ids_of(&listing), vec![3]);
    assert_eq!(listing["chats"][0]["total"], 2);
}

#[test]
fn credentials_are_saved_and_never_returned() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    let info = call(
        &app,
        "credentials_save",
        json!({"api_id": 7, "api_hash": "abababababababab"}),
    );
    assert_eq!(info, json!({"configured": true, "api_id": 7}));
    assert!(!info.to_string().contains("abababababababab"));
    assert_eq!(
        code_of(
            &app,
            "credentials_save",
            json!({"api_id": 7, "api_hash": "x"})
        ),
        ErrorCode::Invalid
    );
}

#[test]
fn a_forward_the_chat_refuses_becomes_a_copy_and_the_activity_says_so_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Chat 1 is not marked protected, so the plan forwards; the account refuses at run time.
    let factory: crate::session::Factory = Box::new(|_| {
        let mut fake = tgferry_core::fake::FakeAccount::demo();
        fake.forward_refused.insert(1);
        Ok(Box::new(crate::session::DemoSession::with_account(fake)))
    });
    let app = App::with_factory(AppPaths::under(dir.path()), factory, true, Duration::ZERO);
    log_in(&app);
    start(&app, 1, 5, &["photo"]);
    app.wait_idle();
    let status = call(&app, "transfer_status", Value::Null);
    assert_eq!(
        (field(&status, "forwarded"), field(&status, "reuploaded")),
        (json!(0), json!(3))
    );
    let page = call(&app, "activity", json!({"since": 0}));
    let told = texts_of(&page)
        .iter()
        .filter(|(text, _)| text == "activity.transfer.copy_instead")
        .count();
    assert_eq!(told, 1);
    assert!(has(&page, "activity.transfer.copy_instead", "progress"));
}

#[test]
fn a_panic_shows_as_an_internal_error_without_its_message() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    app.install_panic_note();
    let crashed = std::thread::spawn(|| panic!("secret text 12345")).join();
    assert!(crashed.is_err());
    let page = call(&app, "activity", json!({"since": 0}));
    let events = page["events"].as_array().cloned().unwrap_or_default();
    let panic = events
        .iter()
        .find(|e| e["text"] == "activity.panic")
        .expect("panic event");
    assert_eq!(
        (
            panic["phase"].clone(),
            panic["kind"].clone(),
            panic["code"].clone()
        ),
        (json!("error"), json!("app"), json!("internal"))
    );
    assert!(
        panic["detail"]
            .as_str()
            .is_some_and(|d| d.contains("commands_test.rs"))
    );
    assert!(!page.to_string().contains("secret text"));
}

#[test]
fn the_activity_says_where_the_login_session_goes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    // A real-mode app over the fake account: the session file rules apply.
    let real = || {
        App::with_factory(
            paths.clone(),
            crate::session::demo_factory(),
            false,
            Duration::ZERO,
        )
    };
    let app = real();
    log_in(&app);
    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.session.saved", "ok"));

    call(&app, "settings_save", json!({"stay_logged_in": false}));
    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.settings.stay_off", "ok"));

    std::fs::create_dir_all(paths.data.join("sessions")).expect("sessions folder");
    std::fs::write(paths.session_file(), b"x").expect("fake session");
    call(&app, "logout", Value::Null);
    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.session.removed", "ok"));

    log_in(&app);
    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.session.not_kept", "ok"));

    std::fs::write(paths.session_file(), b"x").expect("fake session");
    let next_start = real();
    let page = call(&next_start, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.session.forgotten", "ok"));

    call(&app, "settings_save", json!({"stay_logged_in": true}));
    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.settings.stay_on", "ok"));
}

#[test]
fn the_form_can_tell_where_a_page_by_page_run_stands() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = demo_app(dir.path());
    log_in(&app);
    let ask = |extra: &Value| {
        let mut request = json!({"from": 1, "to": 5, "kinds": ALL});
        for (key, value) in extra.as_object().expect("object") {
            request[key] = value.clone();
        }
        call(&app, "saved_position", request)
    };
    let none = ask(&json!({}));
    assert_eq!(
        (
            field(&none, "kind"),
            field(&none, "moved"),
            field(&none, "saved_at_ms")
        ),
        (json!("none"), json!(0), Value::Null)
    );
    start_paged(&app, &json!({"page_size": 20}));
    app.wait_idle();
    let saved = ask(&json!({"search": "  "}));
    assert_eq!(
        (field(&saved, "kind"), field(&saved, "moved")),
        (json!("this_choice"), json!(12))
    );
    assert!(saved["after"].is_number() && saved["saved_at_ms"].is_number());
    let other = ask(&json!({"since": "2020-01-01"}));
    assert_eq!(
        (
            field(&other, "kind"),
            field(&other, "after"),
            field(&other, "moved")
        ),
        (json!("other_choice"), Value::Null, json!(12))
    );
}

struct FailingLogin {
    inner: tgferry_core::fake::DemoLogin,
    error: Option<TransferError>,
}

impl Login for FailingLogin {
    fn request_code(&mut self, phone: &str) -> CallResult<LoginStep> {
        self.inner.request_code(phone)
    }

    fn submit_code(&mut self, code: &str) -> CallResult<LoginStep> {
        self.inner.submit_code(code)
    }

    fn submit_password(&mut self, password: &str) -> CallResult<LoginStep> {
        self.inner.submit_password(password)
    }

    fn step(&self) -> LoginStep {
        self.inner.step()
    }

    fn sign_out(&mut self) -> CallResult<()> {
        match self.error.take() {
            Some(e) => Err(e),
            None => self.inner.sign_out(),
        }
    }
}

struct FailingSignOut {
    login: FailingLogin,
    account: tgferry_core::fake::FakeAccount,
}

impl crate::session::Session for FailingSignOut {
    fn login(&mut self) -> &mut dyn Login {
        &mut self.login
    }

    fn account(&mut self) -> &mut dyn Account {
        &mut self.account
    }
}

fn failing_logout_app(paths: &AppPaths, error: TransferError) -> App {
    let factory: crate::session::Factory = Box::new(move |_| {
        Ok(Box::new(FailingSignOut {
            login: FailingLogin {
                inner: tgferry_core::fake::DemoLogin::default(),
                error: Some(error.clone()),
            },
            account: tgferry_core::fake::FakeAccount::demo(),
        }))
    });
    App::with_factory(paths.clone(), factory, false, Duration::ZERO)
}

#[test]
fn logout_clears_local_state_and_session_file_even_when_sign_out_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let app = failing_logout_app(&paths, TransferError::Transient("offline".to_owned()));
    log_in(&app);
    let session = paths.session_file();
    tgferry_core::session_store::prepare(&session).expect("session");
    let side = tgferry_core::session_store::files(&session)[1].clone();
    std::fs::write(&side, b"x").expect("side file");

    let err = dispatch(&app, "logout", Value::Null).expect_err("server error is reported");
    assert_eq!(err.code, ErrorCode::Telegram);
    assert!(err.message.contains("Telegram was not told"), "{err}");
    assert!(err.message.contains("Settings, Devices"), "{err}");
    assert!(err.message.contains("offline"), "{err}");
    assert!(!session.exists() && !side.exists());
    assert_eq!(call(&app, "account", Value::Null)["state"], "logged_out");

    let page = call(&app, "activity", json!({"since": 0}));
    assert_eq!(page["login"], "logged_out");
    assert_eq!(page["connection"], "not_connected");
    assert!(has(&page, "activity.session.removed", "ok"));
    assert!(has(&page, "activity.logout.local_only", "error"));
    assert_eq!(
        code_of(&app, "chat_search", json!({"query": ""})),
        ErrorCode::NotLoggedIn
    );
}

#[test]
fn logout_counts_a_flood_wait_and_still_clears_the_local_session() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let app = failing_logout_app(&paths, TransferError::FloodWait { seconds: 45 });
    log_in(&app);
    let session = paths.session_file();
    tgferry_core::session_store::prepare(&session).expect("session");

    let err = dispatch(&app, "logout", Value::Null).expect_err("flood wait is reported");
    assert_eq!(err.code, ErrorCode::FloodWait);
    assert_eq!(err.wait_seconds, Some(45));
    assert!(!session.exists());
    assert_eq!(call(&app, "account", Value::Null)["state"], "logged_out");
    assert_eq!(
        call(&app, "transfer_status", Value::Null)["waits_last_hour"],
        1
    );

    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.wait.count", "retry"));
    assert!(has(&page, "activity.logout.local_only", "error"));
}

#[test]
fn logout_is_refused_while_a_transfer_is_running() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let app = App::with_factory(
        paths.clone(),
        crate::session::demo_factory(),
        false,
        Duration::from_millis(50),
    );
    log_in(&app);
    let session = paths.session_file();
    tgferry_core::session_store::prepare(&session).expect("session");

    start(&app, 1, 5, &ALL);
    let err = dispatch(&app, "logout", Value::Null).expect_err("busy");
    assert_eq!(err.code, ErrorCode::Busy);
    assert!(session.exists(), "the session file stays while busy");
    assert_eq!(call(&app, "account", Value::Null)["state"], "logged_in");

    let page = call(&app, "activity", json!({"since": 0}));
    assert!(has(&page, "activity.failed", "error"));
    assert!(!has(&page, "activity.logout.local_only", "error"));

    call(&app, "transfer_cancel", Value::Null);
    app.wait_idle();
}
