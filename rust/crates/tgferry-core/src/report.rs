//! The plan listing (`--dry-run --list`) and the final report file (`--report`, JSON or CSV).
//!
//! Only ids, counts, sizes, kinds, times and the short failure reason go in: never a caption, a name, a phone number
//! or a secret.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::model::{ChatId, MessageId};
use crate::plan::{CopyPlan, PlanEntry};
use crate::resume::State;

/// The report file format, chosen by the file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    /// `.json`: one pretty JSON object.
    Json,
    /// `.csv`: `section,message_id,album_first_id,detail` rows.
    Csv,
}

/// The report path is not usable.
#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    /// Not `.json` or `.csv`.
    #[error("the report file must end in .json or .csv: {0}")]
    BadExtension(PathBuf),
    /// Disk error.
    #[error("{path}: {source}")]
    Io {
        /// File involved.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// JSON serialisation failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl ReportFormat {
    /// The format for a path (`.json` or `.csv`, any case); anything else is an error, so a run can refuse it up front.
    pub fn for_path(path: &Path) -> Result<Self, ReportError> {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("json") => Ok(Self::Json),
            Some("csv") => Ok(Self::Csv),
            _ => Err(ReportError::BadExtension(path.to_path_buf())),
        }
    }
}

/// One moved unit: a message, or an album with all its members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MovedUnit {
    /// First message id (the album's anchor).
    pub first: MessageId,
    /// Every message id of the unit, in order.
    pub messages: Vec<MessageId>,
    /// The unit is an album.
    pub album: bool,
}

/// Counts of what was left out of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Skipped {
    /// The same file already planned or moved.
    pub duplicates: u64,
    /// Expired on the server.
    pub expired: u64,
    /// Cut by a count or size limit.
    pub by_limit: u64,
    /// Already in the destination chat (found in its recent history).
    pub at_destination: u64,
}

/// One message that failed for good.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedItem {
    /// Message id.
    pub message: MessageId,
    /// The short reason kept in the state (`expired`, `transient`, `fatal`).
    pub error: String,
}

/// The final report of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Destination chat id.
    pub destination: ChatId,
    /// Start of the run (Unix seconds).
    pub started: i64,
    /// End of the run (Unix seconds).
    pub finished: i64,
    /// How the run ended (`finished`, `stopped`, `paused`).
    pub outcome: String,
    /// Units of the plan found moved (by this or an earlier run), in plan order.
    pub moved: Vec<MovedUnit>,
    /// What the plan left out.
    pub skipped: Skipped,
    /// Planned messages that failed.
    pub failed: Vec<FailedItem>,
}

impl Report {
    /// Build the report from the plan and the state after the run. A unit counts as moved when all its messages are
    /// in `state.done`; failures are those of the plan's messages.
    #[must_use]
    pub fn build(
        plan: &CopyPlan,
        state: &State,
        destination: ChatId,
        outcome: &str,
        started: i64,
        finished: i64,
    ) -> Self {
        let moved = plan
            .entries
            .iter()
            .filter(|e| e.items.iter().all(|m| state.done.contains(&(m.chat, m.id))))
            .map(|e| MovedUnit {
                first: e.first().id,
                messages: e.items.iter().map(|m| m.id).collect(),
                album: e.is_album(),
            })
            .collect();
        let failed = state
            .failed
            .iter()
            .filter(|f| {
                plan.entries.iter().any(|e| {
                    e.items
                        .iter()
                        .any(|m| (m.chat, m.id) == (f.chat, f.message))
                })
            })
            .map(|f| FailedItem {
                message: f.message,
                error: f.reason.clone(),
            })
            .collect();
        Self {
            destination,
            started,
            finished,
            outcome: outcome.to_owned(),
            moved,
            skipped: Skipped {
                duplicates: plan.skipped_duplicates,
                expired: plan.skipped_expired,
                by_limit: plan.skipped_by_limit,
                at_destination: plan.skipped_present,
            },
            failed,
        }
    }

    /// Build the report of a page-by-page run, which has no whole plan: what the state file holds for the pair.
    /// Every moved message is its own unit (the pages do not keep album membership); the failures are the state's.
    #[must_use]
    pub fn from_state(
        state: &State,
        destination: ChatId,
        outcome: &str,
        started: i64,
        finished: i64,
        skipped: Skipped,
    ) -> Self {
        Self {
            destination,
            started,
            finished,
            outcome: outcome.to_owned(),
            moved: state
                .done
                .iter()
                .map(|&(_, id)| MovedUnit {
                    first: id,
                    messages: vec![id],
                    album: false,
                })
                .collect(),
            skipped,
            failed: state
                .failed
                .iter()
                .map(|f| FailedItem {
                    message: f.message,
                    error: f.reason.clone(),
                })
                .collect(),
        }
    }

    /// The report as text in `format`.
    pub fn render(&self, format: ReportFormat) -> Result<String, ReportError> {
        match format {
            ReportFormat::Json => Ok(serde_json::to_string_pretty(self)? + "\n"),
            ReportFormat::Csv => Ok(self.csv()),
        }
    }

    fn csv(&self) -> String {
        let mut rows = vec!["section,message_id,album_first_id,detail".to_owned()];
        rows.push(format!("destination,,,{}", self.destination));
        rows.push(format!("started,,,{}", self.started));
        rows.push(format!("finished,,,{}", self.finished));
        rows.push(format!("outcome,,,{}", csv_field(&self.outcome)));
        for unit in &self.moved {
            for id in &unit.messages {
                let album = if unit.album {
                    unit.first.to_string()
                } else {
                    String::new()
                };
                rows.push(format!("moved,{id},{album},"));
            }
        }
        rows.push(format!("skipped,,,duplicates={}", self.skipped.duplicates));
        rows.push(format!("skipped,,,expired={}", self.skipped.expired));
        rows.push(format!("skipped,,,by_limit={}", self.skipped.by_limit));
        rows.push(format!(
            "skipped,,,at_destination={}",
            self.skipped.at_destination
        ));
        for f in &self.failed {
            rows.push(format!("failed,{},,{}", f.message, csv_field(&f.error)));
        }
        rows.join("\n") + "\n"
    }

    /// Write the report to `path` atomically ([`crate::files::replace`]).
    pub fn write(&self, path: &Path, format: ReportFormat) -> Result<(), ReportError> {
        let io = |source| ReportError::Io {
            path: path.to_path_buf(),
            source,
        };
        let text = self.render(format)?;
        crate::files::replace(path, text.as_bytes()).map_err(io)
    }
}

/// Quote a CSV field when it holds a comma, a quote or a line break.
fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// One line per unit of the plan, in plan order: first message id, kind, bytes, and for an album the member ids and
/// whether a member has a caption (never its text).
#[must_use]
pub fn list_lines(plan: &CopyPlan) -> Vec<String> {
    plan.entries.iter().map(unit_line).collect()
}

fn unit_line(entry: &PlanEntry) -> String {
    let first = entry.first();
    let mut line = format!(
        "{} {} {} bytes",
        first.id,
        first.kind.as_str(),
        entry.bytes()
    );
    if entry.is_album() {
        let ids: Vec<String> = entry.items.iter().map(|m| m.id.to_string()).collect();
        // Telegram puts an album's caption on any one item, not always the first.
        let captioned = entry.items.iter().any(|m| m.caption.is_some());
        let caption = if captioned { "yes" } else { "no" };
        line = format!(
            "{line} album of {} [{}] caption: {caption}",
            entry.items.len(),
            ids.join(", ")
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ContentKind, Message};
    use crate::plan::Method;
    use crate::resume::Failure;

    fn msg(id: MessageId, group: Option<i64>, caption: Option<&str>) -> Message {
        Message {
            chat: 1,
            id,
            unique_id: format!("u{id}"),
            kind: ContentKind::Photo,
            size: 100,
            expired: false,
            grouped_id: group,
            date: 0,
            caption: caption.map(str::to_owned),
            file_name: None,
        }
    }

    fn fake_run() -> (CopyPlan, State) {
        let entry = |items| PlanEntry {
            items,
            method: Method::Forward,
        };
        let plan = CopyPlan {
            mode: Method::Forward,
            entries: vec![
                entry(vec![msg(10, None, None)]),
                entry(vec![
                    msg(11, Some(7), Some("secret words")),
                    msg(12, Some(7), None),
                ]),
                entry(vec![msg(13, None, None)]),
            ],
            skipped_duplicates: 2,
            skipped_expired: 1,
            bytes: 400,
            skipped_by_limit: 3,
            skipped_present: 4,
        };
        let mut state = State {
            destination: Some(5),
            ..State::default()
        };
        for id in [10, 11, 12] {
            state.done.insert((1, id));
        }
        state.failed.push(Failure {
            chat: 1,
            message: 13,
            reason: "fatal, \"bad\"".into(),
        });
        (plan, state)
    }

    #[test]
    fn json_report_has_moved_albums_skipped_failed_and_no_captions() {
        let (plan, state) = fake_run();
        let report = Report::build(&plan, &state, 5, "finished", 100, 160);
        let text = report.render(ReportFormat::Json).expect("json");
        let v: serde_json::Value = serde_json::from_str(&text).expect("valid");
        assert_eq!(v["destination"], 5);
        assert_eq!(v["started"], 100);
        assert_eq!(v["finished"], 160);
        assert_eq!(v["moved"][0]["messages"], serde_json::json!([10]));
        assert_eq!(v["moved"][1]["album"], true);
        assert_eq!(v["moved"][1]["messages"], serde_json::json!([11, 12]));
        assert_eq!(v["skipped"]["duplicates"], 2);
        assert_eq!(v["skipped"]["expired"], 1);
        assert_eq!(v["skipped"]["by_limit"], 3);
        assert_eq!(v["skipped"]["at_destination"], 4);
        assert_eq!(v["failed"][0]["message"], 13);
        assert_eq!(v["failed"][0]["error"], "fatal, \"bad\"");
        assert!(!text.contains("secret words"));
    }

    #[test]
    fn csv_report_has_rows_and_quotes_the_error() {
        let (plan, state) = fake_run();
        let report = Report::build(&plan, &state, 5, "finished", 100, 160);
        let text = report.render(ReportFormat::Csv).expect("csv");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "section,message_id,album_first_id,detail");
        assert!(lines.contains(&"destination,,,5"));
        assert!(lines.contains(&"moved,10,,"));
        assert!(lines.contains(&"moved,11,11,"));
        assert!(lines.contains(&"moved,12,11,"));
        assert!(lines.contains(&"skipped,,,by_limit=3"));
        assert!(lines.contains(&"skipped,,,at_destination=4"));
        assert!(lines.contains(&"failed,13,,\"fatal, \"\"bad\"\"\""));
        assert!(!text.contains("secret words"));
    }

    #[test]
    fn the_format_comes_from_the_extension_and_other_extensions_are_errors() {
        assert_eq!(
            ReportFormat::for_path(Path::new("a.JSON")).expect("json"),
            ReportFormat::Json
        );
        assert_eq!(
            ReportFormat::for_path(Path::new("a.csv")).expect("csv"),
            ReportFormat::Csv
        );
        assert!(ReportFormat::for_path(Path::new("a.txt")).is_err());
        assert!(ReportFormat::for_path(Path::new("a")).is_err());
    }

    #[test]
    fn writing_is_atomic_and_leaves_no_temp_file() {
        let (plan, state) = fake_run();
        let report = Report::build(&plan, &state, 5, "finished", 1, 2);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("sub/r.json");
        report.write(&path, ReportFormat::Json).expect("write");
        assert!(path.exists());
        assert!(!dir.path().join("sub/r.json.tmp").exists());
    }

    #[test]
    fn list_lines_follow_the_plan_and_say_only_whether_a_caption_exists() {
        let (plan, _) = fake_run();
        let lines = list_lines(&plan);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "10 photo 100 bytes");
        assert_eq!(
            lines[1],
            "11 photo 200 bytes album of 2 [11, 12] caption: yes"
        );
        assert!(!lines.join("\n").contains("secret words"));
    }

    #[test]
    fn an_album_captioned_on_a_later_item_says_it_has_a_caption() {
        let (mut plan, _) = fake_run();
        let album = &mut plan.entries[1].items;
        album[1].caption = album[0].caption.take();
        assert_eq!(
            list_lines(&plan)[1],
            "11 photo 200 bytes album of 2 [11, 12] caption: yes"
        );
    }
}
