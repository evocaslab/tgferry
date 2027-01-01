//! What the app does, as events the UI can show: connecting, login steps, chat lists, previews, the transfer with its
//! retries and failed items, deletions. Kept in memory (the last [`KEEP`] events); the UI polls them with the
//! `activity` command and shows the newest open one in the status bar and all of them in the activity panel.
//!
//! Every event carries a text key of `assets/i18n` and its arguments, never a secret or message text: ids, counts
//! and seconds only. The log file (`tracing`) keeps its own lines.

use std::collections::{BTreeMap, VecDeque};

use tgferry_core::backoff::{RetryNotice, RetryReason};

use crate::dto::{
    ActivityEvent, ActivityKind, ActivityPage, ActivityPhase, ApiError, ConnectionState,
    CountState, CountStatus, ErrorCode, LoginState, TransferState, TransferStatus,
};

/// Events kept in memory.
pub const KEEP: usize = 500;

/// Every text key an event may carry; a test checks both languages have them.
pub const TEXT_KEYS: &[&str] = &[
    "activity.connect",
    "activity.connect.ok",
    "activity.connect.demo",
    "activity.login.code_request",
    "activity.login.code_sent",
    "activity.login.code_check",
    "activity.login.password_check",
    "activity.login.checked",
    "activity.login.done",
    "activity.login.password_needed",
    "activity.logout",
    "activity.logout.ok",
    "activity.logout.local_only",
    "activity.session.saved",
    "activity.session.not_kept",
    "activity.session.removed",
    "activity.session.forgotten",
    "activity.session.queued",
    "activity.session.free",
    "activity.chats.fetch",
    "activity.chats.ok",
    "activity.overview.fetch",
    "activity.overview.ok",
    "activity.preview.fetch",
    "activity.preview.ok",
    "activity.preview.cancel",
    "activity.preview.cancel_asked",
    "activity.preview.continued",
    "activity.plan.fetch",
    "activity.plan.ok",
    "activity.count.start",
    "activity.count.started",
    "activity.count.run",
    "activity.count.done",
    "activity.count.cancel",
    "activity.count.cancel_asked",
    "activity.count.cancelled",
    "activity.count.failed",
    "activity.report.save",
    "activity.report.saved",
    "activity.transfer.starting",
    "activity.transfer.started",
    "activity.transfer.run",
    "activity.transfer.planned",
    "activity.transfer.reading",
    "activity.transfer.progress",
    "activity.transfer.finished",
    "activity.transfer.paused",
    "activity.transfer.flood_paused",
    "activity.transfer.waiting",
    "activity.transfer.cancel_request",
    "activity.transfer.cancel_asked",
    "activity.transfer.cancelled",
    "activity.wait.over",
    "activity.wait.cancelled",
    "activity.wait.restored",
    "activity.wait.unreadable",
    "activity.wait.newer",
    "activity.transfer.pause_request",
    "activity.transfer.pause_asked",
    "activity.transfer.reset",
    "activity.transfer.reset_ok",
    "activity.transfer.failed",
    "activity.transfer.copy_instead",
    "activity.item.failed",
    "activity.retry.flood",
    "activity.wait.count",
    "activity.wait.risk",
    "activity.wait.resume",
    "activity.retry.temporary",
    "activity.delete.cancel",
    "activity.delete.cancel_asked",
    "activity.delete.count",
    "activity.delete.counted",
    "activity.delete.run",
    "activity.delete.ok",
    "activity.credentials.save",
    "activity.settings.save",
    "activity.settings.stay_on",
    "activity.settings.stay_off",
    "activity.saved",
    "activity.panic",
    "activity.failed",
];

/// One event to record; `seq`, `op` and the time are added by the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What it is about.
    pub kind: ActivityKind,
    /// Where it stands.
    pub phase: ActivityPhase,
    /// Text key (one of [`TEXT_KEYS`]).
    pub text: &'static str,
    /// Values of the text.
    pub args: Vec<String>,
    /// Technical detail.
    pub detail: Option<String>,
    /// Error code.
    pub code: Option<ErrorCode>,
}

impl Note {
    /// A note without arguments or detail.
    #[must_use]
    pub const fn new(kind: ActivityKind, phase: ActivityPhase, text: &'static str) -> Self {
        Self {
            kind,
            phase,
            text,
            args: Vec::new(),
            detail: None,
            code: None,
        }
    }

    /// The same note with these text values.
    #[must_use]
    pub fn args<I: IntoIterator<Item = T>, T: ToString>(mut self, args: I) -> Self {
        self.args = args.into_iter().map(|a| a.to_string()).collect();
        self
    }

    /// The failure of an operation: the plain line is the error code's text (`error.<code>`), the detail its message.
    #[must_use]
    pub fn failed(kind: ActivityKind, e: &ApiError) -> Self {
        Self {
            kind,
            phase: ActivityPhase::Error,
            text: "activity.failed",
            args: vec![code_name(e.code)],
            detail: Some(e.message.clone()),
            code: Some(e.code),
        }
    }
}

/// How a command shows up in the activity: its kind, the line while it runs, and the line when it worked.
#[derive(Debug, Clone, Copy)]
pub struct CommandNotes {
    /// What it is about.
    pub kind: ActivityKind,
    /// Text while it runs.
    pub start: &'static str,
    /// Text (and values) when it worked.
    pub ok: OkText,
}

/// The line of a command that worked.
#[derive(Debug, Clone, Copy)]
pub enum OkText {
    /// Always this text.
    Plain(&'static str),
    /// Text and values read from the command's result.
    From(fn(&serde_json::Value) -> (&'static str, Vec<String>)),
}

impl CommandNotes {
    /// The start note.
    #[must_use]
    pub const fn start_note(&self) -> Note {
        Note::new(self.kind, ActivityPhase::Start, self.start)
    }

    /// The note of a result: `ok` with the values read from it, or the failure.
    #[must_use]
    pub fn end_note(&self, result: &Result<serde_json::Value, ApiError>) -> Note {
        match result {
            Ok(v) => {
                let (text, args) = match self.ok {
                    OkText::Plain(text) => (text, Vec::new()),
                    OkText::From(read) => read(v),
                };
                Note {
                    args,
                    ..Note::new(self.kind, ActivityPhase::Ok, text)
                }
            }
            Err(e) if self.start == "activity.logout" => logout_error(e),
            Err(e) => Note::failed(self.kind, e),
        }
    }
}

/// Logout removes the local session even when Telegram cannot be reached; only a busy transfer or a file error leaves
/// it intact.
fn logout_error(e: &ApiError) -> Note {
    if matches!(e.code, ErrorCode::Telegram | ErrorCode::FloodWait) {
        let mut note = Note::new(
            ActivityKind::Login,
            ActivityPhase::Error,
            "activity.logout.local_only",
        );
        note.detail = Some(e.message.clone());
        note.code = Some(e.code);
        note
    } else {
        Note::failed(ActivityKind::Login, e)
    }
}

/// A number field of a result, as text ("0" when absent).
fn num(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
        .to_string()
}

/// After a code or password: where the login stands now.
fn login_step(v: &serde_json::Value) -> (&'static str, Vec<String>) {
    match v.get("state").and_then(serde_json::Value::as_str) {
        Some("logged_in") => ("activity.login.done", Vec::new()),
        Some("password_needed") => ("activity.login.password_needed", Vec::new()),
        _ => ("activity.login.checked", Vec::new()),
    }
}

/// After the settings are saved: what "stay logged in" now means for the saved session.
fn stay_choice(v: &serde_json::Value) -> (&'static str, Vec<String>) {
    let text = if v.get("stay_logged_in").and_then(serde_json::Value::as_bool) == Some(false) {
        "activity.settings.stay_off"
    } else {
        "activity.settings.stay_on"
    };
    (text, Vec::new())
}

/// The activity lines of a command; `None` for the reads the UI polls or loads at start (they are not news).
#[must_use]
pub fn for_command(name: &str) -> Option<CommandNotes> {
    use ActivityKind as K;
    use OkText::{From, Plain};
    let (kind, start, ok) = match name {
        "credentials_save" => (
            K::Settings,
            "activity.credentials.save",
            Plain("activity.saved"),
        ),
        "settings_save" => (K::Settings, "activity.settings.save", From(stay_choice)),
        "login_phone" => (
            K::Login,
            "activity.login.code_request",
            Plain("activity.login.code_sent"),
        ),
        "login_code" => (K::Login, "activity.login.code_check", From(login_step)),
        "login_password" => (K::Login, "activity.login.password_check", From(login_step)),
        "logout" => (K::Login, "activity.logout", Plain("activity.logout.ok")),
        "chat_search" => (
            K::Chats,
            "activity.chats.fetch",
            From(|v| {
                let n = v
                    .get("chats")
                    .and_then(serde_json::Value::as_array)
                    .map_or(0, Vec::len);
                ("activity.chats.ok", vec![n.to_string()])
            }),
        ),
        "chat_overview" => (
            K::Preview,
            "activity.overview.fetch",
            From(|v| ("activity.overview.ok", vec![num(v, "total")])),
        ),
        "preview" => (
            K::Preview,
            "activity.preview.fetch",
            From(|v| ("activity.preview.ok", vec![num(v, "selected")])),
        ),
        "preview_cancel" => (
            K::Preview,
            "activity.preview.cancel",
            Plain("activity.preview.cancel_asked"),
        ),
        "plan_list" => (
            K::Preview,
            "activity.plan.fetch",
            From(|v| ("activity.plan.ok", vec![num(v, "units")])),
        ),
        "count_start" => (
            K::Preview,
            "activity.count.start",
            Plain("activity.count.started"),
        ),
        "count_cancel" => (
            K::Preview,
            "activity.count.cancel",
            Plain("activity.count.cancel_asked"),
        ),
        "report_save" => (
            K::Report,
            "activity.report.save",
            Plain("activity.report.saved"),
        ),
        "transfer_start" | "transfer_resume" => (
            K::Transfer,
            "activity.transfer.starting",
            Plain("activity.transfer.started"),
        ),
        "transfer_pause" => (
            K::Transfer,
            "activity.transfer.pause_request",
            Plain("activity.transfer.pause_asked"),
        ),
        "transfer_cancel" => (
            K::Transfer,
            "activity.transfer.cancel_request",
            Plain("activity.transfer.cancel_asked"),
        ),
        "transfer_reset" => (
            K::Transfer,
            "activity.transfer.reset",
            Plain("activity.transfer.reset_ok"),
        ),
        _ => return delete_command(name),
    };
    Some(CommandNotes { kind, start, ok })
}

/// [`for_command`] of the commands that delete the moved messages.
fn delete_command(name: &str) -> Option<CommandNotes> {
    use OkText::{From, Plain};
    let (start, ok) = match name {
        "delete_preview" => (
            "activity.delete.count",
            From(|v| ("activity.delete.counted", vec![num(v, "count")])),
        ),
        "delete_run" => (
            "activity.delete.run",
            From(|v| {
                (
                    "activity.delete.ok",
                    vec![num(v, "deleted"), num(v, "requested")],
                )
            }),
        ),
        "delete_cancel" => (
            "activity.delete.cancel",
            Plain("activity.delete.cancel_asked"),
        ),
        _ => return None,
    };
    let kind = ActivityKind::Delete;
    Some(CommandNotes { kind, start, ok })
}

/// The last line of a background count ("Count all"), from its end state.
#[must_use]
pub fn count_end(status: &CountStatus) -> Note {
    use ActivityKind::Preview;
    match status.state {
        CountState::Complete => {
            Note::new(Preview, ActivityPhase::Ok, "activity.count.done").args([status.read])
        }
        CountState::Failed => Note {
            detail: status.message.clone(),
            ..Note::new(Preview, ActivityPhase::Error, "activity.count.failed")
        },
        CountState::Cancelled | CountState::Idle | CountState::Running => {
            Note::new(Preview, ActivityPhase::Cancel, "activity.count.cancelled")
                .args([status.read])
        }
    }
}

/// The last line of a transfer run, from its end state.
#[must_use]
pub fn transfer_end(status: &TransferStatus) -> Note {
    use ActivityKind::Transfer;
    match status.state {
        TransferState::Finished => {
            Note::new(Transfer, ActivityPhase::Ok, "activity.transfer.finished")
                .args([status.done, status.failed])
        }
        TransferState::FloodWait => {
            let seconds = status.wait_seconds.unwrap_or(0);
            Note {
                detail: Some(format!("FLOOD_WAIT: {seconds} s")),
                code: Some(ErrorCode::FloodWait),
                ..Note::new(
                    Transfer,
                    ActivityPhase::Error,
                    "activity.transfer.flood_paused",
                )
                .args([seconds])
            }
        }
        TransferState::Failed => Note {
            detail: status.message.clone(),
            ..Note::new(Transfer, ActivityPhase::Error, "activity.transfer.failed")
        },
        TransferState::Waiting => {
            Note::new(Transfer, ActivityPhase::Retry, "activity.transfer.waiting")
                .args([status.wait_seconds.unwrap_or(0)])
        }
        TransferState::Paused | TransferState::Idle | TransferState::Running => {
            Note::new(Transfer, ActivityPhase::Cancel, "activity.transfer.paused")
                .args([status.done, status.total])
        }
    }
}

/// A message (or album) of a transfer that failed for good: its id and the short reason, no text.
#[must_use]
pub fn item_failed(message: i32, reason: &str) -> Note {
    Note {
        detail: Some(format!("message {message}: {reason}")),
        ..Note::new(
            ActivityKind::Item,
            ActivityPhase::Error,
            "activity.item.failed",
        )
        .args([message])
    }
}

/// The source chat refused a forward: the transfer copies (download and send) from now on.
#[must_use]
pub const fn copy_instead() -> Note {
    Note::new(
        ActivityKind::Transfer,
        ActivityPhase::Progress,
        "activity.transfer.copy_instead",
    )
}

/// After a login: whether the session stays saved on this computer (`kept`) or goes at the next start.
#[must_use]
pub const fn session_after_login(kept: bool) -> Note {
    let text = if kept {
        "activity.session.saved"
    } else {
        "activity.session.not_kept"
    };
    Note::new(ActivityKind::Login, ActivityPhase::Ok, text)
}

/// A panic caught by the hook: a plain line, and where it happened as the detail (never the panic's message, which
/// may hold data).
#[must_use]
pub fn panic_note(location: Option<String>) -> Note {
    Note {
        detail: location,
        code: Some(ErrorCode::Internal),
        ..Note::new(ActivityKind::App, ActivityPhase::Error, "activity.panic")
    }
}

/// The line of a wait of the retry loop.
#[must_use]
pub fn retry_note(notice: &RetryNotice) -> Note {
    let attempt = notice.attempt.to_string();
    let max = notice.max_attempts.to_string();
    match notice.reason {
        RetryReason::FloodWait { seconds } => Note {
            detail: Some(format!(
                "FLOOD_WAIT: {seconds} s, attempt {attempt} of {max}"
            )),
            code: Some(ErrorCode::FloodWait),
            ..Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Retry,
                "activity.retry.flood",
            )
            .args([notice.wait.as_secs().to_string(), attempt, max])
        },
        RetryReason::Temporary => Note {
            detail: Some(format!("temporary failure, attempt {attempt} of {max}")),
            ..Note::new(
                ActivityKind::Transfer,
                ActivityPhase::Retry,
                "activity.retry.temporary",
            )
            .args([notice.wait.as_secs().to_string(), attempt, max])
        },
    }
}

/// The snake-case name of a code, as the UI's `error.<code>` keys use it.
fn code_name(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The events and the state of the link.
#[derive(Debug)]
pub struct ActivityLog {
    events: VecDeque<ActivityEvent>,
    last_seq: u64,
    last_op: u64,
    /// The last event of each open operation.
    open: BTreeMap<u64, ActivityEvent>,
    connection: ConnectionState,
    wait_until_ms: Option<i64>,
}

impl Default for ActivityLog {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityLog {
    /// An empty log, not connected.
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: VecDeque::new(),
            last_seq: 0,
            last_op: 0,
            open: BTreeMap::new(),
            connection: ConnectionState::NotConnected,
            wait_until_ms: None,
        }
    }

    /// A new operation id.
    pub fn new_op(&mut self) -> u64 {
        self.last_op += 1;
        self.last_op
    }

    /// Record `note` as part of operation `op` at `now_ms`. An `ok`, `error` or `cancel` ends the operation.
    pub fn record(&mut self, op: u64, note: Note, now_ms: i64) -> ActivityEvent {
        self.last_seq += 1;
        let event = ActivityEvent {
            seq: self.last_seq,
            op,
            time_ms: now_ms,
            kind: note.kind,
            phase: note.phase,
            text: note.text.to_owned(),
            args: note.args,
            detail: note.detail,
            code: note.code,
        };
        // One transfer exists at a time: what a newer operation says of it ends an older wait (it went on, was
        // paused or was given up).
        if event.kind == ActivityKind::Transfer {
            self.open.retain(|&other, e| {
                other == op || e.kind != ActivityKind::Transfer || e.phase != ActivityPhase::Retry
            });
        }
        match event.phase {
            ActivityPhase::Start | ActivityPhase::Progress | ActivityPhase::Retry => {
                self.open.insert(op, event.clone());
            }
            ActivityPhase::Ok | ActivityPhase::Error | ActivityPhase::Cancel => {
                self.open.remove(&op);
            }
        }
        self.events.push_back(event.clone());
        while self.events.len() > KEEP {
            self.events.pop_front();
        }
        event
    }

    /// A one-event operation (a failed item): a new op, recorded at once.
    pub fn single(&mut self, note: Note, now_ms: i64) -> ActivityEvent {
        let op = self.new_op();
        self.record(op, note, now_ms)
    }

    /// Set the link state. `wait_until_ms` only counts for [`ConnectionState::Waiting`].
    pub fn set_connection(&mut self, state: ConnectionState, wait_until_ms: Option<i64>) {
        self.connection = state;
        self.wait_until_ms = if state == ConnectionState::Waiting {
            wait_until_ms
        } else {
            None
        };
    }

    /// The link state at `now_ms`: a wait that is over is connected again.
    #[must_use]
    pub fn connection(&self, now_ms: i64) -> (ConnectionState, Option<i64>) {
        match (self.connection, self.wait_until_ms) {
            (ConnectionState::Waiting, Some(until)) if until <= now_ms => {
                (ConnectionState::Connected, None)
            }
            (state, until) => (state, until),
        }
    }

    /// The last event of the newest open operation.
    #[must_use]
    pub fn current(&self) -> Option<ActivityEvent> {
        self.open.values().max_by_key(|e| e.seq).cloned()
    }

    /// The events after `since`, the `next` to ask with, and whether some after `since` are gone.
    #[must_use]
    pub fn after(&self, since: u64) -> (Vec<ActivityEvent>, u64, bool) {
        let events: Vec<ActivityEvent> = self
            .events
            .iter()
            .filter(|e| e.seq > since)
            .cloned()
            .collect();
        let first_kept = self.events.front().map_or(self.last_seq + 1, |e| e.seq);
        let dropped = since + 1 < first_kept && since < self.last_seq;
        (events, self.last_seq, dropped)
    }

    /// One page for the UI.
    #[must_use]
    pub fn page(&self, since: u64, login: LoginState, now_ms: i64) -> ActivityPage {
        let (events, next, dropped) = self.after(since);
        let (connection, wait_until_ms) = self.connection(now_ms);
        ActivityPage {
            events,
            next,
            dropped,
            connection,
            wait_until_ms,
            login,
            current: self.current(),
        }
    }
}

/// Unix time in milliseconds.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
#[path = "activity_test.rs"]
mod tests;
