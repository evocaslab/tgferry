//! `tgferry-cli`: list chats with media counts (a dry run), then copy the media with resume and rate-limit handling.
//!
//! `--demo` runs on an in-memory fake account (no network, no login), which is how the commands are tried out.
#![expect(clippy::print_stdout, reason = "a command line tool prints its result")]

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tgferry_core::backoff::{self, Sleeper};
use tgferry_core::chunk;
#[cfg(any(feature = "mtproto", test))]
use tgferry_core::config::{Credentials, load_credentials, save_credentials};
use tgferry_core::fake::{DemoLogin, FakeAccount};
use tgferry_core::login::{Login, LoginStep};
use tgferry_core::model::{ChatId, ChatInfo, ChatKind, ContentFilter, ContentKind};
use tgferry_core::pace::{Intervals, Paced};
use tgferry_core::paths::AppPaths;
use tgferry_core::plan::{self, Method};
use tgferry_core::present;
use tgferry_core::report::{self, ReportFormat};
use tgferry_core::resume::{FileStore, ResumeStore};
use tgferry_core::traits::{Account, CallResult};
use tgferry_core::transfer::{self, Control, Job, Outcome};
use tgferry_core::waits::WaitLog;

#[path = "countdown.rs"]
mod countdown;
use countdown::{Countdown, continuing};

#[derive(Debug, Parser)]
#[command(
    name = "tgferry-cli",
    version = tgferry_core::version::line(),
    about = "Move messages between two chats of one Telegram account, by content type"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the config, data, logs and cache folders.
    Paths {
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// List the chats of the account with message counts per content type (dry run: nothing is moved).
    List {
        /// Use an in-memory fake account instead of Telegram.
        #[arg(long)]
        demo: bool,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
        /// Read every chat's history to count messages per content type (slow on a big account; the list alone
        /// shows chats without counts).
        #[arg(long)]
        counts: bool,
    },
    /// Log in to Telegram: phone, code and the 2FA password if any, typed by you. Saves the session privately.
    Login {
        /// Try the steps on a fake account (code `11111` logs in, `22222` asks for the password `demo`).
        #[arg(long)]
        demo: bool,
    },
    /// Log out: end the session on Telegram and delete the saved session file (keeps the api keys).
    Logout {
        /// Fake account: nothing is deleted.
        #[arg(long)]
        demo: bool,
    },
    /// Move messages of one chat to another chat of the same account (the source is never changed).
    Copy(Box<CopyArgs>),
}

/// The arguments of `copy`.
#[derive(Debug, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is one command-line switch"
)]
struct CopyArgs {
    /// Use an in-memory fake account instead of Telegram.
    #[arg(long)]
    demo: bool,
    /// Source chat id.
    #[arg(long)]
    from: ChatId,
    /// Destination chat id.
    #[arg(long)]
    to: ChatId,
    /// Content type to move (repeat the flag); all types when absent. One of: `text`, `photo`, `video`,
    /// `document`, `voice_note`, `audio`, `sticker_gif`, `link`, `poll_or_location`, `other`.
    #[arg(long = "kind", value_parser = clap::value_parser!(ContentKind))]
    kinds: Vec<ContentKind>,
    /// Send copies without the source label even where forwarding works.
    #[arg(long)]
    copy_without_label: bool,
    /// Only messages sent on or after this day, `YYYY-MM-DD` (UTC). An album counts by its first message.
    #[arg(long)]
    since: Option<String>,
    /// Only messages sent on or before this day, `YYYY-MM-DD` (UTC, to the end of that day).
    #[arg(long)]
    until: Option<String>,
    /// Stop before the album or message that would take the plan over this many messages.
    #[arg(long)]
    max_messages: Option<u64>,
    /// Stop before the album or message that would take the plan over this many bytes.
    #[arg(long)]
    max_bytes: Option<u64>,
    /// Big chats: read the source this many matches at a time (at least 20) instead of listing it whole, copy
    /// page by page and keep a cursor in the state file, so a stopped run goes on where it stopped. Needs no
    /// `--max-messages` or `--max-bytes`. `--search` turns it on with the default of 500.
    #[arg(long, conflicts_with_all = ["max_messages", "max_bytes"])]
    page_size: Option<usize>,
    /// Only messages whose caption or text contains this (case ignored); turns the paged mode on.
    #[arg(long, conflicts_with_all = ["max_messages", "max_bytes"])]
    search: Option<String>,
    /// Paged mode: ignore the saved cursor and read from the oldest message (what is moved is still skipped).
    #[arg(long)]
    restart: bool,
    /// Show the plan and stop.
    #[arg(long)]
    dry_run: bool,
    /// With `--dry-run`: after the plan line, one line per unit (first id, kind, bytes; albums list their ids).
    #[arg(long, requires = "dry_run")]
    list: bool,
    /// After the run, write a report (moved, skipped, failed, destination, times) to this `.json` or `.csv` file.
    #[arg(long, conflicts_with = "dry_run")]
    report: Option<PathBuf>,
    /// Resume state file (default: in the data folder).
    #[arg(long)]
    state_file: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Run(#[from] transfer::RunError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

fn msg(text: &str) -> CliError {
    CliError::Message(text.to_owned())
}

fn call<T>(r: Result<T, tgferry_core::traits::TransferError>) -> Result<T, CliError> {
    r.map_err(|e| CliError::Message(e.to_string()))
}

fn open_account(demo: bool, paths: &AppPaths) -> Result<Box<dyn Account>, CliError> {
    if demo {
        return Ok(Box::new(FakeAccount::demo()));
    }
    real::open(paths).map(|a| -> Box<dyn Account> { Box::new(a) })
}

/// Asks the user for text. Prompts go to stderr, so a command's output stays clean.
trait Prompt {
    /// One visible line.
    fn line(&mut self, label: &str) -> std::io::Result<String>;
    /// One line that is not echoed (a password or a key).
    fn secret(&mut self, label: &str) -> std::io::Result<String>;
}

/// The terminal.
#[derive(Debug, Clone, Copy)]
struct Terminal;

impl Prompt for Terminal {
    fn line(&mut self, label: &str) -> std::io::Result<String> {
        let mut err = std::io::stderr();
        write!(err, "{label}: ")?;
        err.flush()?;
        let mut text = String::new();
        std::io::stdin().read_line(&mut text)?;
        Ok(text.trim().to_owned())
    }

    fn secret(&mut self, label: &str) -> std::io::Result<String> {
        rpassword::prompt_password(format!("{label} (hidden): ")).map(|s| s.trim().to_owned())
    }
}

/// Walk a [`Login`] to the end: phone, code, and the password when Telegram asks for one. A wrong answer stops the
/// command with Telegram's reason; run it again.
fn login_flow(
    login: &mut dyn Login,
    prompt: &mut dyn Prompt,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    if login.step() == LoginStep::Done {
        writeln!(out, "already logged in")?;
        return Ok(());
    }
    let phone = prompt.line("Phone number, international format (+380...)")?;
    let mut step = call(login.request_code(&phone))?;
    loop {
        step = match step {
            LoginStep::Done => break,
            LoginStep::NeedPhone => return Err(msg("the login did not start")),
            LoginStep::NeedCode => {
                let code = prompt.line("Login code (sent to your Telegram app)")?;
                call(login.submit_code(&code))?
            }
            LoginStep::NeedPassword => {
                let password = prompt.secret("Two-step verification password")?;
                call(login.submit_password(&password))?
            }
        };
    }
    writeln!(out, "logged in")?;
    Ok(())
}

/// The saved api keys, or the ones the user types now (saved private, once).
#[cfg(any(feature = "mtproto", test))]
fn credentials(paths: &AppPaths, prompt: &mut dyn Prompt) -> Result<Credentials, CliError> {
    let file = paths.credentials_file();
    if let Some(saved) = load_credentials(&file).map_err(|e| CliError::Message(e.to_string()))? {
        return Ok(saved);
    }
    let api_id = prompt
        .line("api_id from my.telegram.org (a number)")?
        .parse::<i32>()
        .map_err(|_| msg("api_id is a number"))?;
    let api_hash = prompt.secret("api_hash from my.telegram.org")?;
    if api_hash.is_empty() {
        return Err(msg("api_hash is empty"));
    }
    let keys = Credentials { api_id, api_hash };
    save_credentials(&file, &keys).map_err(|e| CliError::Message(e.to_string()))?;
    Ok(keys)
}

/// The real client; without the `mtproto` feature the same functions say how to get it.
#[cfg(feature = "mtproto")]
mod real {
    use super::{AppPaths, CliError, call, load_credentials, msg};
    use tgferry_core::mtproto::MtprotoAccount;

    pub fn open(paths: &AppPaths) -> Result<MtprotoAccount, CliError> {
        let keys = load_credentials(&paths.credentials_file())
            .map_err(|e| CliError::Message(e.to_string()))?
            .ok_or_else(|| msg("no api keys saved yet: run `tgferry-cli login` first"))?;
        let account = call(MtprotoAccount::connect(keys, paths.session_file()))?;
        Ok(account)
    }
}

#[cfg(not(feature = "mtproto"))]
mod real {
    use super::{AppPaths, CliError, msg};
    use tgferry_core::fake::FakeAccount;

    /// Always an error: the build has no client (the `Ok` type only keeps the signature of the real one).
    pub fn open(_paths: &AppPaths) -> Result<FakeAccount, CliError> {
        Err(msg(
            "the Telegram client is not built in: pass --demo to try the commands on a fake account, or build with `--features mtproto`",
        ))
    }
}

fn login_command(
    demo: bool,
    paths: &AppPaths,
    prompt: &mut dyn Prompt,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    if demo {
        return login_flow(&mut DemoLogin::default(), prompt, out);
    }
    #[cfg(feature = "mtproto")]
    {
        let keys = credentials(paths, prompt)?;
        let mut account = call(tgferry_core::mtproto::MtprotoAccount::connect(
            keys,
            paths.session_file(),
        ))?;
        login_flow(&mut account, prompt, out)?;
        writeln!(out, "session saved in {}", paths.session_file().display())?;
        Ok(())
    }
    #[cfg(not(feature = "mtproto"))]
    {
        let _ = (prompt, out);
        real::open(paths).map(drop)
    }
}

fn logout_command(demo: bool, paths: &AppPaths, out: &mut dyn Write) -> Result<(), CliError> {
    if demo {
        return writeln!(out, "demo: nothing to log out").map_err(Into::into);
    }
    #[cfg(feature = "mtproto")]
    {
        let session = paths.session_file();
        let server = match load_credentials(&paths.credentials_file())
            .map_err(|e| CliError::Message(e.to_string()))?
        {
            Some(keys) if session.exists() => {
                match tgferry_core::mtproto::MtprotoAccount::connect(keys, session.clone()) {
                    Ok(mut account) => account.sign_out().err().map(|e| e.to_string()),
                    Err(e) => Some(e.to_string()),
                }
            }
            _ => None,
        };
        let removed = tgferry_core::session_store::forget(&session)?;
        writeln!(
            out,
            "{}",
            if removed {
                "the local session file is deleted"
            } else {
                "no session file was saved"
            }
        )?;
        if let Some(problem) = server {
            writeln!(
                out,
                "Telegram did not confirm the logout ({problem}): end this device in Telegram, Settings, Devices"
            )?;
        }
        Ok(())
    }
    #[cfg(not(feature = "mtproto"))]
    {
        let removed = tgferry_core::session_store::forget(&paths.session_file())?;
        writeln!(
            out,
            "{}",
            if removed {
                "the local session file is deleted (the build has no client: end the device in Telegram, Settings, Devices)"
            } else {
                "no session file was saved"
            }
        )?;
        Ok(())
    }
}

fn kind_name(k: ChatKind) -> &'static str {
    match k {
        ChatKind::Private => "private",
        ChatKind::Group => "group",
        ChatKind::Channel => "channel",
        ChatKind::Secret => "secret",
    }
}

fn print_chats(out: &mut dyn Write, chats: &[ChatInfo]) -> std::io::Result<()> {
    writeln!(
        out,
        "{:>14}  {:<8} {:>7}  {:<9} title",
        "id", "kind", "msgs", "protected"
    )?;
    for c in chats {
        writeln!(
            out,
            "{:>14}  {:<8} {:>7}  {:<9} {}",
            c.id,
            kind_name(c.kind),
            c.content.total(),
            if c.protected { "yes" } else { "no" },
            c.title
        )?;
        for k in ContentKind::ALL {
            let s = c.content.get(k);
            if s.count > 0 {
                writeln!(
                    out,
                    "{:>25} {:<17} {:>5} {:>10} B",
                    "",
                    k.as_str(),
                    s.count,
                    s.bytes
                )?;
            }
        }
    }
    let total: u64 = chats.iter().map(|c| c.content.total()).sum();
    writeln!(out, "total messages: {total}")
}

/// The source chat, once both ends are known and may be moved.
fn movable(all: &[ChatInfo], from: ChatId, to: ChatId) -> Result<&ChatInfo, CliError> {
    let find = |id: ChatId| {
        all.iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CliError::Message(format!("unknown chat {id}")))
    };
    let (source, destination) = (find(from)?, find(to)?);
    if source.kind == ChatKind::Secret || destination.kind == ChatKind::Secret {
        return Err(msg("secret chats cannot be moved"));
    }
    Ok(source)
}

/// `copy`: plan and move, or the paged copy of a big chat.
fn copy_command(args: CopyArgs, paths: &AppPaths, out: &mut dyn Write) -> Result<(), CliError> {
    let CopyArgs {
        demo,
        from,
        to,
        kinds,
        copy_without_label,
        since,
        until,
        max_messages,
        max_bytes,
        page_size,
        search,
        restart,
        dry_run,
        list,
        report,
        state_file,
    } = args;
    let report = report_target(report)?;
    let limits =
        plan::Limits::from_text(since.as_deref(), until.as_deref(), max_messages, max_bytes)
            .map_err(|e| CliError::Message(e.to_string()))?;
    let mut opened = open_account(demo, paths)?;
    // The fake account needs no spacing; the real one is paced so a long copy meets fewer flood waits.
    let mut paced;
    let account: &mut dyn Account = if demo {
        &mut *opened
    } else {
        paced = Paced::new(&mut *opened, Intervals::default());
        &mut paced
    };
    let mut errors = std::io::stderr();
    let live = errors.is_terminal();
    let mut pause = std::thread::sleep;
    let mut sleeper = Countdown::new(
        &mut errors,
        live,
        WaitLog::load(WaitLog::file(paths, demo)),
        &mut pause,
    );
    let all = waited(&mut sleeper, || account.chats())?;
    if from == to {
        return Err(msg("source and destination are the same chat"));
    }
    let source = movable(&all, from, to)?;
    let filter = if kinds.is_empty() {
        ContentFilter::all()
    } else {
        ContentFilter::only(kinds)
    };
    let path = state_file.unwrap_or_else(|| paths.state_file("default"));
    let mut store = FileStore::new(path);
    if page_size.is_some() || search.is_some() {
        let query = chunk::Query {
            filter,
            since: limits.since,
            until: limits.until,
            text: search,
        };
        let job = chunk::ChunkJob {
            source,
            to,
            query: &query,
            page_size: page_size.unwrap_or(chunk::DEFAULT_PAGE),
            copy_without_label,
            policy: continuing(),
            restart,
        };
        return paged(out, &job, &mut *account, &mut store, &mut sleeper, dry_run);
    }
    let messages = waited(&mut sleeper, || account.messages_of(from, &filter))?;
    let known = store.load().map_err(transfer::RunError::from)?.copied;
    // The newest part of the destination: a file already there (an interrupted earlier run, or put by hand)
    // is not sent again.
    let present = waited(&mut sleeper, || present::read(&mut *account, to))?;
    let plan = plan::build_skipping(
        source,
        &messages,
        &filter,
        &known,
        copy_without_label,
        &limits,
        &present,
    )
    .map_err(|e| CliError::Message(e.to_string()))?;
    print_plan(out, &plan)?;
    if dry_run {
        if list {
            for line in report::list_lines(&plan) {
                writeln!(out, "{line}")?;
            }
        }
        return Ok(());
    }
    execute(
        out,
        &plan,
        to,
        &mut *account,
        &mut store,
        &mut sleeper,
        report.as_ref(),
    )
}

/// One reading call, with Telegram's waits counted down and repeated.
fn waited<T>(
    sleeper: &mut dyn Sleeper,
    call_again: impl FnMut() -> CallResult<T>,
) -> Result<T, CliError> {
    call(backoff::retry(&continuing(), sleeper, call_again))
}

fn run(
    cli: Cli,
    paths: &AppPaths,
    prompt: &mut dyn Prompt,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    match cli.command {
        Command::Paths { json } => {
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(paths)?)?;
            } else {
                writeln!(out, "config: {}", paths.config.display())?;
                writeln!(out, "data:   {}", paths.data.display())?;
                writeln!(out, "logs:   {}", paths.logs.display())?;
                writeln!(out, "cache:  {}", paths.cache.display())?;
            }
            Ok(())
        }
        Command::Login { demo } => login_command(demo, paths, prompt, out),
        Command::Logout { demo } => logout_command(demo, paths, out),
        Command::List { demo, json, counts } => {
            let mut account = open_account(demo, paths)?;
            let mut chats = call(account.chats())?;
            if counts {
                for chat in &mut chats {
                    if chat.kind != ChatKind::Secret {
                        chat.content = call(account.chat_content(chat.id))?;
                    }
                }
            }
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&chats)?)?;
            } else {
                print_chats(out, &chats)?;
            }
            Ok(())
        }
        Command::Copy(args) => copy_command(*args, paths, out),
    }
}

/// The paged copy of a big chat (`--page-size`, `--search`): a count by pages with `--dry-run`, else the run.
fn paged(
    out: &mut dyn Write,
    job: &chunk::ChunkJob<'_>,
    account: &mut dyn Account,
    store: &mut FileStore,
    sleeper: &mut dyn Sleeper,
    dry_run: bool,
) -> Result<(), CliError> {
    let chunk_error = |e: chunk::ChunkError| match e {
        chunk::ChunkError::Run(e) => CliError::Run(e),
        other => CliError::Message(other.to_string()),
    };
    if dry_run {
        let found = chunk::survey(job, account, store, sleeper).map_err(chunk_error)?;
        writeln!(
            out,
            "plan: {} messages ({} albums) ({} bytes) in {} pages of up to {}; skipped: {} duplicates, {} expired, {} at the destination",
            found.messages,
            found.albums,
            found.bytes,
            found.stats.pages,
            job.page_size.max(chunk::MIN_PAGE),
            found.duplicates,
            found.expired,
            found.present
        )?;
        return Ok(());
    }
    let (outcome, progress, stats) =
        chunk::run(job, account, store, sleeper, &Control::new(), &mut |_| {})
            .map_err(chunk_error)?;
    let label = match outcome {
        Outcome::Finished => "finished".to_owned(),
        Outcome::Interrupted => "stopped".to_owned(),
        Outcome::FloodWait { seconds } => {
            format!("paused by Telegram for {seconds} s, run again later")
        }
    };
    writeln!(
        out,
        "{label}: {} done ({} forwarded, {} re-uploaded, {} failed) in {} pages, at most {} messages in memory",
        progress.done,
        progress.forwarded,
        progress.reuploaded,
        progress.failed,
        stats.pages,
        stats.max_resident
    )?;
    Ok(())
}

/// The plan line: what moves, by which method, and what was left out.
fn print_plan(out: &mut dyn Write, plan: &plan::CopyPlan) -> std::io::Result<()> {
    writeln!(
        out,
        "plan: {} messages ({} albums, {} units) ({} bytes) by {}; skipped: {} duplicates, {} expired, {} by limit, {} at the destination",
        plan.messages(),
        plan.albums(),
        plan.entries.len(),
        plan.bytes,
        match plan.mode {
            Method::Forward => "forward",
            Method::Reupload => "copy",
        },
        plan.skipped_duplicates,
        plan.skipped_expired,
        plan.skipped_by_limit,
        plan.skipped_present
    )
}

/// The `--report` path with its format; a bad extension is refused here, before the run starts.
fn report_target(path: Option<PathBuf>) -> Result<Option<(PathBuf, ReportFormat)>, CliError> {
    path.map(|p| {
        ReportFormat::for_path(&p)
            .map(|format| (p, format))
            .map_err(|e| CliError::Message(e.to_string()))
    })
    .transpose()
}

/// Now as Unix seconds (0 when the clock is before 1970).
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// Run a plan and print the outcome line.
fn execute(
    out: &mut dyn Write,
    plan: &plan::CopyPlan,
    to: ChatId,
    account: &mut dyn Account,
    store: &mut FileStore,
    sleeper: &mut dyn Sleeper,
    report: Option<&(PathBuf, ReportFormat)>,
) -> Result<(), CliError> {
    let started = unix_now();
    let job = Job {
        plan,
        to,
        policy: continuing(),
        save_every: 25,
    };
    let (outcome, progress) =
        transfer::run(&job, account, store, sleeper, &Control::new(), &mut |_| {})?;
    let label = match outcome {
        Outcome::Finished => "finished".to_owned(),
        Outcome::Interrupted => "stopped".to_owned(),
        Outcome::FloodWait { seconds } => {
            format!("paused by Telegram for {seconds} s, run again later")
        }
    };
    if let Some((path, format)) = report {
        let state = store.load().map_err(transfer::RunError::from)?;
        let short = label.split(' ').next().unwrap_or_default();
        report::Report::build(plan, &state, to, short, started, unix_now())
            .write(path, *format)
            .map_err(|e| CliError::Message(e.to_string()))?;
        writeln!(out, "report written: {}", path.display())?;
    }
    writeln!(
        out,
        "{label}: {}/{} done ({} forwarded, {} re-uploaded, {} failed)",
        progress.done, progress.total, progress.forwarded, progress.reuploaded, progress.failed
    )?;
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Some(paths) = AppPaths::resolve() else {
        println!("error: no home folder found; set TGFERRY_HOME");
        return ExitCode::FAILURE;
    };
    let _guard = paths
        .ensure()
        .ok()
        .and_then(|()| tgferry_core::logging::init_logging(&paths.logs));
    match run(cli, &paths, &mut Terminal, &mut std::io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            println!("error: {e} (log folder: {})", paths.logs.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "main_test.rs"]
mod tests;
