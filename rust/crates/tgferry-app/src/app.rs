//! The app state and the functions behind every command. Plain Rust, no UI, no Tauri.
//!
//! One [`Session`] (login plus account calls) serves the whole app: the fake demo account (`TGFERRY_DEMO=1` or
//! `--demo` of the shell) or, in a build with the cargo feature `mtproto`, the real Telegram client. The session is
//! created on first use. A running transfer takes it for its whole run and puts it back when it ends; any other call
//! meanwhile answers `busy`, and the login state comes from a cached value.
//!
//! The app has one logged-in account. A transfer moves messages from one of its chats to another of its chats.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tgferry_core::backoff;
use tgferry_core::chunk;
use tgferry_core::config::{self, Credentials};
use tgferry_core::dedupe::Dedupe;
use tgferry_core::login::LoginStep;
use tgferry_core::model::{
    ChatId, ChatInfo, ChatKind, ContentFilter, ContentKind, ContentStats, Message, MessageId, Role,
};
use tgferry_core::overview::{self, History};
use tgferry_core::pace::{Intervals, Paced};
use tgferry_core::paths::AppPaths;
use tgferry_core::plan::{self, CopyPlan, Method, PlanError};
use tgferry_core::present::{self, Present};
use tgferry_core::report::{self, Report, ReportFormat};
use tgferry_core::resume::{self, FileStore, ResumeStore};
use tgferry_core::search::{self, ChatSearch};
use tgferry_core::traits::{Account, TransferError};
use tgferry_core::transfer::{self, Control, Job, Outcome, Progress};
use tgferry_core::version;
use tgferry_core::waits::WaitLog;

use crate::activity::{self, ActivityLog, Note};
use crate::dto::{
    AboutInfo, AccountStatus, ActivityKind, ActivityPage, ActivityPhase, ActivitySince, ApiError,
    ChatOverview, ChatOverviewRequest, ChatQuery, ChatRow, ChatSearchResult, ConnectionState,
    ContentType, CountRequest, CountState, CountStatus, CredentialsInfo, CredentialsSave,
    DeleteStatus, ErrorCode, FileProgress, FoundBy, KindCount, KindProgress, KindRow, Lang,
    LoginPhone, LoginSecret, LoginState, PlanList, PreviewInfo, PreviewRequest, RangeRequest,
    RecentMessage, ReportSaveRequest, ReportSaved, SettingsInfo, TransferMode, TransferRequest,
    TransferState, TransferStatus,
};
use crate::histories::Histories;
use crate::rate::Meter;
use crate::session::{self, Factory, REAL_CLIENT_BUILT, Session};
use crate::texts;

/// Shows a system notification: title, text.
type Notifier = Box<dyn Fn(&str, &str) + Send + Sync>;

#[path = "deleting.rs"]
mod deleting;
#[path = "position.rs"]
mod position;
#[path = "queued.rs"]
mod queued;
#[path = "reading.rs"]
mod reading;
#[path = "waiting.rs"]
mod waiting;
use reading::{Counted, Latest, PreviewWaits, ReadSleeper, read_policy};
use waiting::{ActivitySleeper, flood_end, policy_of};

fn internal<T>(_: &std::sync::PoisonError<T>) -> ApiError {
    ApiError::new(
        ErrorCode::Internal,
        "a lock was poisoned by a panic; restart the app",
    )
}

fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, ApiError> {
    m.lock().map_err(|e| internal(&e))
}

fn files(e: &impl std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::Files, e.to_string())
}

fn telegram(e: &TransferError) -> ApiError {
    let (code, wait_seconds) = match *e {
        TransferError::FloodWait { seconds } => (ErrorCode::FloodWait, Some(seconds)),
        _ => (ErrorCode::Telegram, None),
    };
    ApiError {
        wait_seconds,
        ..ApiError::new(code, e.to_string())
    }
}

fn plan_error(e: PlanError) -> ApiError {
    match e {
        PlanError::SecretChat => ApiError::new(ErrorCode::SecretChat, e.to_string()),
        PlanError::NoKinds => ApiError::new(ErrorCode::NoKinds, e.to_string()),
    }
}

#[derive(Debug)]
struct Slot {
    status: TransferStatus,
    request: Option<TransferRequest>,
    handle: Option<JoinHandle<()>>,
    /// A transfer thread holds the session (running, or sitting out a wait).
    busy: bool,
    /// Cancel was asked of the running transfer.
    cancel: bool,
    /// Bumped by every start, pause and cancel: a timer of an earlier round does nothing.
    round: u64,
    /// The report of the last run that ended (finished, paused or waiting); cleared by a start or a reset.
    report: Option<Report>,
}

/// The background count of one chat's whole history ("Count all"). One at a time; a new one stops the old one.
#[derive(Debug)]
struct CountSlot {
    status: CountStatus,
    /// Which count `status` belongs to: an older thread that still runs writes nothing.
    job: u64,
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

/// Where a count starts: what an earlier read of the chat already has, newest first, and the page after it.
struct Seed {
    newest_first: Vec<Message>,
    before: Option<MessageId>,
}

struct Inner {
    paths: AppPaths,
    demo: bool,
    item_delay: Duration,
    /// Spacing of the real client's calls; none for the fakes.
    pace: Option<Intervals>,
    /// Shows a system notification (the desktop shell sets it).
    notifier: OnceLock<Notifier>,
    factory: Factory,
    /// `None` until first used, and while a transfer holds it.
    session: Mutex<Option<Box<dyn Session>>>,
    /// The last login state seen, answered while a transfer holds the session.
    login_state: Mutex<LoginState>,
    /// The pickers' caches and every chat they showed (the preview and the transfer look the picked ids up here).
    /// Lock order: the session first, then this.
    search: Mutex<ChatSearch>,
    transfer: Mutex<Slot>,
    /// The source histories read so far (see [`Histories`]). Lock order: the session first, then this.
    histories: Mutex<Histories>,
    /// The background count. Taken alone (never while holding the session).
    count: Mutex<CountSlot>,
    preview_waits: Mutex<PreviewWaits>,
    /// Chat searches and overview cards: of each, only the newest one waits.
    searches: Latest,
    overviews: Latest,
    control: Control,
    /// The waits Telegram asked for lately. Taken alone.
    waits: Mutex<WaitLog>,
    /// How far the delete check or run is, and the user's "stop" for it. Taken alone.
    deletion: Mutex<DeleteStatus>,
    delete_stop: AtomicBool,
    /// What the app did, for the status bar. Taken last and alone (never held while taking another lock).
    activity: Mutex<ActivityLog>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("demo", &self.demo)
            .finish_non_exhaustive()
    }
}

/// The app. Cheap to clone; every clone shares the state.
#[derive(Debug, Clone)]
pub struct App {
    inner: Arc<Inner>,
}

fn idle() -> TransferStatus {
    TransferStatus {
        state: TransferState::Idle,
        total: 0,
        done: 0,
        forwarded: 0,
        reuploaded: 0,
        failed: 0,
        skipped_repeated: 0,
        skipped_expired: 0,
        skipped_present: 0,
        already_done: 0,
        bytes_done: 0,
        file: None,
        bytes_total: 0,
        elapsed_seconds: 0,
        speed_bps: 0,
        eta_seconds: None,
        wait_seconds: None,
        resume_at_ms: None,
        reading: None,
        reading_page: None,
        reading_destination: None,
        message: None,
        kinds: Vec::new(),
        chunk: None,
        chunks: None,
        waits_last_hour: 0,
        at_risk: false,
    }
}

/// A run paused before it had read the source: nothing was sent.
fn stopped_reading() -> TransferStatus {
    TransferStatus {
        state: TransferState::Paused,
        ..idle()
    }
}

const fn no_count() -> CountStatus {
    CountStatus {
        chat: None,
        state: CountState::Idle,
        read: 0,
        expected: None,
        message: None,
        resume_at_ms: None,
    }
}

fn u32_of<T: TryInto<u32>>(n: T) -> u32 {
    n.try_into().unwrap_or(u32::MAX)
}

/// The most unit lines `plan_list` sends to the window.
const LIST_LINES_MAX: usize = 1000;

/// Now as Unix seconds (0 when the clock is before 1970).
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// What the plan left out, by reason.
#[derive(Debug, Clone, Copy, Default)]
struct Skipped {
    repeated: u32,
    expired: u32,
    present: u32,
}

impl Skipped {
    const fn total(self) -> u32 {
        self.repeated
            .saturating_add(self.expired)
            .saturating_add(self.present)
    }
}

/// What a run knows besides the counters, for the speed and the left-out count.
#[derive(Debug, Clone, Copy)]
struct RunContext {
    skipped: Skipped,
    bytes_total: u64,
    started: Instant,
    /// A page-by-page run: the total grows as it goes.
    open_ended: bool,
    /// About how many pages the run has, from the chat's counters; `None` when they cannot tell.
    chunks: Option<u32>,
}

/// What a report is built from, besides the saved state and the outcome.
struct Moved<'a> {
    plan: &'a CopyPlan,
    to: ChatId,
    started_at: i64,
}

/// The status a finished engine run leaves.
fn end_status(
    outcome: Outcome,
    progress: &Progress,
    ctx: &RunContext,
    meter: &mut Meter,
) -> TransferStatus {
    let (state, wait_seconds) = match outcome {
        Outcome::Finished => (TransferState::Finished, None),
        Outcome::Interrupted => (TransferState::Paused, None),
        Outcome::FloodWait { seconds } => (TransferState::FloodWait, Some(seconds)),
    };
    TransferStatus {
        wait_seconds,
        ..from_progress(state, progress, ctx, meter)
    }
}

fn from_progress(
    state: TransferState,
    p: &Progress,
    ctx: &RunContext,
    meter: &mut Meter,
) -> TransferStatus {
    let elapsed = ctx.started.elapsed();
    let (speed_bps, eta) = meter.estimate(elapsed, p, ctx.bytes_total, ctx.open_ended);
    TransferStatus {
        state,
        total: u32_of(p.total),
        done: u32_of(p.done),
        forwarded: u32_of(p.forwarded),
        reuploaded: u32_of(p.reuploaded),
        failed: u32_of(p.failed),
        skipped_repeated: ctx.skipped.repeated,
        skipped_expired: ctx.skipped.expired,
        skipped_present: ctx.skipped.present,
        already_done: u32_of(p.already),
        bytes_done: p.bytes_done,
        file: None,
        bytes_total: ctx.bytes_total,
        elapsed_seconds: u32_of(elapsed.as_secs()),
        speed_bps,
        eta_seconds: if state == TransferState::Running {
            eta
        } else {
            None
        },
        wait_seconds: None,
        resume_at_ms: None,
        reading: None,
        reading_page: None,
        reading_destination: None,
        message: None,
        kinds: kind_progress(p),
        chunk: (p.chunk > 0).then(|| u32_of(p.chunk)),
        chunks: ctx.chunks.map(|n| n.max(u32_of(p.chunk))),
        waits_last_hour: 0,
        at_risk: false,
    }
}

/// About how many pages a page-by-page run of `query` takes. The counters know kinds only, so a date range or a search
/// text gives no estimate, and neither does a failed count.
fn about_pages(
    account: &mut dyn Account,
    chat: ChatId,
    query: &chunk::Query,
    page_size: usize,
) -> Option<u32> {
    if query.since.is_some() || query.until.is_some() || query.text.is_some() {
        return None;
    }
    let counts = account.chat_counts(chat).ok()?;
    let picked: u64 = ContentKind::ALL
        .into_iter()
        .filter(|k| query.filter.allows(*k))
        .map(|k| counts.get(k))
        .sum();
    let page = u64::try_from(page_size.max(chunk::MIN_PAGE)).unwrap_or(u64::MAX);
    u32::try_from(picked.div_ceil(page).max(1)).ok()
}

/// Messages done and planned per content type, for the types this run holds.
fn kind_progress(p: &Progress) -> Vec<KindProgress> {
    ContentKind::ALL
        .into_iter()
        .zip(p.kinds)
        .filter(|(_, tally)| tally.total > 0)
        .map(|(kind, tally)| KindProgress {
            kind: ContentType::from(kind),
            done: u32_of(tally.done),
            total: u32_of(tally.total),
        })
        .collect()
}

fn state_of(step: LoginStep) -> LoginState {
    match step {
        LoginStep::NeedPhone => LoginState::LoggedOut,
        LoginStep::NeedCode => LoginState::CodeSent,
        LoginStep::NeedPassword => LoginState::PasswordNeeded,
        LoginStep::Done => LoginState::LoggedIn,
    }
}

/// Every content type with its count and size, zero rows included, in the fixed order of the UI.
fn kind_rows(stats: &ContentStats) -> Vec<KindRow> {
    ContentKind::ALL
        .into_iter()
        .map(|k| {
            let s = stats.get(k);
            KindRow {
                kind: k.into(),
                count: u32_of(s.count),
                bytes: s.bytes,
            }
        })
        .collect()
}

fn row(c: &ChatInfo, demo: bool) -> ChatRow {
    let total = c.content.total();
    ChatRow {
        id: c.id,
        title: c.title.clone(),
        kind: match c.kind {
            ChatKind::Private => "private",
            ChatKind::Group => "group",
            ChatKind::Channel => "channel",
            ChatKind::Secret => "secret",
        }
        .to_owned(),
        protected: c.protected,
        kinds: kind_rows(&c.content),
        total: u32_of(total),
        username: c.username.clone(),
        // The real client lists dialogs without reading their history: an all-zero row is "not counted yet".
        counted: demo || total > 0,
        member: c.member,
        deleted: c.deleted,
        pinned: c.pinned,
    }
}

fn mode_of(m: Method) -> TransferMode {
    match m {
        Method::Forward => TransferMode::Forward,
        Method::Reupload => TransferMode::Copy,
    }
}

/// The limits of a request; a bad date or a backwards range is a `BadDateRange` error.
fn limits_of(range: &RangeRequest) -> Result<plan::Limits, ApiError> {
    plan::Limits::from_text(
        range.since.as_deref(),
        range.until.as_deref(),
        range.max_messages.map(u64::from),
        range.max_bytes,
    )
    .map_err(|e| ApiError::new(ErrorCode::BadDateRange, e.to_string()))
}

fn filter_of(kinds: &[ContentType]) -> ContentFilter {
    ContentFilter::only(kinds.iter().map(|k| ContentKind::from(*k)))
}

/// The two chats of a request, checked against the account.
struct Pair {
    from: ChatInfo,
    to: ChatInfo,
}

/// One chat by id: one the pickers showed, else asked from the account (never the whole dialog list for a picked
/// chat).
fn find(
    account: &mut dyn Account,
    search: &Mutex<ChatSearch>,
    id: ChatId,
    role: Role,
) -> Result<ChatInfo, ApiError> {
    let chat = lock(search)?
        .chat(account, id)
        .map_err(|e| chat_error(id, e))?;
    usable(chat, role)
}

fn chat_error(id: ChatId, e: TransferError) -> ApiError {
    match e {
        TransferError::Unsupported(_) => {
            ApiError::new(ErrorCode::UnknownChat, format!("chat {id}"))
        }
        other => telegram(&other),
    }
}

/// The chat, if the account may use it as `role` ([`ChatInfo::usable_as`]): a global search result (a stranger, a
/// public channel never joined) is neither read from nor sent to; a deleted account is read from, never sent to.
fn usable(chat: ChatInfo, role: Role) -> Result<ChatInfo, ApiError> {
    if chat.usable_as(role) {
        Ok(chat)
    } else if chat.member {
        Err(ApiError::new(
            ErrorCode::NotMember,
            format!(
                "chat {} is a deleted account: nothing can be sent to it",
                chat.id
            ),
        ))
    } else {
        Err(ApiError::new(
            ErrorCode::NotMember,
            format!("chat {} is not one of the account's chats", chat.id),
        ))
    }
}

/// When [`pair`] looks the chats up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lookup {
    /// Ask the account again (a start: the kind, protection or membership may have changed since the picker).
    Fresh,
    /// The chats as last seen (the run right after a start that asked).
    Seen,
}

/// The two chats of a request, checked: they exist, differ, the account is in both, and neither is a secret chat.
fn pair(
    account: &mut dyn Account,
    search: &Mutex<ChatSearch>,
    from: ChatId,
    to: ChatId,
    lookup: Lookup,
) -> Result<Pair, ApiError> {
    if from == to {
        return Err(ApiError::new(
            ErrorCode::SameChat,
            "source and destination are the same chat",
        ));
    }
    let pair = match lookup {
        Lookup::Fresh => {
            let mut search = lock(search)?;
            Pair {
                from: usable(
                    search
                        .fresh_chat(account, from)
                        .map_err(|e| chat_error(from, e))?,
                    Role::Source,
                )?,
                to: usable(
                    search
                        .fresh_chat(account, to)
                        .map_err(|e| chat_error(to, e))?,
                    Role::Destination,
                )?,
            }
        }
        Lookup::Seen => Pair {
            from: find(account, search, from, Role::Source)?,
            to: find(account, search, to, Role::Destination)?,
        },
    };
    if pair.from.kind == ChatKind::Secret || pair.to.kind == ChatKind::Secret {
        return Err(ApiError::new(
            ErrorCode::SecretChat,
            "secret chats cannot be moved",
        ));
    }
    Ok(pair)
}

impl App {
    /// An app over `paths`. `demo` swaps Telegram for the in-memory fake account.
    #[must_use]
    pub fn new(paths: AppPaths, demo: bool) -> Self {
        Self::with_delay(paths, demo, Duration::from_millis(150))
    }

    /// Like [`App::new`] with a pause per moved item in demo mode (so the progress bar can be watched).
    #[must_use]
    pub fn with_delay(paths: AppPaths, demo: bool, item_delay: Duration) -> Self {
        let factory = if demo {
            session::demo_factory()
        } else {
            session::real_factory()
        };
        // Set before the app starts: a restored wait takes a clone of it.
        let pace = (!demo).then(Intervals::default);
        Self::build(paths, factory, demo, item_delay, pace)
    }

    /// Where system notifications go (title, text): a resume and a finished transfer. Set once, by the shell.
    pub fn set_notifier(&self, notifier: impl Fn(&str, &str) + Send + Sync + 'static) {
        // A second set is ignored: the first shell wins.
        self.inner.notifier.get_or_init(|| Box::new(notifier));
    }

    /// Show the text of `key` as a system notification.
    fn notify(&self, key: &str) {
        if let Some(show) = self.inner.notifier.get() {
            let english = config::load_config(&self.inner.paths.config_file())
                .is_ok_and(|c| c.language == "en");
            let table = texts::table(if english { Lang::En } else { Lang::Ua });
            if let Some(text) = table.get(key) {
                show("tgferry", text);
            }
        }
    }

    /// An app over a session factory of the caller (tests give it scripted fakes).
    #[must_use]
    pub fn with_factory(
        paths: AppPaths,
        factory: Factory,
        demo: bool,
        item_delay: Duration,
    ) -> Self {
        Self::build(paths, factory, demo, item_delay, None)
    }

    /// The one constructor: it ends by restoring a waiting transfer, so everything is set before that.
    fn build(
        paths: AppPaths,
        factory: Factory,
        demo: bool,
        item_delay: Duration,
        pace: Option<Intervals>,
    ) -> Self {
        let waits = WaitLog::load(WaitLog::file(&paths, demo));
        let app = Self {
            inner: Arc::new(Inner {
                paths,
                demo,
                item_delay,
                pace,
                notifier: OnceLock::new(),
                factory,
                session: Mutex::new(None),
                login_state: Mutex::new(LoginState::LoggedOut),
                search: Mutex::new(ChatSearch::new()),
                transfer: Mutex::new(Slot {
                    status: idle(),
                    request: None,
                    handle: None,
                    busy: false,
                    cancel: false,
                    round: 0,
                    report: None,
                }),
                histories: Mutex::new(Histories::default()),
                count: Mutex::new(CountSlot {
                    status: no_count(),
                    job: 0,
                    cancel: Arc::new(AtomicBool::new(false)),
                    handle: None,
                }),
                preview_waits: Mutex::new(PreviewWaits::default()),
                searches: Latest::default(),
                overviews: Latest::default(),
                control: Control::new(),
                waits: Mutex::new(waits),
                deletion: Mutex::new(deleting::none()),
                delete_stop: AtomicBool::new(false),
                activity: Mutex::new(ActivityLog::new()),
            }),
        };
        if !demo {
            app.forget_session_unless_kept();
        }
        app.restore_waiting();
        app
    }

    /// "Stay logged in" off: the session of the last run is deleted at this start.
    fn forget_session_unless_kept(&self) {
        let paths = &self.inner.paths;
        // A config that cannot be read keeps the default (stay logged in) and keeps the session.
        let Ok(c) = config::load_config(&paths.config_file()) else {
            return;
        };
        if c.stay_logged_in {
            return;
        }
        match tgferry_core::session_store::forget(&paths.session_file()) {
            Ok(true) => {
                tracing::info!("stay logged in is off: the saved session was removed");
                self.single(Note::new(
                    ActivityKind::Login,
                    ActivityPhase::Ok,
                    "activity.session.forgotten",
                ));
            }
            Ok(false) => {}
            Err(e) => tracing::warn!(error = %e, "the saved session could not be removed"),
        }
    }

    /// Version and folders.
    #[must_use]
    pub fn about(&self) -> AboutInfo {
        let p = &self.inner.paths;
        AboutInfo {
            version: version::VERSION.to_owned(),
            commit: version::COMMIT.to_owned(),
            build_date: version::BUILD_DATE.to_owned(),
            version_line: version::line().to_owned(),
            config: p.config.display().to_string(),
            data: p.data.display().to_string(),
            logs: p.logs.display().to_string(),
            cache: p.cache.display().to_string(),
            demo: self.inner.demo,
            real_client: REAL_CLIENT_BUILT,
        }
    }

    /// Whether the api keys are saved.
    pub fn credentials(&self) -> Result<CredentialsInfo, ApiError> {
        let saved = config::load_credentials(&self.inner.paths.credentials_file())
            .map_err(|e| files(&e))?;
        Ok(CredentialsInfo {
            configured: saved.is_some(),
            api_id: saved.map(|c| c.api_id),
        })
    }

    /// Save the api keys (private file in the config folder).
    pub fn credentials_save(&self, input: &CredentialsSave) -> Result<CredentialsInfo, ApiError> {
        if input.api_id <= 0 || input.api_hash.trim().len() < 8 {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                "api_id must be positive and api_hash is too short",
            ));
        }
        self.inner.paths.ensure().map_err(|e| files(&e))?;
        let creds = Credentials {
            api_id: input.api_id,
            api_hash: input.api_hash.trim().to_owned(),
        };
        config::save_credentials(&self.inner.paths.credentials_file(), &creds)
            .map_err(|e| files(&e))?;
        tracing::info!(api_id = creds.api_id, "credentials saved");
        self.credentials()
    }

    /// The settings the window edits.
    pub fn settings(&self) -> Result<SettingsInfo, ApiError> {
        let c = config::load_config(&self.inner.paths.config_file()).map_err(|e| files(&e))?;
        Ok(SettingsInfo {
            stay_logged_in: c.stay_logged_in,
        })
    }

    /// Save the settings (the rest of `config.yaml` stays as it was).
    pub fn settings_save(&self, input: &SettingsInfo) -> Result<SettingsInfo, ApiError> {
        let path = self.inner.paths.config_file();
        let mut c = config::load_config(&path).map_err(|e| files(&e))?;
        c.stay_logged_in = input.stay_logged_in;
        self.inner.paths.ensure().map_err(|e| files(&e))?;
        config::save_config(&path, &c).map_err(|e| files(&e))?;
        tracing::info!(stay_logged_in = c.stay_logged_in, "settings saved");
        self.settings()
    }

    fn running(&self) -> Result<bool, ApiError> {
        Ok(lock(&self.inner.transfer)?.busy)
    }

    fn remember_login(&self, state: LoginState) {
        if let Ok(mut cached) = self.inner.login_state.lock() {
            *cached = state;
        }
    }

    /// Record `note` as part of operation `op`. A poisoned log loses the event, never the call.
    pub(crate) fn note(&self, op: u64, note: Note) {
        if let Ok(mut log) = self.inner.activity.lock() {
            log.record(op, note, activity::now_ms());
        }
    }

    /// Record `note` as an operation of its own.
    fn single(&self, note: Note) {
        if let Ok(mut log) = self.inner.activity.lock() {
            log.single(note, activity::now_ms());
        }
    }

    /// Show a panic of any thread in the activity as an internal error (the log file keeps the details). Chains to
    /// the hook set before (the log file's), so call it after `init_logging`. The hook holds the app weakly and never
    /// waits for the activity lock: a panic while it is held loses the line, never hangs.
    pub fn install_panic_note(&self) {
        let inner = Arc::downgrade(&self.inner);
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            let Some(inner) = inner.upgrade() else {
                return;
            };
            if let Ok(mut log) = inner.activity.try_lock() {
                let location = info
                    .location()
                    .map(|l| format!("{}:{}", l.file(), l.line()));
                log.single(activity::panic_note(location), activity::now_ms());
            }
        }));
    }

    /// Start a new operation with `note`; its id.
    pub(crate) fn begin(&self, note: Note) -> u64 {
        self.inner.activity.lock().map_or(0, |mut log| {
            let op = log.new_op();
            log.record(op, note, activity::now_ms());
            op
        })
    }

    /// An activity operation whose first line comes later.
    fn new_op(&self) -> u64 {
        self.inner.activity.lock().map_or(0, |mut log| log.new_op())
    }

    fn set_connection(&self, state: ConnectionState, wait_until_ms: Option<i64>) {
        if let Ok(mut log) = self.inner.activity.lock() {
            log.set_connection(state, wait_until_ms);
        }
    }

    /// Open a session through the factory, telling the activity (connecting, connected or why not).
    fn connect(&self) -> Result<Box<dyn Session>, ApiError> {
        use ActivityKind::Connect;
        let op = self.begin(Note::new(Connect, ActivityPhase::Start, "activity.connect"));
        self.set_connection(ConnectionState::Connecting, None);
        match (self.inner.factory)(&self.inner.paths) {
            Ok(session) => {
                self.set_connection(ConnectionState::Connected, None);
                let text = if self.inner.demo {
                    "activity.connect.demo"
                } else {
                    "activity.connect.ok"
                };
                self.note(op, Note::new(Connect, ActivityPhase::Ok, text));
                Ok(session)
            }
            Err(e) => {
                self.set_connection(ConnectionState::Failed, None);
                self.note(op, Note::failed(Connect, &e));
                Err(e)
            }
        }
    }

    /// New activity events and the state of the link (polled by the status bar). A running transfer is the current
    /// action with its counts, unless a retry wait is newer.
    pub fn activity(&self, input: ActivitySince) -> Result<ActivityPage, ApiError> {
        let login = *lock(&self.inner.login_state)?;
        let status = self.transfer_status()?;
        let mut page = lock(&self.inner.activity)?.page(input.since, login, activity::now_ms());
        if status.state == TransferState::Running
            && page
                .current
                .as_ref()
                .is_none_or(|c| c.phase != ActivityPhase::Retry)
        {
            let op = page
                .current
                .as_ref()
                .filter(|c| c.kind == ActivityKind::Transfer)
                .map_or(0, |c| c.op);
            page.current = Some(crate::dto::ActivityEvent {
                seq: page.next,
                op,
                time_ms: activity::now_ms(),
                kind: ActivityKind::Transfer,
                phase: ActivityPhase::Progress,
                text: "activity.transfer.progress".to_owned(),
                args: vec![status.done.to_string(), status.total.to_string()],
                detail: None,
                code: None,
            });
        }
        Ok(page)
    }

    /// Open the session when there is none (not while a transfer holds it).
    fn ensure(&self, slot: &mut Option<Box<dyn Session>>) -> Result<(), ApiError> {
        if slot.is_none() {
            if self.running()? {
                return Err(ApiError::new(
                    ErrorCode::Busy,
                    "a transfer is running; try again when it ends",
                ));
            }
            *slot = Some(self.connect()?);
        }
        Ok(())
    }

    /// Run `f` on the session (opened first when needed); the login state is remembered afterwards.
    fn with_session<R>(
        &self,
        f: impl FnOnce(&mut dyn Session) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        let mut guard = self.lock_session()?;
        self.ensure(&mut guard)?;
        let session = guard
            .as_mut()
            .ok_or_else(|| ApiError::new(ErrorCode::Internal, "no session"))?;
        let result = f(session.as_mut());
        self.remember_login(state_of(session.login().step()));
        result
    }

    /// Like [`App::with_session`] for calls that need the account logged in.
    fn with_account<R>(
        &self,
        f: impl FnOnce(&mut dyn Account) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        self.with_session(|s| {
            if s.login().step() != LoginStep::Done {
                return Err(ApiError::new(ErrorCode::NotLoggedIn, "log in first"));
            }
            f(s.account())
        })
    }

    /// Login state of the account. A saved real session is opened on the first ask, so "stay logged in" shows the
    /// chats right away; when that fails (offline) the login screen shows and the error is in the log.
    pub fn account(&self) -> Result<AccountStatus, ApiError> {
        let mut guard = self.lock_session()?;
        if guard.is_none() {
            if self.running()? {
                return Ok(AccountStatus {
                    state: *lock(&self.inner.login_state)?,
                });
            }
            if self.inner.demo || !self.inner.paths.session_file().exists() {
                return Ok(AccountStatus {
                    state: LoginState::LoggedOut,
                });
            }
            match self.connect() {
                Ok(s) => *guard = Some(s),
                Err(e) => {
                    tracing::warn!(code = ?e.code, "the saved session could not be opened");
                    return Ok(AccountStatus {
                        state: LoginState::LoggedOut,
                    });
                }
            }
        }
        let state = guard
            .as_mut()
            .map_or(LoginState::LoggedOut, |s| state_of(s.login().step()));
        self.remember_login(state);
        Ok(AccountStatus { state })
    }

    /// Ask Telegram to send the login code.
    pub fn login_phone(&self, input: &LoginPhone) -> Result<AccountStatus, ApiError> {
        // A new login may be another account: nothing read before is its.
        lock(&self.inner.histories)?.clear();
        self.stop_reads();
        let asked = self.with_session(|s| {
            s.login()
                .request_code(&input.phone)
                .map(drop)
                .map_err(|e| telegram(&e))
        });
        self.counted_flood(None, ActivityKind::Login, asked)?;
        tracing::info!("login code requested");
        self.account()
    }

    /// The login state after a code or password; once logged in (not in demo mode), the activity says whether the
    /// session stays saved on this computer.
    fn after_login_step(&self) -> Result<AccountStatus, ApiError> {
        let status = self.account()?;
        if status.state == LoginState::LoggedIn && !self.inner.demo {
            // A config that cannot be read keeps the default, as at the start.
            let kept = config::load_config(&self.inner.paths.config_file())
                .map_or(true, |c| c.stay_logged_in);
            self.single(activity::session_after_login(kept));
        }
        Ok(status)
    }

    /// Send the login code.
    pub fn login_code(&self, input: &LoginSecret) -> Result<AccountStatus, ApiError> {
        let sent = self.with_session(|s| {
            s.login()
                .submit_code(&input.secret)
                .map(drop)
                .map_err(|e| telegram(&e))
        });
        self.counted_flood(None, ActivityKind::Login, sent)?;
        self.after_login_step()
    }

    /// Send the 2FA password.
    pub fn login_password(&self, input: &LoginSecret) -> Result<AccountStatus, ApiError> {
        let sent = self.with_session(|s| {
            s.login()
                .submit_password(&input.secret)
                .map(drop)
                .map_err(|e| telegram(&e))
        });
        self.counted_flood(None, ActivityKind::Login, sent)?;
        self.after_login_step()
    }

    /// End the session: Telegram is told, the session file is gone, the next start asks for the code again. When
    /// Telegram cannot be reached or refuses, the local state and session file are still cleared and the error is
    /// returned so the user can end the session from another device.
    pub fn logout(&self) -> Result<AccountStatus, ApiError> {
        let mut guard = self.lock_session()?;
        if self.running()? {
            return Err(ApiError::new(
                ErrorCode::Busy,
                "a transfer is running; stop it first",
            ));
        }
        let server = guard.as_mut().and_then(|s| {
            let ended = s.login().sign_out().map_err(|e| telegram(&e));
            self.counted_flood(None, ActivityKind::Login, ended).err()
        });
        *guard = None;
        lock(&self.inner.search)?.clear();
        lock(&self.inner.histories)?.clear();
        self.stop_reads();
        self.remember_login(LoginState::LoggedOut);
        self.set_connection(ConnectionState::NotConnected, None);
        if !self.inner.demo {
            match tgferry_core::session_store::forget(&self.inner.paths.session_file()) {
                Ok(true) => self.single(Note::new(
                    ActivityKind::Login,
                    ActivityPhase::Ok,
                    "activity.session.removed",
                )),
                Ok(false) => {}
                Err(e) => return Err(files(&e)),
            }
        }
        if let Some(mut e) = server {
            tracing::warn!(code = ?e.code, "logged out locally; Telegram was not told");
            if !e.message.contains("Settings, Devices") {
                let reason = e.message;
                e.message = format!(
                    "logged out on this computer, but Telegram was not told ({reason}); \
                     end this device in Telegram, Settings, Devices"
                );
            }
            return Err(e);
        }
        tracing::info!("logged out");
        Ok(AccountStatus {
            state: LoginState::LoggedOut,
        })
    }

    /// A chat picker's answer: the recent chats for an empty query, else the matches (see [`tgferry_core::search`]
    /// for what a query costs). The real client lists chats without counts; a preview counts one. With `all`, every
    /// dialog is listed first, so an old chat outside the recent page (a deleted account) is found too.
    ///
    /// A flood wait is sat out as a preview's is; a newer search takes over from a waiting one.
    pub fn chat_search(&self, input: &ChatQuery) -> Result<ChatSearchResult, ApiError> {
        // The recent chats (no query) are usually kept already: they are never held back.
        let hold = !input.query.trim().is_empty();
        self.latest_through_waits(&self.inner.searches, hold, || self.search_once(input))
    }

    fn search_once(&self, input: &ChatQuery) -> Result<ChatSearchResult, ApiError> {
        let demo = self.inner.demo;
        let all = input.all.unwrap_or(false);
        let starred = input.starred.as_deref().unwrap_or_default();
        let (found, starred_missing) = self.with_account(|a| {
            let mut search = lock(&self.inner.search)?;
            let now = Instant::now();
            // A listing of every chat (asked for, or needed for an id) is counted on screen and can be stopped: an
            // account may hold thousands of chats.
            let mut found = self.counted(Counted::Chats, |watch| {
                if all {
                    search.find_all_watched(a, &input.query, now, watch)
                } else {
                    search.find_watched(a, &input.query, now, watch)
                }
            })?;
            let missing = search.add_starred(&mut found, starred);
            Ok((found, missing))
        })?;
        Ok(ChatSearchResult {
            chats: found.chats.iter().map(|c| row(c, demo)).collect(),
            found_by: match found.by {
                search::FoundBy::Recent => FoundBy::Recent,
                search::FoundBy::TooShort => FoundBy::TooShort,
                search::FoundBy::Reference => FoundBy::Reference,
                search::FoundBy::Search => FoundBy::Search,
            },
            min_query: u32_of(search::MIN_QUERY),
            every_dialog: found.every_dialog,
            starred_missing,
        })
    }

    /// What a transfer from one chat would do: counts and sizes per type, the ticked selection and the mode that
    /// applies. Downloads and sends nothing; the real client reads the message list of this one chat.
    ///
    /// The source history is read newest first for [`overview::WALK_BUDGET`] at most: a long one answers with what was
    /// read by then (`complete: false`, a lower bound) instead of keeping the user waiting; [`App::count_start`] reads
    /// all of it in the background. A history read once is kept, so the next preview of the chat reads nothing.
    ///
    /// A flood wait does not fail the preview: it is sat out (see [`App::preview_wait`], [`App::preview_cancel`]).
    pub fn preview(&self, request: &PreviewRequest) -> Result<PreviewInfo, ApiError> {
        self.preview_through_waits(request.from, || self.preview_once(request))
    }

    fn preview_once(&self, request: &PreviewRequest) -> Result<PreviewInfo, ApiError> {
        let limits = limits_of(&request.range)?;
        self.with_account(|a| {
            let chat = find(a, &self.inner.search, request.from, Role::Source)?;
            let history = self.history(a, chat.id)?;
            let messages = &history.messages;
            // The files already in the destination (its newest messages), once the destination is picked.
            let present = self.present_in(a, request.to)?;
            let p = plan::preview_skipping(
                &chat,
                messages,
                &filter_of(&request.kinds),
                &Dedupe::new(),
                request.copy_without_label,
                &limits,
                &present,
            )
            .map_err(plan_error)?;
            Ok(PreviewInfo {
                title: chat.title,
                mode: mode_of(p.mode),
                restricted: chat.protected,
                kinds: kind_rows(&p.kinds),
                selected: u32_of(p.selected),
                selected_bytes: p.selected_bytes,
                expired: u32_of(p.expired),
                duplicates: u32_of(p.duplicates),
                albums: u32_of(p.albums),
                album_items: u32_of(p.album_items),
                skipped_by_limit: u32_of(p.skipped_by_limit),
                at_destination: u32_of(p.at_destination),
                complete: history.complete,
            })
        })
    }

    /// The quick look at one chat (source or destination): messages per content type from the counters and the
    /// newest messages, without walking the history, so a chat with a long history answers as fast as a short one.
    ///
    /// A flood wait is sat out as a preview's is; the card of a chat picked later takes over from a waiting one.
    pub fn chat_overview(&self, request: &ChatOverviewRequest) -> Result<ChatOverview, ApiError> {
        self.latest_through_waits(&self.inner.overviews, true, || self.overview_once(request))
    }

    fn overview_once(&self, request: &ChatOverviewRequest) -> Result<ChatOverview, ApiError> {
        self.with_account(|a| {
            let chat = match find(a, &self.inner.search, request.chat, Role::Source) {
                // A wait is not "no such source": asking again at once would only repeat it.
                Err(e) if e.code != ErrorCode::FloodWait => {
                    find(a, &self.inner.search, request.chat, Role::Destination)
                }
                found => found,
            }?;
            let counts = a.chat_counts(chat.id).map_err(|e| telegram(&e))?;
            let recent = a
                .peek(chat.id, overview::PEEK_LIMIT)
                .map_err(|e| telegram(&e))?;
            Ok(ChatOverview {
                chat: chat.id,
                title: chat.title,
                total: u32_of(counts.total),
                kinds: ContentKind::ALL
                    .into_iter()
                    .filter(|k| counts.get(*k) > 0)
                    .map(|k| KindCount {
                        kind: k.into(),
                        count: u32_of(counts.get(k)),
                    })
                    .collect(),
                exact: counts.exact,
                recent: recent
                    .into_iter()
                    .map(|p| RecentMessage {
                        id: p.id,
                        date: p.date,
                        kind: p.kind.into(),
                        sender: p.sender,
                        text: p.text,
                        file_name: p.file_name,
                        size: p.size,
                    })
                    .collect(),
            })
        })
    }

    /// The files already in the destination (its newest messages), once the destination is picked; none before.
    fn present_in(&self, a: &mut dyn Account, to: Option<i64>) -> Result<Present, ApiError> {
        match to {
            Some(to) => {
                let to = find(a, &self.inner.search, to, Role::Destination)?;
                self.counted(Counted::Destination, |watch| {
                    present::read_watched(a, to.id, watch)
                })
            }
            None => Ok(Present::default()),
        }
    }

    /// The history of `chat`: kept from an earlier read, else read within [`overview::WALK_BUDGET`] and kept.
    fn history(&self, a: &mut dyn Account, chat: ChatId) -> Result<Arc<History>, ApiError> {
        let generation = {
            let mut kept = lock(&self.inner.histories)?;
            if let Some(history) = kept.get(chat) {
                return Ok(history);
            }
            kept.generation()
        };
        let read = overview::read_within(a, chat, overview::WALK_BUDGET, &mut Instant::now)
            .map_err(|e| telegram(&e))?;
        let history = Arc::new(read);
        lock(&self.inner.histories)?.put(generation, chat, Arc::clone(&history));
        Ok(history)
    }

    /// Count the whole history of a source chat in the background, page by page, continuing from what an earlier
    /// preview read; poll [`App::count_status`], stop with [`App::count_cancel`]. A chat already read whole answers
    /// `complete` at once. A count of another chat that still runs is stopped.
    pub fn count_start(&self, request: &CountRequest) -> Result<CountStatus, ApiError> {
        // A wait on the lookup is sat out as a preview's is (the count's own waits are in its status).
        let lookup = || {
            self.with_account(|a| {
                let chat = find(a, &self.inner.search, request.chat, Role::Source)?;
                let (kept, generation) = {
                    let mut histories = lock(&self.inner.histories)?;
                    (histories.get(chat.id), histories.generation())
                };
                let expected = match &kept {
                    Some(h) if h.complete => None,
                    // Telegram's counter, for "N of about M"; a count without it still runs.
                    _ => a.chat_counts(chat.id).ok().map(|c| u32_of(c.total)),
                };
                Ok((chat.id, kept, generation, expected))
            })
        };
        let (chat, kept, generation, expected) =
            self.read_through_waits(None, &|| false, lookup)?;
        let mut slot = lock(&self.inner.count)?;
        if slot.status.chat == Some(chat) && slot.status.state == CountState::Running {
            return Ok(slot.status.clone());
        }
        slot.cancel.store(true, Ordering::Relaxed);
        slot.job += 1;
        slot.cancel = Arc::new(AtomicBool::new(false));
        if let Some(h) = kept.as_ref().filter(|h| h.complete) {
            slot.status = CountStatus {
                chat: Some(chat),
                state: CountState::Complete,
                read: u32_of(h.messages.len()),
                expected: None,
                message: None,
                resume_at_ms: None,
            };
            return Ok(slot.status.clone());
        }
        let seed = kept.map_or(
            Seed {
                newest_first: Vec::new(),
                before: None,
            },
            |h| Seed {
                newest_first: h.messages.iter().rev().cloned().collect(),
                before: h.messages.first().map(|m| m.id),
            },
        );
        slot.status = CountStatus {
            chat: Some(chat),
            state: CountState::Running,
            read: u32_of(seed.newest_first.len()),
            expected,
            message: None,
            resume_at_ms: None,
        };
        let (app, job, cancel) = (self.clone(), slot.job, Arc::clone(&slot.cancel));
        // An older thread ends on its own (its flag is set); only the newest one is joined by `wait_count`.
        slot.handle = Some(std::thread::spawn(move || {
            app.run_count(job, chat, seed, generation, &cancel);
        }));
        Ok(slot.status.clone())
    }

    /// How far the background count got.
    pub fn count_status(&self) -> Result<CountStatus, ApiError> {
        Ok(lock(&self.inner.count)?.status.clone())
    }

    /// Ask the background count to stop after the current page; what it read is kept.
    pub fn count_cancel(&self) -> Result<CountStatus, ApiError> {
        let slot = lock(&self.inner.count)?;
        slot.cancel.store(true, Ordering::Relaxed);
        Ok(slot.status.clone())
    }

    /// Stop a background count and the waiting previews without waiting for them (login, logout, a transfer takes
    /// the session).
    fn stop_reads(&self) {
        if let Ok(mut waits) = self.inner.preview_waits.lock() {
            waits.cancel();
        }
        if let Ok(slot) = self.inner.count.lock() {
            slot.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Wait for the background count thread (tests).
    pub fn wait_count(&self) {
        let handle = lock(&self.inner.count)
            .ok()
            .and_then(|mut s| s.handle.take());
        if handle.is_some_and(|h| h.join().is_err()) {
            tracing::error!("the count thread panicked");
        }
    }

    /// Update the status of count `job`, unless a newer count replaced it.
    fn count_update(&self, job: u64, f: impl FnOnce(&mut CountStatus)) {
        if let Ok(mut slot) = self.inner.count.lock()
            && slot.job == job
        {
            f(&mut slot.status);
        }
    }

    /// The thread of a count: one page per session lock (other calls go between pages), until the history ends, the
    /// cancel flag is set or a call fails. A flood wait is counted down and sat out, then the same page is asked again.
    /// What was read is kept for the previews.
    fn run_count(&self, job: u64, chat: ChatId, seed: Seed, generation: u64, cancel: &AtomicBool) {
        let op = self.begin(Note::new(
            ActivityKind::Preview,
            ActivityPhase::Start,
            "activity.count.run",
        ));
        let Seed {
            mut newest_first,
            mut before,
        } = seed;
        let cancelled = || cancel.load(Ordering::Relaxed);
        let publish = |at| self.count_update(job, |s| s.resume_at_ms = at);
        let mut sleeper = ReadSleeper::new(self, Some(op), &cancelled, &publish);
        let end = loop {
            if cancelled() {
                break Ok(false);
            }
            // The session is taken per call, so a wait holds nothing.
            let page = backoff::retry(&read_policy(), &mut sleeper, || {
                match self.with_account(|a| Ok(a.history_page(chat, before, overview::PAGE))) {
                    Ok(page) => page.map(Ok),
                    Err(e) => Ok(Err(e)),
                }
            });
            let page = match page {
                Ok(page) => page,
                Err(_) if cancelled() => break Ok(false),
                Err(e) => Err(telegram(&e)),
            };
            match page {
                Ok(page) => {
                    newest_first.extend(page.messages);
                    let read = u32_of(newest_first.len());
                    self.count_update(job, |s| s.read = read);
                    match page.next {
                        None => break Ok(true),
                        Some(next) => before = Some(next),
                    }
                }
                Err(e) => break Err(e),
            }
        };
        let read = u32_of(newest_first.len());
        if end.is_ok() && !newest_first.is_empty() {
            newest_first.reverse();
            let complete = matches!(end, Ok(true));
            let history = Arc::new(History {
                messages: newest_first,
                complete,
            });
            if let Ok(mut kept) = self.inner.histories.lock() {
                kept.put(generation, chat, history);
            }
        }
        let (state, message) = match end {
            Ok(true) => (CountState::Complete, None),
            Ok(false) => (CountState::Cancelled, None),
            Err(e) => (CountState::Failed, Some(e.to_string())),
        };
        tracing::info!(chat, read, ?state, "history count ended");
        let mut ended = None;
        self.count_update(job, |s| {
            s.state = state;
            s.read = read;
            s.message = message;
            ended = Some(s.clone());
        });
        if let Some(status) = ended {
            self.note(op, activity::count_end(&status));
        }
    }

    /// The plan of a transfer from one chat as one line per unit (what a start would move, in order), the same lines as
    /// `tgferry-cli copy --dry-run --list`. Capped at [`LIST_LINES_MAX`] lines; `more` counts the units left out of the text.
    ///
    /// A flood wait is sat out as a preview's is.
    pub fn plan_list(&self, request: &PreviewRequest) -> Result<PlanList, ApiError> {
        self.preview_through_waits(request.from, || self.list_once(request))
    }

    fn list_once(&self, request: &PreviewRequest) -> Result<PlanList, ApiError> {
        let limits = limits_of(&request.range)?;
        self.with_account(|a| {
            let chat = find(a, &self.inner.search, request.from, Role::Source)?;
            let history = self.history(a, chat.id)?;
            // The same destination window as the preview, so the list matches its counts.
            let present = self.present_in(a, request.to)?;
            let plan = plan::build_skipping(
                &chat,
                &history.messages,
                &filter_of(&request.kinds),
                &Dedupe::new(),
                request.copy_without_label,
                &limits,
                &present,
            )
            .map_err(plan_error)?;
            let mut lines = report::list_lines(&plan);
            let units = u32_of(lines.len());
            lines.truncate(LIST_LINES_MAX);
            Ok(PlanList {
                units,
                more: units.saturating_sub(u32_of(lines.len())),
                lines,
                complete: history.complete,
            })
        })
    }

    /// Write the report of the last run that ended to `<data>/reports/<file_name>` (`.json` or `.csv`, atomic). The
    /// name is a plain file name: a path or another extension is refused.
    pub fn report_save(&self, request: &ReportSaveRequest) -> Result<ReportSaved, ApiError> {
        let name = request.file_name.trim();
        let bad = |why: &str| ApiError::new(ErrorCode::BadReportName, why);
        if Path::new(name).file_name() != Some(OsStr::new(name)) || name.starts_with('.') {
            return Err(bad("the report name must be a plain file name"));
        }
        let path = self.inner.paths.data.join("reports").join(name);
        let format = ReportFormat::for_path(&path).map_err(|e| bad(&e.to_string()))?;
        let report = lock(&self.inner.transfer)?
            .report
            .clone()
            .ok_or_else(|| ApiError::new(ErrorCode::NoReport, "no transfer has ended yet"))?;
        report.write(&path, format).map_err(|e| files(&e))?;
        Ok(ReportSaved {
            path: path.display().to_string(),
        })
    }

    /// The state of the transfer.
    pub fn transfer_status(&self) -> Result<TransferStatus, ApiError> {
        let status = lock(&self.inner.transfer)?.status.clone();
        Ok(self.with_waits(status))
    }

    /// Start a transfer; it runs on its own thread, poll [`App::transfer_status`].
    pub fn transfer_start(&self, request: &TransferRequest) -> Result<TransferStatus, ApiError> {
        if self.transfer_status()?.state == TransferState::Waiting {
            return Err(ApiError::new(
                ErrorCode::Busy,
                "a transfer waits for Telegram: pause or cancel it first",
            ));
        }
        // A resume calls `launch` itself and counts its wait in `wait_again`, so the count sits here.
        let started = self.counted_flood(None, ActivityKind::Transfer, self.launch(request));
        started.map(|status| self.with_waits(status))
    }

    fn launch(&self, request: &TransferRequest) -> Result<TransferStatus, ApiError> {
        let mut guard = self.lock_session()?;
        if self.running()? {
            return Err(ApiError::new(ErrorCode::Busy, "a transfer is running"));
        }
        self.ensure(&mut guard)?;
        let session = guard
            .as_mut()
            .ok_or_else(|| ApiError::new(ErrorCode::Internal, "no session"))?;
        if session.login().step() != LoginStep::Done {
            return Err(ApiError::new(ErrorCode::NotLoggedIn, "log in first"));
        }
        if request.kinds.is_empty() {
            return Err(ApiError::new(
                ErrorCode::NoKinds,
                "no content type is selected",
            ));
        }
        let limits = limits_of(&request.range)?;
        if request.paged() && (limits.max_messages.is_some() || limits.max_bytes.is_some()) {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                "a page size or a search cannot be combined with a message or size limit",
            ));
        }
        pair(
            session.account(),
            &self.inner.search,
            request.from,
            request.to,
            Lookup::Fresh,
        )?;
        self.inner.paths.ensure().map_err(|e| files(&e))?;
        let Some(taken) = guard.take() else {
            return Err(ApiError::new(ErrorCode::Internal, "no session"));
        };
        self.inner.control.clear();
        // The transfer takes the session: a count or a waiting preview stops (what it read is kept).
        self.stop_reads();
        let mut slot = lock(&self.inner.transfer)?;
        slot.status = TransferStatus {
            state: TransferState::Running,
            ..idle()
        };
        slot.request = Some(request.clone());
        slot.report = None;
        slot.busy = true;
        slot.cancel = false;
        slot.round += 1;
        // Saved while it runs: closing the app or a crash leaves a transfer the next start offers to resume.
        self.keep(slot.request.as_ref(), &slot.status, false);
        let app = self.clone();
        let request = request.clone();
        slot.handle = Some(std::thread::spawn(move || {
            app.run_transfer(taken, &request);
        }));
        Ok(slot.status.clone())
    }

    fn state_name(&self, from: ChatId, to: ChatId) -> String {
        let mode = if self.inner.demo { "demo" } else { "real" };
        format!("{mode}-{from}-{to}")
    }

    /// Forget the saved state of the last request so a transfer starts from zero.
    pub fn transfer_reset(&self) -> Result<TransferStatus, ApiError> {
        let mut slot = lock(&self.inner.transfer)?;
        if slot.busy {
            return Err(ApiError::new(ErrorCode::Busy, "a transfer is running"));
        }
        if let Some(request) = &slot.request {
            let state = self
                .inner
                .paths
                .state_file(&self.state_name(request.from, request.to));
            match std::fs::remove_file(&state) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(files(&e)),
            }
        }
        slot.round += 1;
        slot.status = idle();
        slot.request = None;
        slot.report = None;
        self.forget_waiting();
        Ok(slot.status.clone())
    }

    /// Wait for the transfer thread, and for the timer and run that follow it (tests).
    pub fn wait_idle(&self) {
        let next = || {
            lock(&self.inner.transfer)
                .ok()
                .and_then(|mut s| s.handle.take())
        };
        while let Some(handle) = next() {
            if handle.join().is_err() {
                tracing::error!("the transfer thread panicked");
            }
        }
    }

    fn set_status(&self, status: TransferStatus) {
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.status = status;
        }
    }

    /// A report about the file in flight only touches that part of the status: it is not a handled item. Says whether
    /// this was one.
    fn set_file(&self, p: &Progress) -> bool {
        let Some(file) = p.file else {
            return false;
        };
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.status.file = Some(FileProgress {
                uploading: file.upload,
                done: file.done,
                total: file.total,
            });
        }
        true
    }

    fn set_reading_page(&self, page: Option<u32>) {
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.status.reading_page = page;
            slot.status.reading_destination = None;
        }
    }

    /// The destination's newest messages are being read by a page-by-page run: `read` of them so far.
    fn set_reading_destination(&self, read: usize) {
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.status.reading_destination = Some(u32_of(read));
        }
    }

    /// The thread of a transfer: runs it, gives the session back, then publishes the end state.
    fn run_transfer(&self, mut session: Box<dyn Session>, request: &TransferRequest) {
        let op = self.begin(Note::new(
            ActivityKind::Transfer,
            ActivityPhase::Start,
            "activity.transfer.run",
        ));
        let result = match self.inner.pace {
            Some(intervals) => {
                self.execute_either(&mut Paced::new(session.account(), intervals), request, op)
            }
            None => self.execute_either(session.account(), request, op),
        };
        let status = match result {
            Ok(s) => s,
            Err(e) => TransferStatus {
                state: TransferState::Failed,
                message: Some(e.to_string()),
                ..idle()
            },
        };
        if let Ok(mut guard) = self.inner.session.lock() {
            *guard = Some(session);
        }
        // The destination holds more now: the pickers ask again, and both chats are read again.
        if let Ok(mut search) = self.inner.search.lock() {
            search.refresh();
        }
        if let Ok(mut kept) = self.inner.histories.lock() {
            kept.forget(request.from);
            kept.forget(request.to);
        }
        let finished = status.state == TransferState::Finished;
        self.settle(op, status);
        if finished {
            self.notify("notify.finished");
        }
    }

    fn execute_either(
        &self,
        account: &mut dyn Account,
        request: &TransferRequest,
        op: u64,
    ) -> Result<TransferStatus, Box<dyn std::error::Error>> {
        if request.paged() {
            self.execute_paged(account, request, op)
        } else {
            self.execute(account, request, op)
        }
    }

    /// An item that failed since the last progress call becomes an activity event of its own.
    fn note_new_failure(&self, p: &Progress, failed_seen: &mut usize) {
        if p.failed <= *failed_seen {
            return;
        }
        *failed_seen = p.failed;
        let Some((message, reason)) = p.last_failure else {
            return;
        };
        if let Ok(mut log) = self.inner.activity.lock() {
            log.single(activity::item_failed(message, reason), activity::now_ms());
        }
    }

    fn execute(
        &self,
        account: &mut dyn Account,
        request: &TransferRequest,
        op: u64,
    ) -> Result<TransferStatus, Box<dyn std::error::Error>> {
        let seen = pair(
            account,
            &self.inner.search,
            request.from,
            request.to,
            Lookup::Seen,
        );
        let pair = self
            .counted_flood(Some(op), ActivityKind::Transfer, seen)
            .map_err(|e| e.to_string())?;
        let policy = policy_of(request);
        let kinds = filter_of(&request.kinds);
        let read = self.read_both(account, op, &policy, (pair.from.id, &kinds), pair.to.id);
        let (messages, present) = match read {
            Ok(Some(read)) => read,
            Ok(None) => return Ok(stopped_reading()),
            Err(TransferError::FloodWait { seconds }) => return Ok(flood_end(seconds)),
            Err(e) => return Err(e.into()),
        };
        let plan = plan::build_skipping(
            &pair.from,
            &messages,
            &kinds,
            &Dedupe::new(),
            request.copy_without_label,
            &limits_of(&request.range).map_err(|e| e.message)?,
            &present,
        )?;
        let ctx = RunContext {
            skipped: Skipped {
                repeated: u32_of(plan.skipped_duplicates),
                expired: u32_of(plan.skipped_expired),
                present: u32_of(plan.skipped_present),
            },
            bytes_total: plan.bytes,
            started: Instant::now(),
            open_ended: false,
            chunks: None,
        };
        let mut meter = Meter::new();
        self.set_status(TransferStatus {
            state: TransferState::Running,
            total: u32_of(plan.entries.len()),
            skipped_repeated: ctx.skipped.repeated,
            skipped_expired: ctx.skipped.expired,
            skipped_present: ctx.skipped.present,
            bytes_total: ctx.bytes_total,
            ..idle()
        });
        let mut store = FileStore::new(
            self.inner
                .paths
                .state_file(&self.state_name(request.from, request.to)),
        );
        let job = Job {
            plan: &plan,
            to: pair.to.id,
            policy,
            save_every: 5,
        };
        self.note(
            op,
            Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Progress,
                "activity.transfer.planned",
            )
            .args([u32_of(plan.entries.len()), ctx.skipped.total()]),
        );
        let delay = self.inner.item_delay;
        let started_at = unix_now();
        let mut failed_seen = 0;
        let mut copy_told = false;
        let (outcome, progress) = transfer::run(
            &job,
            account,
            &mut store,
            &mut ActivitySleeper::new(self, op),
            &self.inner.control,
            &mut |p| {
                if self.set_file(p) {
                    return;
                }
                self.note_new_failure(p, &mut failed_seen);
                if p.forward_restricted && !copy_told {
                    copy_told = true;
                    self.note(op, activity::copy_instead());
                }
                self.set_status(from_progress(TransferState::Running, p, &ctx, &mut meter));
                std::thread::sleep(delay);
            },
        )?;
        let moved = Moved {
            plan: &plan,
            to: pair.to.id,
            started_at,
        };
        self.keep_report(&moved, &store.load()?, outcome);
        Ok(end_status(outcome, &progress, &ctx, &mut meter))
    }

    /// Keep the report of the run that just ended, for "save report".
    fn keep_report(&self, moved: &Moved<'_>, state: &resume::State, outcome: Outcome) {
        let ended = match outcome {
            Outcome::Finished => "finished",
            Outcome::Interrupted => "stopped",
            Outcome::FloodWait { .. } => "paused",
        };
        let report = Report::build(
            moved.plan,
            state,
            moved.to,
            ended,
            moved.started_at,
            unix_now(),
        );
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.report = Some(report);
        }
    }

    /// The paged run: one page of the source in memory at a time, a cursor in the state file.
    fn execute_paged(
        &self,
        account: &mut dyn Account,
        request: &TransferRequest,
        op: u64,
    ) -> Result<TransferStatus, Box<dyn std::error::Error>> {
        let seen = pair(
            account,
            &self.inner.search,
            request.from,
            request.to,
            Lookup::Seen,
        );
        let pair = self
            .counted_flood(Some(op), ActivityKind::Transfer, seen)
            .map_err(|e| e.to_string())?;
        let limits = limits_of(&request.range).map_err(|e| e.message)?;
        let query = chunk::Query {
            filter: filter_of(&request.kinds),
            since: limits.since,
            until: limits.until,
            text: request
                .search
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
        };
        let job = chunk::ChunkJob {
            source: &pair.from,
            to: pair.to.id,
            query: &query,
            page_size: request.page_size.map_or(chunk::DEFAULT_PAGE, |n| {
                usize::try_from(n).unwrap_or(usize::MAX)
            }),
            copy_without_label: request.copy_without_label,
            policy: policy_of(request),
            restart: request.restart.unwrap_or(false),
        };
        let mut store = FileStore::new(
            self.inner
                .paths
                .state_file(&self.state_name(request.from, request.to)),
        );
        let mut ctx = RunContext {
            skipped: Skipped::default(),
            bytes_total: 0,
            started: Instant::now(),
            open_ended: true,
            chunks: about_pages(account, pair.from.id, &query, job.page_size),
        };
        let mut meter = Meter::new();
        self.set_status(TransferStatus {
            state: TransferState::Running,
            ..idle()
        });
        let (delay, started_at) = (self.inner.item_delay, unix_now());
        let mut failed_seen = 0;
        let mut copy_told = false;
        let (outcome, progress, _stats) = chunk::run_watched(
            &job,
            account,
            &mut store,
            &mut ActivitySleeper::new(self, op),
            &self.inner.control,
            &mut |event| match event {
                chunk::Event::Progress(p) => {
                    if self.set_file(p) {
                        return;
                    }
                    self.note_new_failure(p, &mut failed_seen);
                    if p.forward_restricted && !copy_told {
                        copy_told = true;
                        self.note(op, activity::copy_instead());
                    }
                    self.set_status(from_progress(TransferState::Running, p, &ctx, &mut meter));
                    std::thread::sleep(delay);
                }
                chunk::Event::Reading { page } => self.set_reading_page(Some(u32_of(page))),
                chunk::Event::Read { .. } => self.set_reading_page(None),
                chunk::Event::LeftOut(out) => {
                    ctx.skipped = Skipped {
                        repeated: u32_of(out.duplicates),
                        expired: u32_of(out.expired),
                        present: u32_of(out.present),
                    };
                }
                chunk::Event::Destination => self.set_reading_destination(0),
                chunk::Event::DestinationRead { messages } => {
                    self.set_reading_destination(messages);
                }
            },
        )
        .map_err(|e| e.to_string())?;
        let status = from_progress(
            match outcome {
                Outcome::Finished => TransferState::Finished,
                Outcome::Interrupted => TransferState::Paused,
                Outcome::FloodWait { .. } => TransferState::FloodWait,
            },
            &progress,
            &ctx,
            &mut meter,
        );
        self.end_paged(status, outcome, &store, job.to, started_at, &ctx.skipped)
    }

    /// End a page-by-page run: tell a flood wait's seconds and keep its report (it has no whole plan: the state file
    /// is the record), for "save report". Returns the final status.
    fn end_paged(
        &self,
        mut status: TransferStatus,
        outcome: Outcome,
        store: &FileStore,
        to: ChatId,
        started_at: i64,
        skipped: &Skipped,
    ) -> Result<TransferStatus, Box<dyn std::error::Error>> {
        let state = store.load()?;
        if let Outcome::FloodWait { seconds } = outcome {
            status.wait_seconds = Some(seconds);
        }
        let ended = match outcome {
            Outcome::Finished => "finished",
            Outcome::Interrupted => "stopped",
            Outcome::FloodWait { .. } => "paused",
        };
        let report = Report::from_state(
            &state,
            to,
            ended,
            started_at,
            unix_now(),
            tgferry_core::report::Skipped {
                duplicates: u64::from(skipped.repeated),
                expired: u64::from(skipped.expired),
                by_limit: 0,
                at_destination: u64::from(skipped.present),
            },
        );
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.report = Some(report);
        }
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_checks_the_chats_as_they_are_now_not_as_the_picker_saw_them() {
        let mut account = tgferry_core::fake::FakeAccount::demo();
        let search = Mutex::new(ChatSearch::new());
        lock(&search)
            .expect("lock")
            .find(&mut account, "", Instant::now())
            .expect("recent");
        // After the picker showed them: the source turned on "restrict saving content", the account left the
        // destination.
        account.chats[0].protected = true;
        account.chats[4].member = false;
        let seen = pair(&mut account, &search, 1, 2, Lookup::Seen).expect("seen");
        assert!(!seen.from.protected, "the picker's copy is stale");
        let fresh = pair(&mut account, &search, 1, 2, Lookup::Fresh).expect("fresh");
        assert!(fresh.from.protected);
        assert_eq!(
            pair(&mut account, &search, 1, 5, Lookup::Fresh).map(|_| ()),
            Err(ApiError::new(
                ErrorCode::NotMember,
                "chat 5 is not one of the account's chats"
            ))
        );
    }

    #[test]
    fn a_deleted_account_is_read_from_but_never_sent_to() {
        let mut account = tgferry_core::fake::FakeAccount::demo();
        // "Old friends" (id 2) deleted their account: the history stays in the dialog list.
        account.chats[1].deleted = true;
        let search = Mutex::new(ChatSearch::new());
        lock(&search)
            .expect("lock")
            .find(&mut account, "", Instant::now())
            .expect("recent");
        for lookup in [Lookup::Seen, Lookup::Fresh] {
            let source = pair(&mut account, &search, 2, 1, lookup).expect("a deleted source");
            assert!(source.from.deleted);
            // The picker gets the mark, so it labels the row and keeps it out of the destination picker.
            assert!(row(&source.from, false).deleted);
            assert_eq!(
                pair(&mut account, &search, 1, 2, lookup).map(|_| ()),
                Err(ApiError::new(
                    ErrorCode::NotMember,
                    "chat 2 is a deleted account: nothing can be sent to it"
                ))
            );
        }
    }
}
