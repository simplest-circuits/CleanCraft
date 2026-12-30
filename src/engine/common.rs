//! Types shared by all engine features.
//!
//! Implements G-20 (the fixed per-item results), G-21 (progress reporting and
//! cancellation for work that runs off the UI thread) and the time
//! conversions the age rule G-14 needs. All calendar handling goes through
//! `chrono`.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::win;

/// An engine error that is not tied to one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum EngineError {
    /// A Windows call failed with this error code.
    Windows {
        /// What the engine was doing.
        context: String,
        /// Win32 error code or HRESULT.
        code: u32,
    },
    /// Reading or writing one of CleanCraft's own files failed.
    Io {
        /// What the engine was doing.
        context: String,
        /// The operating system's message.
        message: String,
    },
    /// A file or registry value did not have the expected form.
    Format(String),
    /// The request cannot be carried out as given.
    Refused(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Windows { context, code } => {
                write!(f, "{context}: Windows error {code}")
            }
            EngineError::Io { context, message } => write!(f, "{context}: {message}"),
            EngineError::Format(m) | EngineError::Refused(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for EngineError {}

impl EngineError {
    /// Builds a [`EngineError::Windows`].
    pub fn windows(context: impl Into<String>, code: u32) -> EngineError {
        EngineError::Windows {
            context: context.into(),
            code,
        }
    }
    /// Builds a [`EngineError::Io`] from a standard I/O error.
    pub fn io(context: impl Into<String>, e: &std::io::Error) -> EngineError {
        EngineError::Io {
            context: context.into(),
            message: e.to_string(),
        }
    }
}

/// The result of one item of a cleaning run (G-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemOutcome {
    /// `removed`
    Removed,
    /// `skipped: in use`
    SkippedInUse,
    /// `skipped: access denied`
    SkippedAccessDenied,
    /// `skipped: changed since scan`
    SkippedChanged,
    /// `failed: <Windows error code>`
    Failed(u32),
}

impl ItemOutcome {
    /// True only for [`ItemOutcome::Removed`] (G-22: "freed" counts only
    /// removed items).
    pub fn is_removed(self) -> bool {
        self == ItemOutcome::Removed
    }

    /// Maps the error code of a failed delete to a result (G-15, G-20).
    pub fn from_delete_error(code: u32) -> ItemOutcome {
        match code {
            win::ERROR_SHARING_VIOLATION | win::ERROR_LOCK_VIOLATION => ItemOutcome::SkippedInUse,
            win::ERROR_ACCESS_DENIED => ItemOutcome::SkippedAccessDenied,
            win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND => ItemOutcome::SkippedChanged,
            other => ItemOutcome::Failed(other),
        }
    }
}

impl fmt::Display for ItemOutcome {
    /// The display text of rule G-20.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItemOutcome::Removed => f.write_str("removed"),
            ItemOutcome::SkippedInUse => f.write_str("skipped: in use"),
            ItemOutcome::SkippedAccessDenied => f.write_str("skipped: access denied"),
            ItemOutcome::SkippedChanged => f.write_str("skipped: changed since scan"),
            ItemOutcome::Failed(code) => write!(f, "failed: {code}"),
        }
    }
}

/// What a long operation is doing (G-21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Stage {
    /// Reading only.
    Scanning,
    /// Removing items.
    Cleaning,
    /// Overwriting files (section 8).
    Shredding,
    /// Putting entries back (section 9).
    Restoring,
    /// Fetching the update (section 19).
    Downloading,
}

/// One progress report (G-21): current category and items done; for the
/// shredder also file, pass number and bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// What the operation is doing.
    pub stage: Stage,
    /// Category id (`D-01`) or feature name. Meant for display.
    pub category: String,
    /// Items finished so far in this category.
    pub items_done: u64,
    /// Number of items in this category, when known.
    pub items_total: Option<u64>,
    /// Shredder: the file being overwritten.
    pub current_file: Option<String>,
    /// Shredder: current pass, starting at 1.
    pub pass: Option<u32>,
    /// Shredder: number of passes.
    pub passes: Option<u32>,
    /// Shredder: bytes written in the current pass.
    pub bytes_done: u64,
    /// Shredder: bytes to write in the current pass.
    pub bytes_total: u64,
}

impl Progress {
    /// A progress report without shredder details.
    pub fn items(stage: Stage, category: &str, done: u64, total: Option<u64>) -> Progress {
        Progress {
            stage,
            category: category.to_owned(),
            items_done: done,
            items_total: total,
            current_file: None,
            pass: None,
            passes: None,
            bytes_done: 0,
            bytes_total: 0,
        }
    }
}

/// Progress sink and cancellation flag handed to every long operation
/// (G-21). The interface creates one per worker thread.
pub struct Control<'a> {
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(&Progress),
}

impl<'a> Control<'a> {
    /// `cancel` is set by the interface to stop the run before the next
    /// item; `progress` receives every report on the worker thread.
    pub fn new(cancel: &'a AtomicBool, progress: &'a mut dyn FnMut(&Progress)) -> Control<'a> {
        Control { cancel, progress }
    }

    /// True once the interface asked to stop.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Sends one progress report.
    pub fn report(&mut self, progress: &Progress) {
        (self.progress)(progress);
    }
}

fn filetime_epoch() -> Option<DateTime<Utc>> {
    NaiveDate::from_ymd_opt(1601, 1, 1)?
        .and_hms_opt(0, 0, 0)
        .map(|n| n.and_utc())
}

/// Converts a Windows file time (100 ns ticks since 1601-01-01 UTC) to a
/// UTC date-time.
pub fn utc_from_filetime(ticks: u64) -> Option<DateTime<Utc>> {
    let micros = i64::try_from(ticks / 10).ok()?;
    filetime_epoch()?.checked_add_signed(Duration::microseconds(micros))
}

/// Converts a UTC date-time to a Windows file time. Times before 1601 give 0.
pub fn filetime_from_utc(time: DateTime<Utc>) -> u64 {
    let Some(epoch) = filetime_epoch() else {
        return 0;
    };
    let micros = time
        .signed_duration_since(epoch)
        .num_microseconds()
        .unwrap_or(i64::MAX);
    u64::try_from(micros).map_or(0, |m| m.saturating_mul(10))
}

/// The file time that lies `days` × 24 h before `now` (G-14).
pub fn filetime_days_before(now: DateTime<Utc>, days: u32) -> u64 {
    match now.checked_sub_signed(Duration::hours(i64::from(days) * 24)) {
        Some(t) => filetime_from_utc(t),
        None => 0,
    }
}

/// Formats a UTC time as `2026-12-27T10:15:00Z` (R-21, S-08, F-05).
pub fn format_utc(time: DateTime<Utc>) -> String {
    time.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Parses the format written by [`format_utc`] (any RFC 3339 time is
/// accepted).
pub fn parse_utc(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Lower-cases a path and removes a `\\?\` prefix and trailing separators,
/// so that two spellings of the same folder compare equal.
pub fn normalize_path_text(path: &str) -> String {
    let stripped = path
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| path.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or_else(|| path.to_owned());
    let mut s = stripped.replace('/', "\\").to_lowercase();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    // `c:` and `c:\` are the same root.
    if s.len() == 2 && s.ends_with(':') {
        s.push('\\');
    }
    s
}

/// True if `path` is `X:\` (or `X:`) for a drive letter.
pub fn is_drive_root(normalized: &str) -> bool {
    let b = normalized.as_bytes();
    matches!(b, [d, b':'] | [d, b':', b'\\'] if d.is_ascii_alphabetic())
}

/// True if `path` starts with a drive letter, a colon and a backslash (T-02).
pub fn is_drive_path(path: &str) -> bool {
    let b = path.as_bytes();
    matches!(b, [d, b':', b'\\', ..] if d.is_ascii_alphabetic())
}

/// True if `child` lies strictly inside `parent` (both normalised with
/// [`normalize_path_text`]).
pub fn is_inside(child: &str, parent: &str) -> bool {
    let parent = parent.trim_end_matches('\\');
    child.len() > parent.len() + 1
        && child.starts_with(parent)
        && child.as_bytes().get(parent.len()) == Some(&b'\\')
}

/// Matches a file name against a mask with `*` (any run of characters) and
/// `?` (one character), ignoring case. No other character is special.
pub fn wildcard_match(mask: &str, name: &str) -> bool {
    let m: Vec<char> = mask.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut mi, mut ni) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        match m.get(mi) {
            Some('*') => {
                star = Some((mi, ni));
                mi += 1;
            }
            Some(&c) if c == '?' || Some(&c) == n.get(ni) => {
                mi += 1;
                ni += 1;
            }
            _ => match star {
                Some((sm, sn)) => {
                    mi = sm + 1;
                    ni = sn + 1;
                    star = Some((sm, sn + 1));
                }
                None => return false,
            },
        }
    }
    m.get(mi..)
        .is_some_and(|rest| rest.iter().all(|&c| c == '*'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_round_trip_and_epoch() {
        let t = parse_utc("2026-12-27T10:15:00Z").expect("valid time");
        let ft = filetime_from_utc(t);
        assert_eq!(utc_from_filetime(ft), Some(t));
        // One day is 864 000 000 000 ticks.
        assert_eq!(ft - filetime_days_before(t, 1), 864_000_000_000);
        assert_eq!(format_utc(t), "2026-12-27T10:15:00Z");
        // The Unix epoch is a well-known file time.
        let unix = parse_utc("1970-01-01T00:00:00Z").expect("valid time");
        assert_eq!(filetime_from_utc(unix), 116_444_736_000_000_000);
    }

    #[test]
    fn outcome_texts_follow_g20() {
        assert_eq!(ItemOutcome::Removed.to_string(), "removed");
        assert_eq!(ItemOutcome::SkippedInUse.to_string(), "skipped: in use");
        assert_eq!(
            ItemOutcome::SkippedAccessDenied.to_string(),
            "skipped: access denied"
        );
        assert_eq!(
            ItemOutcome::SkippedChanged.to_string(),
            "skipped: changed since scan"
        );
        assert_eq!(ItemOutcome::Failed(1392).to_string(), "failed: 1392");
        assert_eq!(
            ItemOutcome::from_delete_error(32),
            ItemOutcome::SkippedInUse
        );
        assert_eq!(
            ItemOutcome::from_delete_error(5),
            ItemOutcome::SkippedAccessDenied
        );
        assert_eq!(
            ItemOutcome::from_delete_error(2),
            ItemOutcome::SkippedChanged
        );
    }

    #[test]
    fn wildcard_matching() {
        assert!(wildcard_match("*.dmp", "Memory.DMP"));
        assert!(wildcard_match("thumbcache*.db", "thumbcache_256.db"));
        assert!(!wildcard_match("thumbcache*.db", "thumbcache_256.db.bak"));
        assert!(wildcard_match("a?c", "abc"));
        assert!(!wildcard_match("a?c", "ac"));
        assert!(wildcard_match("*", ""));
        assert!(!wildcard_match("*.etl", "etl"));
    }

    #[test]
    fn path_helpers() {
        assert_eq!(normalize_path_text(r"\\?\C:\Temp\"), r"c:\temp");
        assert_eq!(normalize_path_text("C:"), r"c:\");
        assert!(is_drive_root(&normalize_path_text(r"D:\")));
        assert!(!is_drive_root(r"d:\x"));
        assert!(is_inside(r"c:\temp\a", r"c:\temp"));
        assert!(!is_inside(r"c:\temp", r"c:\temp"));
        assert!(!is_inside(r"c:\temporary\a", r"c:\temp"));
        assert!(is_inside(r"c:\a", r"c:\"));
        assert!(is_drive_path(r"C:\x"));
        assert!(!is_drive_path(r"\\server\share"));
        assert!(!is_drive_path("x.exe"));
    }
}
