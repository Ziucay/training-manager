//! CSV persistence for per-profile completed training session history.
//!
//! Each user profile stores its training history inside `<profile>/history/`
//! with one CSV file per year named `training-history-<year>.csv`.
//! Columns are: `session_name,session_description,timestamp`.

use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::training::{ActiveSession, CompletedStep, format_duration, format_weight};

/// CSV header written at the top of each yearly history file.
pub const CSV_HEADER: &str = "session_name,session_description,timestamp";

/// A single recorded training session in a user profile's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Name of the training session.
    pub session_name: String,
    /// Human-readable description of completed exercises and any alterations.
    pub description: String,
    /// UTC ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
    pub timestamp: String,
}

/// Errors produced by training history storage or CSV parsing.
#[derive(Debug)]
pub enum HistoryError {
    /// Underlying filesystem error.
    Io {
        context: String,
        source: std::io::Error,
    },
    /// Malformed CSV file contents.
    InvalidFormat(String),
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(f, "{context}: {source}"),
            Self::InvalidFormat(msg) => write!(f, "Invalid history CSV format: {msg}"),
        }
    }
}

impl Error for HistoryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidFormat(_) => None,
        }
    }
}

/// Stores yearly CSV training history files inside `<profile>/history/`.
///
/// # Example
///
/// ```
/// use training_manager::history::{HistoryEntry, HistoryStore};
///
/// let tmp = tempfile::tempdir().unwrap();
/// let store = HistoryStore::new(tmp.path());
/// let entry = HistoryEntry {
///     session_name: "Morning Core".into(),
///     description: "15x sit-ups, set 1/1".into(),
///     timestamp: "2026-12-29T16:00:00Z".into(),
/// };
/// store.append(&entry).unwrap();
/// let loaded = store.load_year(2026).unwrap();
/// assert_eq!(loaded, vec![entry]);
/// ```
#[derive(Debug, Clone)]
pub struct HistoryStore {
    root: PathBuf,
}

impl HistoryStore {
    /// Default directory name inside each user profile folder.
    pub const DEFAULT_DIR_NAME: &'static str = "history";

    /// Filename prefix for yearly CSV files (`training-history-<year>.csv`).
    pub const FILE_PREFIX: &'static str = "training-history-";

    /// Creates a store rooted at `<profile_folder>/history`.
    pub fn new(profile_folder: impl Into<PathBuf>) -> Self {
        Self {
            root: profile_folder.into().join(Self::DEFAULT_DIR_NAME),
        }
    }

    /// Returns the path to the profile's `history` folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns the CSV file path for the given `year`.
    pub fn file_path_for_year(&self, year: i32) -> PathBuf {
        self.root.join(format!("{}{year}.csv", Self::FILE_PREFIX))
    }

    /// Ensures the `history` directory exists on disk.
    pub fn ensure_root_exists(&self) -> Result<(), HistoryError> {
        fs::create_dir_all(&self.root).map_err(|source| HistoryError::Io {
            context: format!("Failed to create history folder '{}'", self.root.display()),
            source,
        })
    }

    /// Appends a [`HistoryEntry`] to the CSV file corresponding to its timestamp year.
    pub fn append(&self, entry: &HistoryEntry) -> Result<PathBuf, HistoryError> {
        self.ensure_root_exists()?;
        let year = year_from_timestamp(&entry.timestamp).unwrap_or_else(current_year);
        let path = self.file_path_for_year(year);

        let needs_header = match fs::metadata(&path) {
            Ok(meta) => meta.len() == 0,
            Err(_) => true,
        };

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|source| HistoryError::Io {
                context: format!("Failed to open history file '{}'", path.display()),
                source,
            })?;

        if needs_header {
            writeln!(file, "{CSV_HEADER}").map_err(|source| HistoryError::Io {
                context: format!("Failed to write CSV header to '{}'", path.display()),
                source,
            })?;
        }

        let line = format!(
            "{},{},{}",
            escape_csv_field(&entry.session_name),
            escape_csv_field(&entry.description),
            escape_csv_field(&entry.timestamp)
        );
        writeln!(file, "{line}").map_err(|source| HistoryError::Io {
            context: format!("Failed to append to history file '{}'", path.display()),
            source,
        })?;

        Ok(path)
    }

    /// Records the completed steps of an [`ActiveSession`] in the current year's CSV file.
    ///
    /// Returns `Ok(None)` if no exercises were completed yet.
    pub fn record_completed(&self, active: &ActiveSession) -> Result<Option<PathBuf>, HistoryError> {
        if active.completed.is_empty() {
            return Ok(None);
        }

        let entry = HistoryEntry {
            session_name: active.session_name.clone(),
            description: format_completed_description(active),
            timestamp: current_timestamp_utc(),
        };
        self.append(&entry).map(Some)
    }

    /// Loads all history entries for `year`, ordered from most recent to oldest.
    pub fn load_year(&self, year: i32) -> Result<Vec<HistoryEntry>, HistoryError> {
        let path = self.file_path_for_year(year);
        if !path.exists() {
            return Ok(Vec::new());
        }

        let raw = fs::read_to_string(&path).map_err(|source| HistoryError::Io {
            context: format!("Failed to read history file '{}'", path.display()),
            source,
        })?;

        let records = parse_csv_records(&raw)?;
        let mut entries: Vec<(usize, HistoryEntry)> = Vec::new();

        for (idx, row) in records.into_iter().enumerate() {
            if row.iter().all(|cell| cell.trim().is_empty()) {
                continue;
            }
            // Skip canonical header row if present.
            if idx == 0
                && row.len() >= 3
                && row[0].trim().eq_ignore_ascii_case("session_name")
                && row[2].trim().eq_ignore_ascii_case("timestamp")
            {
                continue;
            }
            if row.len() != 3 {
                return Err(HistoryError::InvalidFormat(format!(
                    "expected 3 columns on row {}, found {}.",
                    idx + 1,
                    row.len()
                )));
            }
            entries.push((
                idx,
                HistoryEntry {
                    session_name: row[0].clone(),
                    description: row[1].clone(),
                    timestamp: row[2].clone(),
                },
            ));
        }

        // Most recent first; tie-break by later row index so same-second entries keep newest first.
        entries.sort_by(|a, b| b.1.timestamp.cmp(&a.1.timestamp).then_with(|| b.0.cmp(&a.0)));
        Ok(entries.into_iter().map(|(_, entry)| entry).collect())
    }

    /// Loads all history entries for the current UTC year, ordered from most recent to oldest.
    pub fn load_current_year(&self) -> Result<Vec<HistoryEntry>, HistoryError> {
        self.load_year(current_year())
    }
}

/// Builds a human-readable summary of all completed steps (and alterations) in an active session.
pub fn format_completed_description(active: &ActiveSession) -> String {
    let items: Vec<String> = active.completed.iter().map(format_completed_step).collect();
    let body = items.join("; ");
    if active.completed.len() < active.total_steps() {
        format!(
            "Partial ({}/{} steps): {body}",
            active.completed.len(),
            active.total_steps()
        )
    } else {
        body
    }
}

fn format_completed_step(completed: &CompletedStep) -> String {
    let step = &completed.step;
    let ex = &step.exercise;
    let alt = &completed.alteration;

    let mut details = Vec::new();
    let reps_text = match alt.actual_repetitions {
        Some(actual) if actual != ex.repetitions => format!("{}x -> {}x", ex.repetitions, actual),
        _ => format!("{}x", ex.repetitions),
    };
    details.push(format!("{reps_text} {}", ex.exercise_name));

    if let Some(loop_info) = step.loop_info {
        details.push(format!(
            "loop {}/{}",
            loop_info.loop_index, loop_info.total_loops
        ));
    }
    details.push(format!("set {}/{}", step.set_number, step.total_sets));

    match (ex.weight_kg, alt.actual_weight_kg) {
        (planned, Some(actual)) if planned != Some(actual) => {
            details.push(format!(
                "{} -> {}",
                format_weight(planned),
                format_weight(Some(actual))
            ));
        }
        (Some(weight), _) => details.push(format_weight(Some(weight))),
        _ => {}
    }

    match (ex.duration_secs, alt.actual_duration_secs) {
        (planned, Some(actual)) if planned != Some(actual) => {
            details.push(format!(
                "{} -> {}",
                format_duration(planned),
                format_duration(Some(actual))
            ));
        }
        (Some(duration), _) => details.push(format_duration(Some(duration))),
        _ => {}
    }

    let mut summary = details.join(", ");
    if !alt.notes.trim().is_empty() {
        summary.push_str(&format!(" (note: {})", alt.notes.trim()));
    }
    summary
}

/// Returns the current UTC timestamp formatted as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn current_timestamp_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_unix_timestamp_utc(secs)
}

/// Returns the current UTC year.
pub fn current_year() -> i32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    civil_from_days(days).0
}

/// Extracts the 4-digit year prefix from an ISO-8601 timestamp string.
pub fn year_from_timestamp(timestamp: &str) -> Option<i32> {
    timestamp.get(..4)?.parse::<i32>().ok()
}

/// Formats a Unix epoch timestamp (seconds) as UTC ISO-8601 `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_unix_timestamp_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Converts days since Unix epoch (1970-01-01) to `(year, month, day)` in UTC.
///
/// Uses Howard Hinnant's `civil_from_days` algorithm.
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u32, d as u32)
}

/// Escapes a single CSV field according to RFC 4180.
pub fn escape_csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

/// Parses RFC 4180 CSV content into rows of unescaped fields.
pub fn parse_csv_records(input: &str) -> Result<Vec<Vec<String>>, HistoryError> {
    let mut records = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut row));
                }
                _ => field.push(ch),
            }
        }
    }

    if in_quotes {
        return Err(HistoryError::InvalidFormat("unterminated quoted field.".into()));
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        records.push(row);
    }

    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::training::{SessionExercise, SessionItem, TrainingSession};
    use tempfile::tempdir;

    fn sample_session() -> TrainingSession {
        TrainingSession {
            name: "Core Circuit".into(),
            description: "Quick workout".into(),
            items: vec![
                SessionItem::Exercise(SessionExercise {
                    exercise_name: "sit-ups".into(),
                    repetitions: 15,
                    sets: 1,
                    weight_kg: None,
                    duration_secs: None,
                    order: 0,
                }),
                SessionItem::Exercise(SessionExercise {
                    exercise_name: "deadlift".into(),
                    repetitions: 5,
                    sets: 2,
                    weight_kg: Some(60.0),
                    duration_secs: None,
                    order: 1,
                }),
            ],
        }
    }

    #[test]
    fn csv_escape_and_parse_round_trip() {
        let original = "Push-ups, \"Diamond\"\nSecond line";
        let line = format!(
            "{},{},{}",
            escape_csv_field("Session, A"),
            escape_csv_field(original),
            escape_csv_field("2026-12-29T16:00:00Z")
        );
        let parsed = parse_csv_records(&line).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0][0], "Session, A");
        assert_eq!(parsed[0][1], original);
        assert_eq!(parsed[0][2], "2026-12-29T16:00:00Z");
    }

    #[test]
    fn append_and_load_orders_most_recent_first() {
        let tmp = tempdir().unwrap();
        let store = HistoryStore::new(tmp.path());

        let first = HistoryEntry {
            session_name: "Morning".into(),
            description: "15x sit-ups, set 1/1".into(),
            timestamp: "2026-01-10T08:00:00Z".into(),
        };
        let second = HistoryEntry {
            session_name: "Evening".into(),
            description: "10x push-ups, \"slow\"".into(),
            timestamp: "2026-12-29T19:30:00Z".into(),
        };
        let prev_year = HistoryEntry {
            session_name: "Old Session".into(),
            description: "5x squats".into(),
            timestamp: "2025-11-01T10:00:00Z".into(),
        };

        store.append(&first).unwrap();
        store.append(&second).unwrap();
        store.append(&prev_year).unwrap();

        assert!(store.root().join("training-history-2026.csv").is_file());
        assert!(store.root().join("training-history-2025.csv").is_file());

        let loaded_2026 = store.load_year(2026).unwrap();
        assert_eq!(loaded_2026, vec![second, first]);
    }

    #[test]
    fn record_completed_handles_empty_and_partial_sessions() {
        let tmp = tempdir().unwrap();
        let store = HistoryStore::new(tmp.path());

        let session = sample_session();
        let mut active = ActiveSession::new(&session, 5);
        assert_eq!(store.record_completed(&active).unwrap(), None);

        // Complete first exercise with an alteration, then end early.
        active.current_alteration.actual_repetitions = Some(12);
        active.current_alteration.notes = "tight core".into();
        active.complete_current_and_next();
        active.end_early();

        let saved_path = store.record_completed(&active).unwrap().unwrap();
        assert!(saved_path.is_file());

        let loaded = store.load_current_year().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].session_name, "Core Circuit");
        assert!(loaded[0].description.starts_with("Partial (1/3 steps):"));
        assert!(loaded[0].description.contains("15x -> 12x sit-ups"));
        assert!(loaded[0].description.contains("note: tight core"));
        assert!(!loaded[0].description.contains("deadlift"));
    }

    #[test]
    fn formats_unix_timestamps_correctly() {
        assert_eq!(format_unix_timestamp_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_unix_timestamp_utc(1_767_225_600),
            "2026-01-01T00:00:00Z"
        );
        assert_eq!(year_from_timestamp("2026-12-29T16:00:00Z"), Some(2026));
    }
}
