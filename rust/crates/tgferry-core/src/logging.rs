//! One logging setup for the CLI and the app: daily files `tgferry.log.<date>`, the last 7 kept, level `info`
//! (override with `TGFERRY_LOG`). Never log phone numbers, codes, passwords, api keys or message text: ids and
//! counts only.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::EnvFilter;

/// Start logging into `logs_dir`. Keep the returned guard alive for the whole `main` (it flushes on drop).
/// Returns `None` when the folder cannot be written; the caller then logs to stderr only and says so once.
#[must_use]
pub fn init_logging(logs_dir: &Path) -> Option<WorkerGuard> {
    let appender = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("tgferry.log")
        .max_log_files(7)
        .build(logs_dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("TGFERRY_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init()
        .ok()?;
    install_panic_hook();
    Some(guard)
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "panic");
        previous(info);
    }));
}
