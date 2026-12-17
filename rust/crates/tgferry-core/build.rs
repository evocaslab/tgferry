//! Build script: stamps the git commit and the build date into the crate (`version` module).
//!
//! Commit: `TGFERRY_COMMIT` if set (the Docker build passes it, there is no `.git` in its context), else
//! `git rev-parse --short HEAD`, else "unknown". Date (UTC, `YYYY-MM-DD`): `TGFERRY_BUILD_DATE`, else
//! `SOURCE_DATE_EPOCH`, else now.
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The civil date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn date_of_epoch(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn git_commit() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.trim().to_owned()).filter(|v| !v.is_empty())
}

/// The commit of a crate taken from crates.io: `cargo package` records it in `.cargo_vcs_info.json`. Read before git,
/// which in the registry folder would answer for whatever repository happens to surround it.
fn packaged_commit() -> Option<String> {
    let dir = std::env::var("CARGO_MANIFEST_DIR").ok()?;
    let text = std::fs::read_to_string(Path::new(&dir).join(".cargo_vcs_info.json")).ok()?;
    let value = text.split_once("\"sha1\"")?.1.split('"').nth(1)?;
    Some(value.chars().take(7).collect()).filter(|v: &String| !v.is_empty())
}

fn main() {
    let commit = env_nonempty("TGFERRY_COMMIT")
        .or_else(packaged_commit)
        .or_else(git_commit)
        .unwrap_or_else(|| "unknown".to_owned());
    let date = env_nonempty("TGFERRY_BUILD_DATE").unwrap_or_else(|| {
        let secs = env_nonempty("SOURCE_DATE_EPOCH")
            .and_then(|v| v.parse::<i64>().ok())
            .or_else(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .and_then(|d| i64::try_from(d.as_secs()).ok())
            })
            .unwrap_or(0);
        date_of_epoch(secs)
    });
    println!("cargo:rustc-env=TGFERRY_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=TGFERRY_BUILD_DATE_STAMP={date}");
    println!("cargo:rerun-if-env-changed=TGFERRY_COMMIT");
    println!("cargo:rerun-if-env-changed=TGFERRY_BUILD_DATE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    // Only when it exists: a missing path would rerun the script on every build (the Docker context has no .git).
    for head in ["../../../.git/HEAD", "../../../.git/refs/heads"] {
        if Path::new(head).exists() {
            println!("cargo:rerun-if-changed={head}");
        }
    }
}
