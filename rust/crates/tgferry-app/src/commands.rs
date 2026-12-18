//! The one command table between the Vue UI and the Tauri shell. A new API function is a new row here.
//!
//! The shell registers a single Tauri command, `call`, that looks the name up in [`COMMANDS`]; `bindings.rs` writes
//! the table (names and argument and result types) to `app/ui/src/api/generated/commands.ts`, which `transport.ts`
//! reads. Names, types and handlers therefore cannot drift apart.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::app::App;
use crate::dto::{ApiError, ErrorCode, LangArg, MarkdownPage, TextTable};
use crate::{activity, guide, texts};

/// One API function.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    /// Command name: the Tauri argument and the key of `COMMANDS` in TypeScript.
    pub name: &'static str,
    /// TypeScript type of the arguments (`void` for none).
    pub args: &'static str,
    /// TypeScript type of the result (`T[]` for a list).
    pub returns: &'static str,
    /// The function.
    pub handler: fn(&App, Value) -> Result<Value, ApiError>,
}

fn to_json<R: Serialize>(r: R) -> Result<Value, ApiError> {
    serde_json::to_value(r).map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
}

fn args<A: DeserializeOwned>(v: Value) -> Result<A, ApiError> {
    serde_json::from_value(v).map_err(|e| ApiError::new(ErrorCode::Invalid, e.to_string()))
}

macro_rules! cmd {
    ($name:literal, $args:literal, $ret:literal, |$app:ident, $v:ident| $body:expr) => {
        Command {
            name: $name,
            args: $args,
            returns: $ret,
            handler: |$app, $v| $body,
        }
    };
}

/// Every API function.
pub const COMMANDS: &[Command] = &[
    cmd!("about", "void", "AboutInfo", |app, _v| to_json(app.about())),
    cmd!("texts", "LangArg", "TextTable", |_app, v| {
        let a: LangArg = args(v)?;
        to_json(TextTable {
            entries: texts::table(a.lang),
        })
    }),
    cmd!("guide", "LangArg", "MarkdownPage", |_app, v| {
        let a: LangArg = args(v)?;
        to_json(MarkdownPage {
            markdown: guide::markdown(a.lang).to_owned(),
        })
    }),
    cmd!("credentials", "void", "CredentialsInfo", |app, _v| to_json(
        app.credentials()?
    )),
    cmd!(
        "credentials_save",
        "CredentialsSave",
        "CredentialsInfo",
        |app, v| { to_json(app.credentials_save(&args(v)?)?) }
    ),
    cmd!("account", "void", "AccountStatus", |app, _v| to_json(
        app.account()?
    )),
    cmd!("login_phone", "LoginPhone", "AccountStatus", |app, v| {
        to_json(app.login_phone(&args(v)?)?)
    }),
    cmd!("login_code", "LoginSecret", "AccountStatus", |app, v| {
        to_json(app.login_code(&args(v)?)?)
    }),
    cmd!(
        "login_password",
        "LoginSecret",
        "AccountStatus",
        |app, v| { to_json(app.login_password(&args(v)?)?) }
    ),
    cmd!("logout", "void", "AccountStatus", |app, _v| to_json(
        app.logout()?
    )),
    cmd!("settings", "void", "SettingsInfo", |app, _v| to_json(
        app.settings()?
    )),
    cmd!("settings_save", "SettingsInfo", "SettingsInfo", |app, v| {
        to_json(app.settings_save(&args(v)?)?)
    }),
    cmd!("chat_search", "ChatQuery", "ChatSearchResult", |app, v| {
        to_json(app.chat_search(&args(v)?)?)
    }),
    cmd!("delete_preview", "void", "DeleteInfo", |app, _v| {
        to_json(app.delete_preview()?)
    }),
    cmd!("delete_run", "DeleteRequest", "DeleteResult", |app, v| {
        to_json(app.delete_run(&args(v)?)?)
    }),
    cmd!(
        "chat_overview",
        "ChatOverviewRequest",
        "ChatOverview",
        |app, v| { to_json(app.chat_overview(&args(v)?)?) }
    ),
    cmd!("preview", "PreviewRequest", "PreviewInfo", |app, v| {
        to_json(app.preview(&args(v)?)?)
    }),
    cmd!("preview_wait", "void", "PreviewWait", |app, _v| {
        to_json(app.preview_wait()?)
    }),
    cmd!("preview_cancel", "void", "PreviewWait", |app, _v| {
        to_json(app.preview_cancel()?)
    }),
    cmd!("plan_list", "PreviewRequest", "PlanList", |app, v| {
        to_json(app.plan_list(&args(v)?)?)
    }),
    cmd!(
        "saved_position",
        "PositionRequest",
        "SavedPosition",
        |app, v| { to_json(app.saved_position(&args(v)?)?) }
    ),
    cmd!("count_start", "CountRequest", "CountStatus", |app, v| {
        to_json(app.count_start(&args(v)?)?)
    }),
    cmd!("delete_status", "void", "DeleteStatus", |app, _v| {
        to_json(app.delete_status()?)
    }),
    cmd!("delete_cancel", "void", "DeleteStatus", |app, _v| {
        to_json(app.delete_cancel()?)
    }),
    cmd!("count_status", "void", "CountStatus", |app, _v| {
        to_json(app.count_status()?)
    }),
    cmd!("count_cancel", "void", "CountStatus", |app, _v| {
        to_json(app.count_cancel()?)
    }),
    cmd!(
        "report_save",
        "ReportSaveRequest",
        "ReportSaved",
        |app, v| { to_json(app.report_save(&args(v)?)?) }
    ),
    cmd!(
        "transfer_start",
        "TransferRequest",
        "TransferStatus",
        |app, v| { to_json(app.transfer_start(&args(v)?)?) }
    ),
    cmd!("transfer_pause", "void", "TransferStatus", |app, _v| {
        to_json(app.transfer_pause()?)
    }),
    cmd!("transfer_resume", "void", "TransferStatus", |app, _v| {
        to_json(app.transfer_resume()?)
    }),
    cmd!("transfer_cancel", "void", "TransferStatus", |app, _v| {
        to_json(app.transfer_cancel()?)
    }),
    cmd!("transfer_reset", "void", "TransferStatus", |app, _v| {
        to_json(app.transfer_reset()?)
    }),
    cmd!("transfer_status", "void", "TransferStatus", |app, _v| {
        to_json(app.transfer_status()?)
    }),
    cmd!("activity", "ActivitySince", "ActivityPage", |app, v| {
        to_json(app.activity(args(v)?)?)
    }),
];

/// Run the command `name` (what the Tauri `call` command does). A command the user starts is recorded in the
/// activity: its start, then that it worked or why not ([`activity::for_command`]).
pub fn dispatch(app: &App, name: &str, arguments: Value) -> Result<Value, ApiError> {
    let command = COMMANDS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| ApiError::new(ErrorCode::UnknownCommand, name))?;
    let Some(notes) = activity::for_command(name) else {
        return (command.handler)(app, arguments);
    };
    let op = app.begin(notes.start_note());
    let result = (command.handler)(app, arguments);
    app.note(op, notes.end_note(&result));
    result
}

#[cfg(test)]
#[path = "commands_test.rs"]
mod tests;
