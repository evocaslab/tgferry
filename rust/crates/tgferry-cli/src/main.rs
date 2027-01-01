//! `tgferry-cli`: list chats with media counts (a dry run), then copy the media with resume and rate-limit handling.
//!
//! `--demo` runs on an in-memory fake account (no network, no login), which is how the commands are tried out.
#![expect(clippy::print_stdout, reason = "a command line tool prints its result")]

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand};
use tgferry_core::backoff::{self, Sleeper};
use tgferry_core::chunk;
#[cfg(any(feature = "mtproto", test))]
use tgferry_core::config::{Credentials, load_credentials, save_credentials};
use tgferry_core::fake::{DemoLogin, FakeAccount};
use tgferry_core::login::{Login, LoginStep};
use tgferry_core::model::{
    ChatId, ChatInfo, ChatKind, ContentFilter, ContentKind, ContentStats, Message,
};
use tgferry_core::overview;
use tgferry_core::pace::{Intervals, Paced};
use tgferry_core::paths::AppPaths;
use tgferry_core::plan::{self, Method};
use tgferry_core::present;
use tgferry_core::report::{self, ReportFormat};
use tgferry_core::resume::{FileStore, ResumeStore};
use tgferry_core::traits::{Account, CallResult};
use tgferry_core::transfer::{self, Control, Job, Outcome};
use tgferry_core::waits::WaitLog;

/// Ctrl+C: the first press asks the run to stop (a file in flight is dropped, a send Telegram already does is
/// finished; the state is saved, a rerun goes on); the second ends the process at once.
static STOP: Control = Control::new();

#[path = "countdown.rs"]
mod countdown;
use countdown::{Countdown, continuing};
#[path = "progress.rs"]
mod progress;
use progress::Screen;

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
    #[arg(long, allow_negative_numbers = true)]
    from: ChatId,
    /// Destination chat id.
    #[arg(long, allow_negative_numbers = true)]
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
    /// Not combined with `--page-size` or `--search`.
    #[arg(long, requires = "dry_run", conflicts_with_all = ["page_size", "search"])]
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

/// Run `act` on the account, with Telegram's waits counted down on `screen`.
fn with_account(
    demo: bool,
    paths: &AppPaths,
    screen: &Screen<'_>,
    act: impl FnOnce(&mut dyn Account, &mut dyn Sleeper) -> Result<(), CliError>,
) -> Result<(), CliError> {
    let mut opened = open_account(demo, paths)?;
    // The fake account needs no spacing; the real one is paced so a long copy meets fewer flood waits.
    let mut paced;
    let account: &mut dyn Account = if demo {
        &mut *opened
    } else {
        paced = Paced::new(&mut *opened, Intervals::default());
        &mut paced
    };
    let mut pause = std::thread::sleep;
    let mut sleeper = Countdown::new(
        screen,
        WaitLog::load(WaitLog::file(paths, demo)),
        &mut pause,
    );
    act(account, &mut sleeper)
}

/// The whole history of one chat, oldest first, read page by page with a growing count.
fn read_history(
    account: &mut dyn Account,
    chat: ChatId,
    sleeper: &mut dyn Sleeper,
    screen: &Screen<'_>,
) -> Result<Vec<Message>, CliError> {
    let read = call(overview::read_all(
        account,
        chat,
        &continuing(),
        sleeper,
        &mut |read| {
            if read > 0 {
                screen.count(format_args!("  {read} messages read"));
            }
            true
        },
    ))?;
    read.ok_or_else(|| msg("the reading was stopped"))
}

/// The dialogs, with a line before and after.
fn list_chats(
    account: &mut dyn Account,
    sleeper: &mut dyn Sleeper,
    screen: &Screen<'_>,
) -> Result<Vec<ChatInfo>, CliError> {
    screen.line(format_args!("listing the chats..."));
    let chats = waited(sleeper, || {
        account.chats_watched(&mut |listed| {
            screen.count(format_args!("  {listed} chats so far"));
            STOP.flow()
        })
    })?;
    screen.line(format_args!("{} chats listed", chats.len()));
    Ok(chats)
}

/// `list`: the chats, with `--counts` their messages per type counted from the history.
fn list_on(
    account: &mut dyn Account,
    json: bool,
    counts: bool,
    out: &mut dyn Write,
    sleeper: &mut dyn Sleeper,
    screen: &Screen<'_>,
) -> Result<(), CliError> {
    let mut chats = list_chats(account, sleeper, screen)?;
    if counts {
        let total = chats.iter().filter(|c| c.kind != ChatKind::Secret).count();
        let readable = chats.iter_mut().filter(|c| c.kind != ChatKind::Secret);
        for (n, chat) in (1_usize..).zip(readable) {
            screen.line(format_args!("counting chat {n}/{total}: {}", chat.title));
            let mut content = ContentStats::default();
            for m in read_history(account, chat.id, sleeper, screen)? {
                content.add(m.kind, m.size);
            }
            chat.content = content;
        }
        screen.line(format_args!("{total} chats counted"));
    }
    if json {
        writeln!(out, "{}", serde_json::to_string_pretty(&chats)?)?;
    } else {
        print_chats(out, &chats)?;
    }
    Ok(())
}

/// `copy`: plan and move, or the paged copy of a big chat.
fn copy_on(
    account: &mut dyn Account,
    args: CopyArgs,
    paths: &AppPaths,
    out: &mut dyn Write,
    sleeper: &mut dyn Sleeper,
    screen: &Screen<'_>,
) -> Result<(), CliError> {
    let CopyArgs {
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
        demo: _,
    } = args;
    let report = report_target(report)?;
    let limits =
        plan::Limits::from_text(since.as_deref(), until.as_deref(), max_messages, max_bytes)
            .map_err(|e| CliError::Message(e.to_string()))?;
    let all = list_chats(account, sleeper, screen)?;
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
        let run = PagedRun {
            source,
            to,
            query: chunk::Query {
                filter,
                since: limits.since,
                until: limits.until,
                text: search,
            },
            page_size: page_size.unwrap_or(chunk::DEFAULT_PAGE),
            copy_without_label,
            restart,
            mode: PagedMode::of(dry_run, report.as_ref()),
        };
        return paged(out, &run, account, &mut store, sleeper, screen);
    }
    screen.line(format_args!("reading the source history..."));
    let mut messages = read_history(account, from, sleeper, screen)?;
    let read = messages.len();
    messages.retain(|m| filter.allows(m.kind));
    screen.line(format_args!(
        "source read: {read} messages, {} of the chosen types",
        messages.len()
    ));
    let known = store.load().map_err(transfer::RunError::from)?.copied;
    // The newest part of the destination: a file already there (an interrupted earlier run, or put by hand)
    // is not sent again.
    screen.line(format_args!("reading the destination's newest messages..."));
    let present = waited(sleeper, || {
        present::read_watched(account, to, &mut |read| {
            screen.count(format_args!("  {read} destination messages read"));
            STOP.flow()
        })
    })?;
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
        account,
        &mut store,
        sleeper,
        screen,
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
    screen: &Screen<'_>,
) -> Result<(), CliError> {
    let result = match cli.command {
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
            with_account(demo, paths, screen, |account, sleeper| {
                list_on(account, json, counts, out, sleeper, screen)
            })
        }
        Command::Copy(args) => with_account(args.demo, paths, screen, |account, sleeper| {
            copy_on(account, *args, paths, out, sleeper, screen)
        }),
    };
    // The error or the next prompt must not land on an open count line.
    screen.close();
    result
}

/// Whether a paged call only counts the matches or runs the copy (with an optional report file).
#[derive(Debug, Clone, Copy)]
enum PagedMode<'a> {
    DryRun,
    Run(Option<&'a (PathBuf, ReportFormat)>),
}

impl<'a> PagedMode<'a> {
    const fn of(dry_run: bool, report: Option<&'a (PathBuf, ReportFormat)>) -> Self {
        if dry_run {
            Self::DryRun
        } else {
            Self::Run(report)
        }
    }
}

/// Inputs for a paged copy (`--page-size` or `--search`).
#[derive(Debug)]
struct PagedRun<'a> {
    source: &'a ChatInfo,
    to: ChatId,
    query: chunk::Query,
    page_size: usize,
    copy_without_label: bool,
    restart: bool,
    mode: PagedMode<'a>,
}

/// The paged copy of a big chat (`--page-size`, `--search`): a count by pages with `--dry-run`, else the run.
fn paged(
    out: &mut dyn Write,
    run: &PagedRun<'_>,
    account: &mut dyn Account,
    store: &mut FileStore,
    sleeper: &mut dyn Sleeper,
    screen: &Screen<'_>,
) -> Result<(), CliError> {
    let job = chunk::ChunkJob {
        source: run.source,
        to: run.to,
        query: &run.query,
        page_size: run.page_size,
        copy_without_label: run.copy_without_label,
        policy: continuing(),
        restart: run.restart,
    };
    let chunk_error = |e: chunk::ChunkError| match e {
        chunk::ChunkError::Run(e) => CliError::Run(e),
        other => CliError::Message(other.to_string()),
    };
    let mut matched = 0_usize;
    let mut left_out = chunk::LeftOut::default();
    let mut watch = |event: chunk::Event<'_>| match event {
        chunk::Event::Destination => {
            screen.line(format_args!("reading the destination's newest messages..."));
        }
        chunk::Event::DestinationRead { messages } => {
            screen.count(format_args!("  {messages} destination messages read"));
        }
        chunk::Event::Reading { page } => screen.line(format_args!("reading page {page}...")),
        chunk::Event::Read { page, messages } => {
            matched += messages;
            screen.line(format_args!(
                "page {page}: {messages} messages match ({matched} so far)"
            ));
        }
        chunk::Event::LeftOut(skipped) => left_out = skipped,
        chunk::Event::Progress(p) => {
            screen.count(format_args!(
                "page {}: {}/{} units done so far, {} failed{}",
                p.chunk,
                p.done,
                p.total,
                p.failed,
                file_note(p)
            ));
        }
    };
    let PagedMode::Run(report) = run.mode else {
        let found = chunk::survey_watched(&job, account, store, sleeper, &STOP, &mut watch)
            .map_err(chunk_error)?;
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
    };
    let started = unix_now();
    let (outcome, progress, stats) =
        chunk::run_watched(&job, account, store, sleeper, &STOP, &mut watch)
            .map_err(chunk_error)?;
    screen.close();
    let label = match outcome {
        Outcome::Finished => "finished".to_owned(),
        Outcome::Interrupted => "stopped".to_owned(),
        Outcome::FloodWait { seconds } => {
            format!("paused by Telegram for {seconds} s, run again later")
        }
    };
    if let Some(target) = report {
        let pair = (run.source.id, job.to);
        write_paged_report(out, store, pair, &label, started, left_out, target)?;
    }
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

/// Write the report of a paged run from its saved state and skipped totals. The default state file is shared by all
/// source chats and report rows carry no chat id, so only this source's entries go in.
fn write_paged_report(
    out: &mut dyn Write,
    store: &FileStore,
    (from, to): (ChatId, ChatId),
    label: &str,
    started: i64,
    left_out: chunk::LeftOut,
    target: &(PathBuf, ReportFormat),
) -> Result<(), CliError> {
    let (path, format) = target;
    let mut state = store.load().map_err(transfer::RunError::from)?;
    state.done.retain(|&(chat, _)| chat == from);
    state.failed.retain(|f| f.chat == from);
    let short = label.split(' ').next().unwrap_or_default();
    report::Report::from_state(
        &state,
        to,
        short,
        started,
        unix_now(),
        report::Skipped {
            duplicates: left_out.duplicates,
            expired: left_out.expired,
            by_limit: 0,
            at_destination: left_out.present,
        },
    )
    .write(path, *format)
    .map_err(|e| CliError::Message(e.to_string()))?;
    writeln!(out, "report written: {}", path.display())?;
    Ok(())
}

/// The file in flight, for the end of a count line; empty between files.
fn file_note(p: &transfer::Progress) -> String {
    p.file.map_or_else(String::new, |f| {
        let verb = if f.upload { "sending" } else { "fetching" };
        let percent = f.done.saturating_mul(100).checked_div(f.total);
        percent.map_or_else(
            || format!(", {verb} a file: {} bytes", f.done),
            |percent| format!(", {verb} a file: {percent} % of {} bytes", f.total),
        )
    })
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
#[expect(
    clippy::too_many_arguments,
    reason = "the two outputs, the run and its two stores; a struct would only rename them"
)]
fn execute(
    out: &mut dyn Write,
    plan: &plan::CopyPlan,
    to: ChatId,
    account: &mut dyn Account,
    store: &mut FileStore,
    sleeper: &mut dyn Sleeper,
    screen: &Screen<'_>,
    report: Option<&(PathBuf, ReportFormat)>,
) -> Result<(), CliError> {
    let started = unix_now();
    let job = Job {
        plan,
        to,
        policy: continuing(),
        save_every: 25,
    };
    screen.line(format_args!("moving {} units...", plan.entries.len()));
    let count = |p: &transfer::Progress| {
        format!(
            "  {}/{} units done, {} failed{}",
            p.done,
            p.total,
            p.failed,
            file_note(p)
        )
    };
    let mut current = false;
    let (outcome, progress) = transfer::run(&job, account, store, sleeper, &STOP, &mut |p| {
        current = screen.count(format_args!("{}", count(p)));
    })?;
    // The last count was held back: say where the run ended.
    if !current {
        screen.line(format_args!("{}", count(&progress)));
    }
    screen.close();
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
    if let Err(e) = ctrlc::set_handler(|| {
        if STOP.stop_requested() {
            std::process::exit(130);
        }
        STOP.request_stop();
        if let Err(e) = std::io::stderr().write_all(
            b"\nstopping; a file in flight is dropped and sent on the next run (Ctrl+C again quits at once)...\n",
        ) {
            tracing::debug!("could not say that the run is stopping: {e}");
        }
    }) {
        tracing::warn!("Ctrl+C is not handled gracefully: {e}");
    }
    let mut errors = std::io::stderr();
    let live = errors.is_terminal();
    let screen = Screen::new(&mut errors, live, &Instant::now);
    match run(cli, &paths, &mut Terminal, &mut std::io::stdout(), &screen) {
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
