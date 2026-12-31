//! Desktop shell. One Tauri command, `call(name, args)`, runs a row of `tgferry_app::commands::COMMANDS`; the
//! names and types come from the generated `app/ui/src/api/generated/commands.ts`, so the UI and this file cannot
//! drift apart. `--demo` (or `TGFERRY_DEMO=1`) swaps Telegram for a fake account.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::Value;
use tauri::State;
use tauri_plugin_notification::NotificationExt;
use tgferry_app::App;
use tgferry_app::commands::dispatch;
use tgferry_app::dto::ApiError;
use tgferry_core::logging::init_logging;
use tgferry_core::paths::AppPaths;

/// The one entry point of the UI. Blocking work (a login call) runs off the window thread.
#[tauri::command]
async fn call(app: State<'_, App>, name: String, args: Option<Value>) -> Result<Value, ApiError> {
    let app = App::clone(&app);
    tauri::async_runtime::spawn_blocking(move || dispatch(&app, &name, args.unwrap_or(Value::Null)))
        .await
        .map_err(|e| ApiError::new(tgferry_app::dto::ErrorCode::Internal, e.to_string()))?
}

fn main() {
    let demo = std::env::args().any(|a| a == "--demo")
        || std::env::var_os("TGFERRY_DEMO").is_some_and(|v| v != "0");
    let Some(paths) = AppPaths::resolve() else {
        std::process::exit(2);
    };
    let _ = paths.ensure();
    let _guard = init_logging(&paths.logs);
    let app = App::new(paths, demo);
    app.install_panic_note();
    let notified = App::clone(&app);
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .setup(move |shell| {
            let handle = shell.handle().clone();
            notified.set_notifier(move |title, body| {
                // A desktop without a notification service refuses: the window still shows it all.
                let _ = handle
                    .notification()
                    .builder()
                    .title(title)
                    .body(body)
                    .show();
            });
            Ok(())
        })
        .manage(app)
        .invoke_handler(tauri::generate_handler![call])
        .run(tauri::generate_context!());
    if result.is_err() {
        std::process::exit(1);
    }
}
