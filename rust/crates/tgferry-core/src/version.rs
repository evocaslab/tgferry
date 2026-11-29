//! The one version of the app: `version` in `rust/Cargo.toml` (the workspace version), plus the commit and the build
//! date stamped by `build.rs`. The About line, the CLI `--version` and the error details all use [`line`].

use std::sync::OnceLock;

/// The workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The short git commit of the build, or "unknown" (no `.git`, no `TGFERRY_COMMIT`).
pub const COMMIT: &str = env!("TGFERRY_BUILD_COMMIT");
/// The UTC build date, `YYYY-MM-DD`.
pub const BUILD_DATE: &str = env!("TGFERRY_BUILD_DATE_STAMP");

/// `0.1.0 (abc1234, 2026-11-21)`.
#[must_use]
pub fn format_line(version: &str, commit: &str, date: &str) -> String {
    format!("{version} ({commit}, {date})")
}

/// The line of this build, computed once.
#[must_use]
pub fn line() -> &'static str {
    static LINE: OnceLock<String> = OnceLock::new();
    LINE.get_or_init(|| format_line(VERSION, COMMIT, BUILD_DATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_has_version_commit_and_date() {
        assert_eq!(
            format_line("0.1.0", "abc1234", "2026-11-21"),
            "0.1.0 (abc1234, 2026-11-21)"
        );
        assert_eq!(
            format_line("0.1.0", "unknown", "2026-11-21"),
            "0.1.0 (unknown, 2026-11-21)"
        );
    }

    #[test]
    fn build_stamp_is_filled_in() {
        assert_ne!(COMMIT, "");
        let parts: Vec<&str> = BUILD_DATE.split('-').collect();
        assert_eq!(parts.len(), 3, "date is YYYY-MM-DD: {BUILD_DATE}");
        assert_eq!(parts.first().map(|y| y.len()), Some(4));
        assert!(line().starts_with(VERSION));
    }
}
