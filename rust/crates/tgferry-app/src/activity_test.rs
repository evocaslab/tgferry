//! Tests of `activity.rs`.

use super::*;
use crate::dto::Lang;
use crate::texts;

const T: ActivityKind = ActivityKind::Transfer;

fn note(phase: ActivityPhase) -> Note {
    Note::new(T, phase, "activity.transfer.run")
}

#[test]
fn events_get_increasing_numbers_and_keep_their_operation() {
    let mut log = ActivityLog::new();
    let op = log.new_op();
    let a = log.record(op, note(ActivityPhase::Start), 10);
    let b = log.record(op, note(ActivityPhase::Ok), 20);
    assert_eq!((a.seq, b.seq), (1, 2));
    assert_eq!((a.op, b.op), (op, op));
    assert_eq!(b.time_ms, 20);
    assert_eq!(b.text, "activity.transfer.run");
}

#[test]
fn the_current_action_is_the_newest_open_operation() {
    let mut log = ActivityLog::new();
    assert_eq!(log.current(), None);
    let first = log.new_op();
    let second = log.new_op();
    log.record(first, note(ActivityPhase::Start), 1);
    log.record(second, note(ActivityPhase::Start), 2);
    assert_eq!(log.current().map(|e| e.op), Some(second));
    log.record(second, note(ActivityPhase::Ok), 3);
    assert_eq!(log.current().map(|e| e.op), Some(first));
    // A retry keeps it open and becomes what the bar shows.
    let retry = log.record(first, note(ActivityPhase::Retry), 4);
    assert_eq!(log.current(), Some(retry));
    log.record(first, note(ActivityPhase::Cancel), 5);
    assert_eq!(log.current(), None);
}

#[test]
fn a_failure_carries_the_code_its_text_and_the_detail() {
    let mut log = ActivityLog::new();
    let e = log.single(
        Note::failed(
            ActivityKind::Chats,
            &ApiError::new(ErrorCode::NotLoggedIn, "log in first"),
        ),
        1,
    );
    assert_eq!(e.phase, ActivityPhase::Error);
    assert_eq!(e.text, "activity.failed");
    assert_eq!(e.args, vec!["not_logged_in".to_owned()]);
    assert_eq!(e.detail.as_deref(), Some("log in first"));
    assert_eq!(e.code, Some(ErrorCode::NotLoggedIn));
    assert_eq!(log.current(), None);
}

#[test]
fn a_page_holds_only_the_new_events_and_says_when_some_were_dropped() {
    let mut log = ActivityLog::new();
    for i in 0..(KEEP + 10) {
        log.single(note(ActivityPhase::Ok), i64::try_from(i).unwrap_or(0));
    }
    let (all, next, dropped) = log.after(0);
    assert_eq!(all.len(), KEEP);
    assert_eq!(next, u64::try_from(KEEP + 10).unwrap_or(0));
    assert!(dropped, "the first ten are gone");
    let (none, same, dropped) = log.after(next);
    assert_eq!(none, []);
    assert_eq!(same, next);
    assert!(!dropped);
    let (two, _, dropped) = log.after(next - 2);
    assert_eq!(two.len(), 2);
    assert!(!dropped);
}

#[test]
fn an_empty_log_drops_nothing() {
    let (events, next, dropped) = ActivityLog::new().after(0);
    assert_eq!(events, []);
    assert_eq!(next, 0);
    assert!(!dropped);
}

#[test]
fn a_flood_wait_makes_the_link_wait_until_the_time_is_over() {
    let mut log = ActivityLog::new();
    log.set_connection(ConnectionState::Connected, Some(99));
    assert_eq!(log.connection(0), (ConnectionState::Connected, None));
    log.set_connection(ConnectionState::Waiting, Some(1_000));
    assert_eq!(log.connection(500), (ConnectionState::Waiting, Some(1_000)));
    assert_eq!(log.connection(1_000), (ConnectionState::Connected, None));
}

#[test]
fn the_page_has_the_link_the_login_and_the_current_action() {
    let mut log = ActivityLog::new();
    let op = log.new_op();
    log.record(op, note(ActivityPhase::Start), 1);
    log.set_connection(ConnectionState::Connected, None);
    let page = log.page(0, LoginState::LoggedIn, 2);
    assert_eq!(page.events.len(), 1);
    assert_eq!(page.next, 1);
    assert_eq!(page.connection, ConnectionState::Connected);
    assert_eq!(page.login, LoginState::LoggedIn);
    assert_eq!(page.current.map(|e| e.op), Some(op));
}

#[test]
fn every_text_key_exists_in_both_languages() {
    for lang in [Lang::Ua, Lang::En] {
        let table = texts::table(lang);
        for key in TEXT_KEYS {
            assert!(table.contains_key(*key), "{key} missing in {lang:?}");
        }
    }
}

#[test]
fn every_command_text_is_a_known_key() {
    for c in crate::commands::COMMANDS {
        let Some(n) = for_command(c.name) else {
            continue;
        };
        assert!(TEXT_KEYS.contains(&n.start), "{}: {}", c.name, n.start);
        if let OkText::Plain(ok) = n.ok {
            assert!(TEXT_KEYS.contains(&ok), "{}: {ok}", c.name);
        }
    }
}

fn status(state: TransferState) -> TransferStatus {
    TransferStatus {
        state,
        total: 10,
        done: 7,
        forwarded: 7,
        reuploaded: 0,
        failed: 2,
        skipped_repeated: 0,
        skipped_expired: 0,
        skipped_present: 0,
        already_done: 0,
        bytes_done: 0,
        bytes_total: 0,
        file: None,
        elapsed_seconds: 0,
        speed_bps: 0,
        eta_seconds: None,
        wait_seconds: Some(900),
        resume_at_ms: None,
        reading: None,
        reading_page: None,
        reading_destination: None,
        message: Some("state file: disk full".into()),
        kinds: Vec::new(),
        chunk: None,
        chunks: None,
        waits_last_hour: 0,
        at_risk: false,
    }
}

#[test]
fn each_end_of_a_transfer_has_its_line() {
    let ok = transfer_end(&status(TransferState::Finished));
    assert_eq!(
        (ok.phase, ok.text),
        (ActivityPhase::Ok, "activity.transfer.finished")
    );
    assert_eq!(ok.args, vec!["7".to_owned(), "2".to_owned()]);
    let paused = transfer_end(&status(TransferState::Paused));
    assert_eq!(paused.phase, ActivityPhase::Cancel);
    assert_eq!(paused.args, vec!["7".to_owned(), "10".to_owned()]);
    let flood = transfer_end(&status(TransferState::FloodWait));
    assert_eq!(flood.phase, ActivityPhase::Error);
    assert_eq!(flood.code, Some(ErrorCode::FloodWait));
    assert_eq!(flood.args, vec!["900".to_owned()]);
    let failed = transfer_end(&status(TransferState::Failed));
    assert_eq!(failed.text, "activity.transfer.failed");
    assert_eq!(failed.detail.as_deref(), Some("state file: disk full"));
}

#[test]
fn a_retry_says_how_long_and_which_attempt() {
    let flood = retry_note(&RetryNotice {
        reason: RetryReason::FloodWait { seconds: 30 },
        attempt: 1,
        max_attempts: 6,
        wait: std::time::Duration::from_secs(31),
    });
    assert_eq!(flood.phase, ActivityPhase::Retry);
    assert_eq!(flood.text, "activity.retry.flood");
    assert_eq!(flood.args, vec!["31", "1", "6"]);
    assert_eq!(flood.code, Some(ErrorCode::FloodWait));
    let net = retry_note(&RetryNotice {
        reason: RetryReason::Temporary,
        attempt: 2,
        max_attempts: 6,
        wait: std::time::Duration::from_secs(4),
    });
    assert_eq!(net.text, "activity.retry.temporary");
    assert_eq!(net.args, vec!["4", "2", "6"]);
    assert_eq!(net.code, None);
}

#[test]
fn a_failed_item_names_the_message_id_and_reason_only() {
    let n = item_failed(42, "expired");
    assert_eq!(
        (n.kind, n.phase),
        (ActivityKind::Item, ActivityPhase::Error)
    );
    assert_eq!(n.args, vec!["42"]);
    assert_eq!(n.detail.as_deref(), Some("message 42: expired"));
}

#[test]
fn polled_and_startup_reads_are_not_recorded() {
    for name in [
        "about",
        "texts",
        "guide",
        "credentials",
        "settings",
        "account",
        "transfer_status",
        "activity",
    ] {
        assert!(for_command(name).is_none(), "{name}");
    }
    assert!(for_command("chat_search").is_some());
}

#[test]
fn a_result_fills_the_ok_line_with_counts_only() {
    use serde_json::json;
    let chats = for_command("chat_search").expect("chats");
    let ok = chats.end_note(&Ok(
        json!({"chats": [{"title": "Family"}, {"title": "Work"}]}),
    ));
    assert_eq!(ok.phase, ActivityPhase::Ok);
    assert_eq!(ok.text, "activity.chats.ok");
    assert_eq!(ok.args, vec!["2".to_owned()], "a count, never a title");
    let del = for_command("delete_run").expect("delete");
    let ok = del.end_note(&Ok(json!({"deleted": 3, "requested": 4, "failed": 1})));
    assert_eq!(ok.args, vec!["3".to_owned(), "4".to_owned()]);
    let login = for_command("login_code").expect("code");
    assert_eq!(
        login
            .end_note(&Ok(json!({"state": "password_needed"})))
            .text,
        "activity.login.password_needed"
    );
    assert_eq!(
        login.end_note(&Ok(json!({"state": "logged_in"}))).text,
        "activity.login.done"
    );
    let err = login.end_note(&Err(ApiError::new(
        ErrorCode::Telegram,
        "PHONE_CODE_INVALID",
    )));
    assert_eq!(err.phase, ActivityPhase::Error);
    assert_eq!(err.kind, ActivityKind::Login);
    assert_eq!(err.code, Some(ErrorCode::Telegram));
}

#[test]
fn a_failed_logout_says_local_only_except_when_busy_or_files() {
    let logout = for_command("logout").expect("logout");
    for code in [ErrorCode::Telegram, ErrorCode::FloodWait] {
        let note = logout.end_note(&Err(ApiError::new(code, "offline")));
        assert_eq!(note.phase, ActivityPhase::Error);
        assert_eq!(note.kind, ActivityKind::Login);
        assert_eq!(note.text, "activity.logout.local_only");
        assert_eq!(note.code, Some(code));
        assert_eq!(note.detail.as_deref(), Some("offline"));
    }
    for code in [ErrorCode::Busy, ErrorCode::Files] {
        let note = logout.end_note(&Err(ApiError::new(code, "stopped")));
        assert_eq!(note.text, "activity.failed");
        assert_eq!(note.code, Some(code));
    }
}
