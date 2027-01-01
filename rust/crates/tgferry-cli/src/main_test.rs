//! Tests of `main.rs`.

use super::*;

/// Answers from a script; asking for more than the script holds fails the test.
struct Script(std::collections::VecDeque<&'static str>);

impl Script {
    fn new(answers: &[&'static str]) -> Self {
        Self(answers.iter().copied().collect())
    }
    fn next(&mut self) -> std::io::Result<String> {
        self.0
            .pop_front()
            .map(str::to_owned)
            .ok_or_else(|| std::io::Error::other("the script ran out of answers"))
    }
}

impl Prompt for Script {
    fn line(&mut self, _: &str) -> std::io::Result<String> {
        self.next()
    }
    fn secret(&mut self, _: &str) -> std::io::Result<String> {
        self.next()
    }
}

fn run_with(
    args: &[&str],
    root: &std::path::Path,
    answers: &[&'static str],
) -> (Result<(), CliError>, String) {
    let cli = Cli::try_parse_from(std::iter::once("tgferry-cli").chain(args.iter().copied()))
        .expect("args");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let r = run(
        cli,
        &AppPaths::under(root),
        &mut Script::new(answers),
        &mut out,
        &Screen::new(&mut err, false, &Instant::now),
    );
    (r, String::from_utf8(out).expect("utf8"))
}

fn run_args(args: &[&str], root: &std::path::Path) -> (Result<(), CliError>, String) {
    run_with(args, root, &[])
}

#[test]
fn copy_takes_a_negative_channel_id_as_the_value_of_from_and_to() {
    let cli = Cli::try_parse_from([
        "tgferry-cli",
        "copy",
        "--from",
        "-1001234567890",
        "--to",
        "-1009876543210",
    ]);
    assert!(cli.is_ok(), "{:?}", cli.map(|_| ()));
}

#[test]
fn demo_login_walks_phone_code_and_password() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (r, out) = run_with(
        &["login", "--demo"],
        dir.path(),
        &["+380501234567", "11111"],
    );
    r.expect("login");
    assert!(out.contains("logged in"), "{out}");
    let (r, out) = run_with(
        &["login", "--demo"],
        dir.path(),
        &["+380501234567", "22222", "demo"],
    );
    r.expect("login with password");
    assert!(out.contains("logged in"), "{out}");
}

#[test]
fn a_wrong_code_or_password_stops_with_telegrams_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (r, _) = run_with(
        &["login", "--demo"],
        dir.path(),
        &["+380501234567", "00000"],
    );
    assert!(
        r.expect_err("bad code")
            .to_string()
            .contains("PHONE_CODE_INVALID")
    );
    let (r, _) = run_with(
        &["login", "--demo"],
        dir.path(),
        &["+380501234567", "22222", "wrong"],
    );
    assert!(
        r.expect_err("bad password")
            .to_string()
            .contains("PASSWORD_HASH_INVALID")
    );
}

#[test]
fn the_api_keys_are_asked_once_saved_private_and_never_printed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let keys =
        credentials(&paths, &mut Script::new(&["12345", "secret-hash-value"])).expect("typed");
    assert_eq!(keys.api_id, 12345);
    assert!(!format!("{keys:?}").contains("secret-hash-value"));
    // The second time nothing is asked: an empty script would fail.
    let again = credentials(&paths, &mut Script::new(&[])).expect("saved");
    assert_eq!(again, keys);
    assert!(tgferry_core::session_store::is_private(&paths.credentials_file()).expect("mode"));
}

#[test]
fn bad_api_keys_are_refused_before_anything_is_saved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    assert!(credentials(&paths, &mut Script::new(&["abc", "x"])).is_err());
    assert!(credentials(&paths, &mut Script::new(&["1", ""])).is_err());
    assert!(!paths.credentials_file().exists());
}

#[test]
fn logout_deletes_the_session_file_and_its_side_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    let session = paths.session_file();
    tgferry_core::session_store::prepare(&session).expect("session");
    let side = tgferry_core::session_store::files(&session)[1].clone();
    std::fs::write(&side, b"x").expect("side");
    let (r, out) = run_args(&["logout"], dir.path());
    r.expect("logout");
    assert!(out.contains("deleted"), "{out}");
    assert!(!session.exists() && !side.exists());
    let (r, out) = run_args(&["logout"], dir.path());
    r.expect("again");
    assert!(out.contains("no session file"), "{out}");
}

#[test]
fn counts_fill_the_per_type_numbers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (r, out) = run_args(&["list", "--demo", "--counts"], dir.path());
    r.expect("list");
    assert!(out.contains("total messages: 27"), "{out}");
}

#[test]
fn list_demo_prints_counts_per_type_and_the_total() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (r, out) = run_args(&["list", "--demo"], dir.path());
    r.expect("list");
    assert!(
        out.contains("Family") && out.contains("photo") && out.contains("total messages: 27"),
        "{out}"
    );
}

#[test]
fn copy_dry_run_writes_no_state_and_copy_then_rerun_is_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let s = state.to_str().expect("path");
    let base = [
        "copy",
        "--demo",
        "--from",
        "1",
        "--to",
        "5",
        "--state-file",
        s,
    ];
    let mut dry = base.to_vec();
    dry.push("--dry-run");
    let (r, out) = run_args(&dry, dir.path());
    r.expect("dry run");
    assert!(
        out.contains("plan: 12 messages") && out.contains("by forward"),
        "{out}"
    );
    assert!(!state.exists());

    let (r, out) = run_args(&base, dir.path());
    r.expect("copy");
    assert!(
        out.contains("finished: 12/12 done (12 forwarded, 0 re-uploaded, 0 failed)"),
        "{out}"
    );

    let (r, out) = run_args(&base, dir.path());
    r.expect("rerun");
    assert!(out.contains("plan: 0 messages"), "{out}");
}

#[test]
fn list_prints_one_line_per_unit_after_the_plan_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let s = state.to_str().expect("path");
    let args = [
        "copy",
        "--demo",
        "--from",
        "1",
        "--to",
        "5",
        "--state-file",
        s,
        "--dry-run",
        "--list",
    ];
    let (r, out) = run_args(&args, dir.path());
    r.expect("list");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("plan: 12 messages"), "{out}");
    let units = lines.len() - 1;
    assert!(
        units >= 1 && lines[1..].iter().all(|l| l.contains(" bytes")),
        "{out}"
    );
    assert!(!state.exists());
}

#[test]
fn a_bad_report_extension_is_refused_before_the_run_and_a_good_one_is_written() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let s = state.to_str().expect("path");
    let bad = dir.path().join("r.txt");
    let bad_arg = bad.to_str().expect("path");
    let base = [
        "copy",
        "--demo",
        "--from",
        "1",
        "--to",
        "5",
        "--state-file",
        s,
    ];
    let mut args = base.to_vec();
    args.extend_from_slice(&["--report", bad_arg]);
    let (r, _) = run_args(&args, dir.path());
    assert!(r.expect_err("ext").to_string().contains(".json or .csv"));
    assert!(!state.exists() && !bad.exists());

    let good = dir.path().join("r.json");
    let good_arg = good.to_str().expect("path");
    let mut args = base.to_vec();
    args.extend_from_slice(&["--report", good_arg]);
    let (r, out) = run_args(&args, dir.path());
    r.expect("copy with report");
    assert!(out.contains("report written"), "{out}");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&good).expect("read")).expect("json");
    assert_eq!(json["destination"], 5);
    assert_eq!(json["outcome"], "finished");
}

#[test]
fn a_date_range_and_the_limits_cut_the_plan_and_a_backwards_range_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let s = state.to_str().expect("path");
    let plan_of = |extra: &[&str]| {
        let mut args = vec![
            "copy",
            "--demo",
            "--from",
            "1",
            "--to",
            "5",
            "--state-file",
            s,
            "--dry-run",
        ];
        args.extend_from_slice(extra);
        run_args(&args, dir.path())
    };
    // The demo history is sent within the first day of 1970.
    let (r, out) = plan_of(&["--since", "1970-01-01", "--until", "1970-01-01"]);
    r.expect("whole day");
    assert!(out.contains("plan: 12 messages"), "{out}");
    let (r, out) = plan_of(&["--since", "1970-01-02"]);
    r.expect("after");
    assert!(out.contains("plan: 0 messages"), "{out}");
    let (r, out) = plan_of(&["--max-messages", "5"]);
    r.expect("max");
    assert!(
        out.contains("plan: 5 messages") && out.contains("7 by limit"),
        "{out}"
    );
    let (r, out) = plan_of(&["--since", "1970-01-03", "--until", "1970-01-02"]);
    let err = r.expect_err("backwards").to_string();
    assert!(err.contains("after the end date"), "{err} {out}");
    let (r, _) = plan_of(&["--since", "01.01.1970"]);
    assert!(r.expect_err("format").to_string().contains("YYYY-MM-DD"));
    assert!(!state.exists());
}

#[test]
fn the_plan_line_counts_the_files_already_at_the_destination() {
    let plan = plan::CopyPlan {
        mode: Method::Forward,
        entries: Vec::new(),
        skipped_duplicates: 1,
        skipped_expired: 2,
        bytes: 0,
        skipped_by_limit: 3,
        skipped_present: 4,
    };
    let mut out = Vec::new();
    print_plan(&mut out, &plan).expect("write");
    assert_eq!(
        String::from_utf8(out).expect("utf8"),
        "plan: 0 messages (0 albums, 0 units) (0 bytes) by forward; skipped: 1 duplicates, 2 expired, 3 by limit, 4 at the destination\n"
    );
}

#[test]
fn only_the_chosen_kinds_move_and_a_restricted_chat_is_copied() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let s = state.to_str().expect("path");
    let (r, out) = run_args(
        &[
            "copy",
            "--demo",
            "--from",
            "3",
            "--to",
            "5",
            "--kind",
            "photo",
            "--kind",
            "video",
            "--state-file",
            s,
        ],
        dir.path(),
    );
    r.expect("copy");
    assert!(
        out.contains("plan: 5 messages")
            && out.contains("by copy")
            && out.contains("finished: 5/5 done (0 forwarded, 5 re-uploaded"),
        "{out}"
    );
}

#[test]
fn bad_chats_and_kinds_are_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let args = |from: &'static str, to: &'static str| {
        run_args(
            &["copy", "--demo", "--from", from, "--to", to, "--dry-run"],
            dir.path(),
        )
        .0
    };
    assert!(
        args("1", "1")
            .expect_err("same")
            .to_string()
            .contains("same chat")
    );
    assert!(
        args("1", "77")
            .expect_err("unknown")
            .to_string()
            .contains("unknown chat")
    );
    assert!(
        args("4", "5")
            .expect_err("secret")
            .to_string()
            .contains("secret")
    );
    let bad = Cli::try_parse_from([
        "tgferry-cli",
        "copy",
        "--from",
        "1",
        "--to",
        "2",
        "--kind",
        "nope",
    ]);
    assert!(bad.is_err());
}

#[test]
fn without_demo_the_build_says_what_to_do() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (r, _) = run_args(&["list"], dir.path());
    let text = r.expect_err("no client").to_string();
    // Without the feature: no client in the build. With it: no keys yet. Neither touches the network.
    assert!(
        text.contains("--demo") || text.contains("tgferry-cli login"),
        "{text}"
    );
}

/// What a command said on a plain (not terminal) stderr, on a fake account of the test's own. Every look at the
/// clock is ten seconds after the last, so no count is held back; waits are not slept.
fn said_on(account: &mut FakeAccount, args: &[&str]) -> (String, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let mut all = vec!["tgferry-cli"];
    all.extend_from_slice(args);
    let copying = args.first() == Some(&"copy");
    if copying {
        all.extend_from_slice(&["--state-file", state.to_str().expect("path")]);
    }
    let cli = Cli::try_parse_from(all).expect("args");
    let ticks = std::cell::Cell::new(0_u64);
    let start = Instant::now();
    let now = || {
        ticks.set(ticks.get() + 10);
        start + std::time::Duration::from_secs(ticks.get())
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let screen = Screen::new(&mut err, false, &now);
    let mut pause = |_: std::time::Duration| {};
    let mut sleeper = Countdown::new(&screen, WaitLog::default(), &mut pause);
    match cli.command {
        Command::List { json, counts, .. } => {
            list_on(account, json, counts, &mut out, &mut sleeper, &screen)
        }
        Command::Copy(args) => copy_on(
            account,
            *args,
            &AppPaths::under(dir.path()),
            &mut out,
            &mut sleeper,
            &screen,
        ),
        _ => panic!("list or copy"),
    }
    .expect("run");
    (
        String::from_utf8(out).expect("utf8"),
        String::from_utf8(err).expect("utf8"),
    )
}

#[test]
fn a_wait_met_by_list_reaches_the_wait_file_of_the_command_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("waits.json");
    let mut account = big_account(1);
    account
        .script
        .push_back(tgferry_core::traits::TransferError::FloodWait { seconds: 7 });
    let ticks = std::cell::Cell::new(0_u64);
    let start = Instant::now();
    let now = || {
        ticks.set(ticks.get() + 10);
        start + std::time::Duration::from_secs(ticks.get())
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let screen = Screen::new(&mut err, false, &now);
    let mut pause = |_: std::time::Duration| {};
    let mut sleeper = Countdown::new(&screen, WaitLog::load(file.clone()), &mut pause);
    list_on(&mut account, false, false, &mut out, &mut sleeper, &screen).expect("listed");
    let now_ms = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_millis(),
    )
    .expect("ms");
    assert_eq!(WaitLog::load(file).recent(now_ms).count, 1);
}

/// A source chat (7) of `count` photos and an empty destination (8).
fn big_account(count: usize) -> FakeAccount {
    let mut account = FakeAccount::default();
    account.add_chat(7, "Big", ChatKind::Group, false, count);
    account.add_chat(8, "Empty", ChatKind::Group, false, 0);
    account
}

/// The lines of `said` hold `expected` in this order.
fn in_order(said: &str, expected: &[&str]) {
    let mut lines = said.lines();
    for part in expected {
        assert!(lines.any(|l| l.contains(part)), "no {part:?} in:\n{said}");
    }
}

#[test]
fn the_chat_list_and_the_destination_read_show_a_count() {
    let mut account = big_account(3);
    account.add_chat(8, "Full", ChatKind::Group, false, 4);
    let (_, said) = said_on(&mut account, &["copy", "--from", "7", "--to", "8"]);
    in_order(&said, &["chats so far", "destination messages read"]);
}

#[test]
fn a_copy_names_each_step_and_counts_while_reading_and_moving() {
    let mut account = big_account(250);
    account.flood_after = Some((3, 90));
    let (out, said) = said_on(&mut account, &["copy", "--from", "7", "--to", "8"]);
    in_order(
        &said,
        &[
            "listing the chats",
            "2 chats listed",
            "reading the source history",
            "100 messages read",
            "200 messages read",
            "source read: 250 messages, 250 of the chosen types",
            "reading the destination",
            "moving 250 units",
            "3/250 units done",
            "Telegram asked to wait 90 s",
            "continuing in 1:31",
            "Telegram's wait is over",
            "250/250 units done, 0 failed",
        ],
    );
    assert!(
        out.starts_with("plan: 250 messages") && out.contains("finished: 250/250 done"),
        "{out}"
    );
    assert!(!out.contains("reading") && !out.contains("wait"), "{out}");
}

#[test]
fn a_paged_copy_and_its_dry_run_say_each_page_and_a_wait() {
    let args = ["copy", "--from", "7", "--to", "8", "--page-size", "100"];
    let mut account = big_account(250);
    account
        .search_script
        .push_back(tgferry_core::traits::TransferError::FloodWait { seconds: 30 });
    let (out, said) = said_on(&mut account, &[&args[..], &["--dry-run"]].concat());
    in_order(
        &said,
        &[
            "reading the destination",
            "reading page 1",
            "Telegram asked to wait 30 s",
            "page 1: 100 messages match (100 so far)",
            "reading page 3",
            "page 3: 50 messages match (250 so far)",
        ],
    );
    assert!(out.starts_with("plan: 250 messages"), "{out}");

    let (out, said) = said_on(&mut big_account(250), &args);
    in_order(
        &said,
        &[
            "reading page 1",
            "page 1: 100 messages match (100 so far)",
            "page 1: 1/100 units done so far",
            "reading page 2",
            "page 2: 101/200 units done so far",
            "page 3: 250/250 units done so far",
        ],
    );
    assert!(out.contains("finished: 250 done"), "{out}");
}

#[test]
fn list_counts_says_each_chat_and_keeps_stdout() {
    let (out, said) = said_on(&mut big_account(250), &["list", "--counts"]);
    in_order(
        &said,
        &[
            "2 chats listed",
            "counting chat 1/2: Big",
            "100 messages read",
            "200 messages read",
            "counting chat 2/2: Empty",
            "2 chats counted",
        ],
    );
    assert!(out.contains("total messages: 250"), "{out}");
    assert!(!out.contains("counting"), "{out}");
}

#[test]
fn paged_copy_searches_by_page_and_a_rerun_copies_nothing_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let s = state.to_str().expect("path");
    let base = [
        "copy",
        "--demo",
        "--from",
        "1",
        "--to",
        "5",
        "--state-file",
        s,
        "--page-size",
        "20",
        "--kind",
        "photo",
    ];
    let mut dry = base.to_vec();
    dry.push("--dry-run");
    let (r, out) = run_args(&dry, dir.path());
    r.expect("dry run");
    assert!(
        out.contains("plan: 3 messages") && out.contains("pages of up to 20"),
        "{out}"
    );
    assert!(!state.exists());

    let (r, out) = run_args(&base, dir.path());
    r.expect("paged copy");
    assert!(out.contains("finished: 3 done (3 forwarded"), "{out}");

    let (r, out) = run_args(&base, dir.path());
    r.expect("rerun");
    assert!(out.contains("finished: 0 done"), "{out}");
}

#[test]
fn paged_copy_with_page_size_writes_the_report() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let bad = dir.path().join("r.txt");
    let (r, _) = run_args(
        &[
            "copy",
            "--demo",
            "--from",
            "1",
            "--to",
            "5",
            "--state-file",
            state.to_str().expect("path"),
            "--page-size",
            "20",
            "--report",
            bad.to_str().expect("path"),
        ],
        dir.path(),
    );
    assert!(r.expect_err("ext").to_string().contains(".json or .csv"));
    assert!(!state.exists() && !bad.exists());

    let mut account = big_account(3);
    let history = account.messages.get_mut(&7).expect("history");
    let first_uid = history[0].unique_id.clone();
    history[1].unique_id = first_uid;
    history[2].expired = true;
    let report = dir.path().join("paged.json");
    let (out, _) = said_on(
        &mut account,
        &[
            "copy",
            "--from",
            "7",
            "--to",
            "8",
            "--page-size",
            "20",
            "--report",
            report.to_str().expect("path"),
        ],
    );
    assert!(out.contains("report written"), "{out}");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).expect("read")).expect("json");
    assert_eq!(json["destination"], 8);
    assert_eq!(json["outcome"], "finished");
    assert_eq!(json["moved"].as_array().expect("moved").len(), 1);
    assert_eq!(json["skipped"]["duplicates"], 1);
    assert_eq!(json["skipped"]["expired"], 1);
}

#[test]
fn paged_copy_with_search_writes_the_report() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let bad = dir.path().join("r.txt");
    let (r, _) = run_args(
        &[
            "copy",
            "--demo",
            "--from",
            "1",
            "--to",
            "5",
            "--state-file",
            state.to_str().expect("path"),
            "--search",
            "holiday",
            "--report",
            bad.to_str().expect("path"),
        ],
        dir.path(),
    );
    assert!(r.expect_err("ext").to_string().contains(".json or .csv"));
    assert!(!state.exists() && !bad.exists());

    let mut account = big_account(3);
    let history = account.messages.get_mut(&7).expect("history");
    history[0].caption = Some("holiday secret".to_owned());
    history[2].caption = Some("another holiday".to_owned());
    let report = dir.path().join("search.json");
    let (out, _) = said_on(
        &mut account,
        &[
            "copy",
            "--from",
            "7",
            "--to",
            "8",
            "--search",
            "holiday",
            "--report",
            report.to_str().expect("path"),
        ],
    );
    assert!(out.contains("report written"), "{out}");
    let text = std::fs::read_to_string(&report).expect("read");
    assert!(!text.contains("holiday secret"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(json["destination"], 8);
    assert_eq!(json["outcome"], "finished");
    let moved = json["moved"].as_array().expect("moved");
    assert_eq!(moved.len(), 2);
    assert_eq!(moved[0]["first"], 1);
    assert_eq!(moved[1]["first"], 3);
}

#[test]
fn paged_report_holds_only_the_source_chat_of_a_shared_state_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = dir.path().join("s.json");
    let report = dir.path().join("second.json");
    let mut account = big_account(3);
    account.add_chat(9, "Other", ChatKind::Group, false, 2);
    for (from, extra) in [("7", false), ("9", true)] {
        let mut args = vec!["tgferry-cli", "copy", "--from", from, "--to", "8"];
        args.extend(["--state-file", state.to_str().expect("path")]);
        if extra {
            args.extend(["--page-size", "20", "--report"]);
            args.push(report.to_str().expect("path"));
        }
        let Command::Copy(args) = Cli::try_parse_from(args).expect("args").command else {
            panic!("not a copy");
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let screen = Screen::new(&mut err, false, &Instant::now);
        let mut pause = |_: std::time::Duration| {};
        let mut sleeper = Countdown::new(&screen, WaitLog::default(), &mut pause);
        copy_on(
            &mut account,
            *args,
            &AppPaths::under(dir.path()),
            &mut out,
            &mut sleeper,
            &screen,
        )
        .expect("copy");
    }
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).expect("read")).expect("json");
    assert_eq!(json["moved"].as_array().expect("moved").len(), 2);
}

#[test]
fn dry_run_list_is_refused_with_page_size_or_search() {
    for extra in [["--page-size", "20"], ["--search", "holiday"]] {
        let mut args = vec![
            "tgferry-cli",
            "copy",
            "--demo",
            "--from",
            "1",
            "--to",
            "5",
            "--dry-run",
            "--list",
        ];
        args.extend_from_slice(&extra);
        let err = Cli::try_parse_from(args).expect_err("conflict");
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
        assert!(err.to_string().contains("--list"), "{err}");
    }
    Cli::try_parse_from([
        "tgferry-cli",
        "copy",
        "--from",
        "1",
        "--to",
        "5",
        "--dry-run",
        "--search",
        "holiday",
    ])
    .expect("dry run with search alone");
}
