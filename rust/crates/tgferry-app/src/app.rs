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
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tgferry_core::backoff::{Policy, RetryNotice, RetryReason, Sleeper};
use tgferry_core::chunk;
use tgferry_core::cleanup;
use tgferry_core::config::{self, Credentials};
use tgferry_core::dedupe::Dedupe;
use tgferry_core::login::LoginStep;
use tgferry_core::model::{
    ChatId, ChatInfo, ChatKind, ContentFilter, ContentKind, ContentStats, Message, MessageId, Role,
};
use tgferry_core::overview::{self, History};
use tgferry_core::paths::AppPaths;
use tgferry_core::plan::{self, Method, PlanError};
use tgferry_core::present::{self, Present};
use tgferry_core::report::{self, Report, ReportFormat};
use tgferry_core::resume::{FileStore, ResumeStore};
use tgferry_core::search::{self, ChatSearch};
use tgferry_core::traits::{Account, TransferError};
use tgferry_core::transfer::{self, Control, Job, Outcome, Progress};
use tgferry_core::version;

use crate::activity::{self, ActivityLog, Note};
use crate::dto::{
    AboutInfo, AccountStatus, ActivityKind, ActivityPage, ActivityPhase, ActivitySince, ApiError,
    ChatOverview, ChatOverviewRequest, ChatQuery, ChatRow, ChatSearchResult, ConnectionState,
    ContentType, CountRequest, CountState, CountStatus, CredentialsInfo, CredentialsSave,
    DeleteInfo, DeleteRequest, DeleteResult, ErrorCode, FoundBy, KindCount, KindRow, LoginPhone,
    LoginSecret, LoginState, PlanList, PreviewInfo, PreviewRequest, RangeRequest, RecentMessage,
    ReportSaveRequest, ReportSaved, SettingsInfo, TransferMode, TransferRequest, TransferState,
    TransferStatus,
};
use crate::histories::Histories;
use crate::session::{self, Factory, REAL_CLIENT_BUILT, Session};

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
    let code = match e {
        TransferError::FloodWait { .. } => ErrorCode::FloodWait,
        _ => ErrorCode::Telegram,
    };
    ApiError::new(code, e.to_string())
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
    control: Control,
    /// What the app did, for the status bar. Taken last and alone (never held while taking another lock).
    activity: Mutex<ActivityLog>,
}

/// Sleeps the transfer thread and tells the activity why first (a `FLOOD_WAIT` or a temporary failure).
struct ActivitySleeper<'a> {
    app: &'a App,
    op: u64,
}

impl Sleeper for ActivitySleeper<'_> {
    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn retrying(&mut self, notice: &RetryNotice) {
        if let RetryReason::FloodWait { .. } = notice.reason {
            let until = activity::now_ms()
                .saturating_add(i64::try_from(notice.wait.as_millis()).unwrap_or(i64::MAX));
            self.app
                .set_connection(ConnectionState::Waiting, Some(until));
        }
        self.app.note(self.op, activity::retry_note(notice));
    }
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
        skipped: 0,
        already_done: 0,
        bytes_done: 0,
        bytes_total: 0,
        elapsed_seconds: 0,
        speed_bps: 0,
        eta_seconds: None,
        wait_seconds: None,
        message: None,
    }
}

const fn no_count() -> CountStatus {
    CountStatus {
        chat: None,
        state: CountState::Idle,
        read: 0,
        expected: None,
        message: None,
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

/// What a run knows besides the counters, for the speed and the left-out count.
#[derive(Debug, Clone, Copy)]
struct RunContext {
    skipped: u32,
    bytes_total: u64,
    started: Instant,
}

/// Bytes per second of this run and the seconds left. The bytes decide when they are known; items decide for a plan
/// of text only.
fn estimate(elapsed: Duration, p: &Progress, bytes_total: u64) -> (u64, Option<u32>) {
    let secs = elapsed.as_secs_f64();
    let moved = p.forwarded + p.reuploaded;
    if secs < 0.5 || moved == 0 {
        return (0, None);
    }
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a display estimate: rounding is fine"
    )]
    {
        let speed = (p.bytes_run as f64 / secs).round() as u64;
        let left_bytes = bytes_total.saturating_sub(p.bytes_done);
        let left_items = p.total.saturating_sub(p.done);
        let eta = if speed > 0 && bytes_total > 0 {
            left_bytes as f64 / speed as f64
        } else {
            left_items as f64 / (moved as f64 / secs)
        };
        (speed, Some(eta.round() as u32))
    }
}

fn from_progress(state: TransferState, p: &Progress, ctx: &RunContext) -> TransferStatus {
    let elapsed = ctx.started.elapsed();
    let (speed_bps, eta) = estimate(elapsed, p, ctx.bytes_total);
    TransferStatus {
        state,
        total: u32_of(p.total),
        done: u32_of(p.done),
        forwarded: u32_of(p.forwarded),
        reuploaded: u32_of(p.reuploaded),
        failed: u32_of(p.failed),
        skipped: ctx.skipped,
        already_done: u32_of(p.already),
        bytes_done: p.bytes_done,
        bytes_total: ctx.bytes_total,
        elapsed_seconds: u32_of(elapsed.as_secs()),
        speed_bps,
        eta_seconds: if state == TransferState::Running {
            eta
        } else {
            None
        },
        wait_seconds: None,
        message: None,
    }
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

/// The ticked kinds of a request and the source messages of those kinds only: a long chat is not read for kinds that
/// will not move.
fn read_ticked(
    account: &mut dyn Account,
    from: ChatId,
    request: &TransferRequest,
) -> Result<(ContentFilter, Vec<Message>), String> {
    let kinds = filter_of(&request.kinds);
    let messages = account
        .messages_of(from, &kinds)
        .map_err(|e| e.to_string())?;
    Ok((kinds, messages))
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
        Self::with_factory(paths, factory, demo, item_delay)
    }

    /// An app over a session factory of the caller (tests give it scripted fakes).
    #[must_use]
    pub fn with_factory(
        paths: AppPaths,
        factory: Factory,
        demo: bool,
        item_delay: Duration,
    ) -> Self {
        let app = Self {
            inner: Arc::new(Inner {
                paths,
                demo,
                item_delay,
                factory,
                session: Mutex::new(None),
                login_state: Mutex::new(LoginState::LoggedOut),
                search: Mutex::new(ChatSearch::new()),
                transfer: Mutex::new(Slot {
                    status: idle(),
                    request: None,
                    handle: None,
                    report: None,
                }),
                histories: Mutex::new(Histories::default()),
                count: Mutex::new(CountSlot {
                    status: no_count(),
                    job: 0,
                    cancel: Arc::new(AtomicBool::new(false)),
                    handle: None,
                }),
                control: Control::new(),
                activity: Mutex::new(ActivityLog::new()),
            }),
        };
        if !demo {
            app.forget_session_unless_kept();
        }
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
        match std::fs::remove_file(paths.session_file()) {
            Ok(()) => {
                tracing::info!("stay logged in is off: the saved session was removed");
                self.single(Note::new(
                    ActivityKind::Login,
                    ActivityPhase::Ok,
                    "activity.session.forgotten",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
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
        Ok(lock(&self.inner.transfer)?.status.state == TransferState::Running)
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
        let mut guard = lock(&self.inner.session)?;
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
        let mut guard = lock(&self.inner.session)?;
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
        self.stop_count();
        self.with_session(|s| {
            s.login()
                .request_code(&input.phone)
                .map(drop)
                .map_err(|e| telegram(&e))
        })?;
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
        self.with_session(|s| {
            s.login()
                .submit_code(&input.secret)
                .map(drop)
                .map_err(|e| telegram(&e))
        })?;
        self.after_login_step()
    }

    /// Send the 2FA password.
    pub fn login_password(&self, input: &LoginSecret) -> Result<AccountStatus, ApiError> {
        self.with_session(|s| {
            s.login()
                .submit_password(&input.secret)
                .map(drop)
                .map_err(|e| telegram(&e))
        })?;
        self.after_login_step()
    }

    /// End the session: Telegram is told, the session file is gone, the next start asks for the code again.
    pub fn logout(&self) -> Result<AccountStatus, ApiError> {
        let mut guard = lock(&self.inner.session)?;
        if guard.is_none() && self.running()? {
            return Err(ApiError::new(
                ErrorCode::Busy,
                "a transfer is running; stop it first",
            ));
        }
        if let Some(s) = guard.as_mut() {
            s.login().sign_out().map_err(|e| telegram(&e))?;
        }
        *guard = None;
        lock(&self.inner.search)?.clear();
        lock(&self.inner.histories)?.clear();
        self.stop_count();
        self.remember_login(LoginState::LoggedOut);
        self.set_connection(ConnectionState::NotConnected, None);
        if !self.inner.demo {
            match std::fs::remove_file(self.inner.paths.session_file()) {
                Ok(()) => self.single(Note::new(
                    ActivityKind::Login,
                    ActivityPhase::Ok,
                    "activity.session.removed",
                )),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(files(&e)),
            }
        }
        tracing::info!("logged out");
        Ok(AccountStatus {
            state: LoginState::LoggedOut,
        })
    }

    /// A chat picker's answer: the recent chats for an empty query, else the matches (see [`tgferry_core::search`]
    /// for what a query costs). The real client lists chats without counts; a preview counts one. With `all`, every
    /// dialog is listed first, so an old chat outside the recent page (a deleted account) is found too.
    pub fn chat_search(&self, input: &ChatQuery) -> Result<ChatSearchResult, ApiError> {
        let demo = self.inner.demo;
        let all = input.all.unwrap_or(false);
        let found = self.with_account(|a| {
            let mut search = lock(&self.inner.search)?;
            let now = Instant::now();
            if all {
                search.find_all(a, &input.query, now)
            } else {
                search.find(a, &input.query, now)
            }
            .map_err(|e| telegram(&e))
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
        })
    }

    /// What a transfer from one chat would do: counts and sizes per type, the ticked selection and the mode that
    /// applies. Downloads and sends nothing; the real client reads the message list of this one chat.
    ///
    /// The source history is read newest first for [`overview::WALK_BUDGET`] at most: a long one answers with what was
    /// read by then (`complete: false`, a lower bound) instead of keeping the user waiting; [`App::count_start`] reads
    /// all of it in the background. A history read once is kept, so the next preview of the chat reads nothing.
    pub fn preview(&self, request: &PreviewRequest) -> Result<PreviewInfo, ApiError> {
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
    pub fn chat_overview(&self, request: &ChatOverviewRequest) -> Result<ChatOverview, ApiError> {
        self.with_account(|a| {
            let chat = find(a, &self.inner.search, request.chat, Role::Source)
                .or_else(|_| find(a, &self.inner.search, request.chat, Role::Destination))?;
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
                present::read(a, to.id).map_err(|e| telegram(&e))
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
        let (chat, kept, generation, expected) = self.with_account(|a| {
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
        })?;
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

    /// Stop a background count without waiting for it (logout, a transfer takes the session).
    fn stop_count(&self) {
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
    /// cancel flag is set or a call fails. What was read is kept for the previews.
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
        let end = loop {
            if cancel.load(Ordering::Relaxed) {
                break Ok(false);
            }
            let page = self.with_account(|a| {
                a.history_page(chat, before, overview::PAGE)
                    .map_err(|e| telegram(&e))
            });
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
    pub fn plan_list(&self, request: &PreviewRequest) -> Result<PlanList, ApiError> {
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
        Ok(lock(&self.inner.transfer)?.status.clone())
    }

    /// Start a transfer; it runs on its own thread, poll [`App::transfer_status`].
    pub fn transfer_start(&self, request: &TransferRequest) -> Result<TransferStatus, ApiError> {
        let mut guard = lock(&self.inner.session)?;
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
        // The transfer takes the session: a count that runs stops (what it read is kept).
        self.stop_count();
        let mut slot = lock(&self.inner.transfer)?;
        slot.status = TransferStatus {
            state: TransferState::Running,
            ..idle()
        };
        slot.request = Some(request.clone());
        slot.report = None;
        let app = self.clone();
        let request = request.clone();
        slot.handle = Some(std::thread::spawn(move || {
            app.run_transfer(taken, &request);
        }));
        Ok(slot.status.clone())
    }

    /// Continue a paused transfer with the same request (the state file skips what is done).
    pub fn transfer_resume(&self) -> Result<TransferStatus, ApiError> {
        let request = lock(&self.inner.transfer)?.request.clone();
        match request {
            Some(r) => self.transfer_start(&r),
            None => Err(ApiError::new(ErrorCode::Invalid, "nothing to resume")),
        }
    }

    /// Ask the running transfer to stop after the current item.
    pub fn transfer_pause(&self) -> Result<TransferStatus, ApiError> {
        self.inner.control.request_stop();
        self.transfer_status()
    }

    fn state_name(&self, from: ChatId, to: ChatId) -> String {
        let mode = if self.inner.demo { "demo" } else { "real" };
        format!("{mode}-{from}-{to}")
    }

    /// Forget the saved state of the last request so a transfer starts from zero.
    pub fn transfer_reset(&self) -> Result<TransferStatus, ApiError> {
        let mut slot = lock(&self.inner.transfer)?;
        if slot.status.state == TransferState::Running {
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
        slot.status = idle();
        slot.request = None;
        slot.report = None;
        Ok(slot.status.clone())
    }

    /// Wait for the transfer thread (tests).
    pub fn wait_idle(&self) {
        let handle = lock(&self.inner.transfer)
            .ok()
            .and_then(|mut s| s.handle.take());
        if handle.is_some_and(|h| h.join().is_err()) {
            tracing::error!("the transfer thread panicked");
        }
    }

    fn set_status(&self, status: TransferStatus) {
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.status = status;
        }
    }

    /// The thread of a transfer: runs it, gives the session back, then publishes the end state.
    fn run_transfer(&self, mut session: Box<dyn Session>, request: &TransferRequest) {
        let op = self.begin(Note::new(
            ActivityKind::Transfer,
            ActivityPhase::Start,
            "activity.transfer.run",
        ));
        let result = if request.paged() {
            self.execute_paged(session.account(), request, op)
        } else {
            self.execute(session.account(), request, op)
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
        if let (TransferState::FloodWait, Some(seconds)) = (status.state, status.wait_seconds) {
            let until = activity::now_ms().saturating_add(i64::from(seconds) * 1000);
            self.set_connection(ConnectionState::Waiting, Some(until));
        }
        self.note(op, activity::transfer_end(&status));
        self.set_status(status);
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
        let pair = pair(
            account,
            &self.inner.search,
            request.from,
            request.to,
            Lookup::Seen,
        )
        .map_err(|e| e.to_string())?;
        let (kinds, messages) = read_ticked(account, pair.from.id, request)?;
        // What an interrupted earlier run (or the user) already put in the destination is not sent again.
        let present = present::read(account, pair.to.id).map_err(|e| e.to_string())?;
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
            skipped: u32_of(plan.skipped_duplicates + plan.skipped_expired + plan.skipped_present),
            bytes_total: plan.bytes,
            started: Instant::now(),
        };
        self.set_status(TransferStatus {
            state: TransferState::Running,
            total: u32_of(plan.entries.len()),
            skipped: ctx.skipped,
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
            policy: Policy::default(),
            save_every: 5,
        };
        self.note(
            op,
            Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Progress,
                "activity.transfer.planned",
            )
            .args([u32_of(plan.entries.len()), ctx.skipped]),
        );
        let delay = self.inner.item_delay;
        let started_at = unix_now();
        let mut failed_seen = 0;
        let mut copy_told = false;
        let (outcome, progress) = transfer::run(
            &job,
            account,
            &mut store,
            &mut ActivitySleeper { app: self, op },
            &self.inner.control,
            &mut |p| {
                self.note_new_failure(p, &mut failed_seen);
                if p.forward_restricted && !copy_told {
                    copy_told = true;
                    self.note(op, activity::copy_instead());
                }
                self.set_status(from_progress(TransferState::Running, p, &ctx));
                std::thread::sleep(delay);
            },
        )?;
        let ended = match outcome {
            Outcome::Finished => "finished",
            Outcome::Interrupted => "stopped",
            Outcome::FloodWait { .. } => "paused",
        };
        let report = Report::build(
            &plan,
            &store.load()?,
            pair.to.id,
            ended,
            started_at,
            unix_now(),
        );
        if let Ok(mut slot) = self.inner.transfer.lock() {
            slot.report = Some(report);
        }
        let mut status = from_progress(
            match outcome {
                Outcome::Finished => TransferState::Finished,
                Outcome::Interrupted => TransferState::Paused,
                Outcome::FloodWait { .. } => TransferState::FloodWait,
            },
            &progress,
            &ctx,
        );
        if let Outcome::FloodWait { seconds } = outcome {
            status.wait_seconds = Some(seconds);
        }
        Ok(status)
    }

    /// The paged run: one page of the source in memory at a time, a cursor in the state file.
    fn execute_paged(
        &self,
        account: &mut dyn Account,
        request: &TransferRequest,
        op: u64,
    ) -> Result<TransferStatus, Box<dyn std::error::Error>> {
        let pair = pair(
            account,
            &self.inner.search,
            request.from,
            request.to,
            Lookup::Seen,
        )
        .map_err(|e| e.to_string())?;
        let limits = limits_of(&request.range).map_err(|e| e.message)?;
        let query = chunk::Query {
            filter: filter_of(&request.kinds),
            since: limits.since,
            until: limits.until,
            text: request.search.clone(),
        };
        let job = chunk::ChunkJob {
            source: &pair.from,
            to: pair.to.id,
            query: &query,
            page_size: request.page_size.map_or(chunk::DEFAULT_PAGE, |n| {
                usize::try_from(n).unwrap_or(usize::MAX)
            }),
            copy_without_label: request.copy_without_label,
            policy: Policy::default(),
            restart: request.restart.unwrap_or(false),
        };
        let mut store = FileStore::new(
            self.inner
                .paths
                .state_file(&self.state_name(request.from, request.to)),
        );
        let ctx = RunContext {
            skipped: 0,
            bytes_total: 0,
            started: Instant::now(),
        };
        self.set_status(TransferStatus {
            state: TransferState::Running,
            ..idle()
        });
        let delay = self.inner.item_delay;
        let mut failed_seen = 0;
        let mut copy_told = false;
        let (outcome, progress, _stats) = chunk::run(
            &job,
            account,
            &mut store,
            &mut ActivitySleeper { app: self, op },
            &self.inner.control,
            &mut |p| {
                self.note_new_failure(p, &mut failed_seen);
                if p.forward_restricted && !copy_told {
                    copy_told = true;
                    self.note(op, activity::copy_instead());
                }
                self.set_status(from_progress(TransferState::Running, p, &ctx));
                std::thread::sleep(delay);
            },
        )
        .map_err(|e| e.to_string())?;
        let mut status = from_progress(
            match outcome {
                Outcome::Finished => TransferState::Finished,
                Outcome::Interrupted => TransferState::Paused,
                Outcome::FloodWait { .. } => TransferState::FloodWait,
            },
            &progress,
            &ctx,
        );
        if let Outcome::FloodWait { seconds } = outcome {
            status.wait_seconds = Some(seconds);
        }
        Ok(status)
    }

    /// The messages the last finished transfer moved that are still in the source chat, and the request behind them.
    fn deletable(
        &self,
        account: &mut dyn Account,
    ) -> Result<(TransferRequest, String, Vec<tgferry_core::model::MessageId>), ApiError> {
        let request = {
            let slot = lock(&self.inner.transfer)?;
            if slot.status.state != TransferState::Finished {
                return Err(ApiError::new(
                    ErrorCode::NotFinished,
                    "deleting needs a finished transfer",
                ));
            }
            slot.request.clone().ok_or_else(|| {
                ApiError::new(ErrorCode::NotFinished, "deleting needs a finished transfer")
            })?
        };
        let chat = find(account, &self.inner.search, request.from, Role::Source)?;
        let history = account.messages(chat.id).map_err(|e| telegram(&e))?;
        let state = FileStore::new(
            self.inner
                .paths
                .state_file(&self.state_name(request.from, request.to)),
        )
        .load()
        .map_err(|e| files(&e))?;
        let ids = cleanup::deletable(chat.id, &history, &filter_of(&request.kinds), &state);
        Ok((request, chat.title, ids))
    }

    /// How many moved messages deleting would remove from the source chat. Changes nothing.
    pub fn delete_preview(&self) -> Result<DeleteInfo, ApiError> {
        self.with_account(|a| {
            let (_, title, ids) = self.deletable(a)?;
            Ok(DeleteInfo {
                title,
                count: u32_of(ids.len()),
            })
        })
    }

    /// Delete the moved messages from the source chat for good. The caller passes the count it showed: when the number
    /// is not the same now, nothing is deleted.
    pub fn delete_run(&self, input: &DeleteRequest) -> Result<DeleteResult, ApiError> {
        self.with_account(|a| {
            let (request, _, ids) = self.deletable(a)?;
            if u32_of(ids.len()) != input.confirm_count {
                return Err(ApiError::new(
                    ErrorCode::ConfirmMismatch,
                    format!(
                        "{} messages would be deleted, not {}",
                        ids.len(),
                        input.confirm_count
                    ),
                ));
            }
            let report = cleanup::delete_moved(a, request.from, &ids);
            lock(&self.inner.search)?.refresh();
            lock(&self.inner.histories)?.forget(request.from);
            tracing::info!(
                requested = report.requested,
                deleted = report.deleted,
                "moved messages deleted from the source chat"
            );
            Ok(DeleteResult {
                requested: u32_of(report.requested),
                deleted: u32_of(report.deleted),
                failed: u32_of(report.failed()),
                message: report.error,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(done: usize, total: usize, run_items: usize, bytes_run: u64) -> Progress {
        Progress {
            total,
            done,
            forwarded: run_items,
            bytes_done: bytes_run,
            bytes_run,
            ..Progress::default()
        }
    }

    #[test]
    fn no_speed_before_the_first_item_or_half_a_second() {
        let p = progress(0, 10, 0, 0);
        assert_eq!(estimate(Duration::from_secs(5), &p, 1000), (0, None));
        let q = progress(1, 10, 1, 100);
        assert_eq!(estimate(Duration::from_millis(100), &q, 1000), (0, None));
    }

    #[test]
    fn the_eta_follows_the_bytes_when_the_plan_has_some() {
        // 100 bytes in 2 s: 50 B/s; 900 bytes left: 18 s.
        let p = progress(1, 10, 1, 100);
        assert_eq!(estimate(Duration::from_secs(2), &p, 1000), (50, Some(18)));
    }

    #[test]
    fn the_eta_follows_the_items_for_a_plan_of_text() {
        // 2 items in 4 s: 0.5 items/s; 8 left: 16 s.
        let p = progress(2, 10, 2, 0);
        assert_eq!(estimate(Duration::from_secs(4), &p, 0), (0, Some(16)));
    }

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
