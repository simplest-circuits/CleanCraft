//! CleanCraft's own files (section 12).
//!
//! Implements F-01/F-02 (layout of the data folder, passed in as a
//! parameter), F-03 (UTF-8 JSON with `"format"` and `"version"`, replaced
//! atomically through `<name>.tmp` and `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`;
//! a file with an unknown version is never overwritten), F-06 (the log: one
//! file, rotated at 1 MiB, one previous file kept; full paths only for failed
//! items) and F-07 (deleting all CleanCraft data).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::common::{EngineError, format_utc};
use super::win;

/// Size at which the log is rotated (F-02, OC-87).
pub const LOG_ROTATE_BYTES: u64 = 1024 * 1024;

/// Paths inside the data folder (F-01, F-02). The folder itself is chosen by
/// the caller: `FOLDERID_LocalAppData\CleanCraft` in production, a temporary
/// folder in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// Wraps a data folder. Nothing is created until something is written.
    pub fn new(root: impl Into<PathBuf>) -> DataDir {
        DataDir { root: root.into() }
    }
    /// The data folder itself.
    pub fn root(&self) -> &Path {
        &self.root
    }
    /// `settings.json`
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    /// `stats.json`
    pub fn stats_file(&self) -> PathBuf {
        self.root.join("stats.json")
    }
    /// `undo\registry`
    pub fn registry_undo_dir(&self) -> PathBuf {
        self.root.join("undo").join("registry")
    }
    /// `undo\shortcuts`
    pub fn shortcut_undo_dir(&self) -> PathBuf {
        self.root.join("undo").join("shortcuts")
    }
    /// `logs\cleancraft.log`
    pub fn log_file(&self) -> PathBuf {
        self.root.join("logs").join("cleancraft.log")
    }

    /// Deletes everything CleanCraft keeps (F-07): settings, statistics, undo
    /// backups and logs. Only the known files and folders inside the data
    /// folder are removed, then the folder itself if it is empty.
    pub fn delete_all(&self) -> Result<(), EngineError> {
        let ctx = "deleting CleanCraft data";
        for file in [self.settings_file(), self.stats_file()] {
            for candidate in [file.clone(), tmp_path(&file)] {
                match fs::remove_file(&candidate) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(EngineError::io(ctx, &e)),
                }
            }
        }
        for dir in [
            self.root.join("undo"),
            self.root.join("logs"),
            self.root.join("update"),
        ] {
            match fs::remove_dir_all(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(EngineError::io(ctx, &e)),
            }
        }
        // Fails harmlessly if something else is still in the folder.
        let _ = fs::remove_dir(&self.root);
        Ok(())
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Writes `value` as pretty-printed UTF-8 JSON and replaces `path`
/// atomically (F-03): write `<name>.tmp`, flush, `MoveFileExW` with
/// `MOVEFILE_REPLACE_EXISTING`.
pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), EngineError> {
    let ctx = || format!("writing {}", file_label(path));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| EngineError::io(ctx(), &e))?;
    }
    let text = serde_json::to_vec_pretty(value).map_err(|e| EngineError::Format(e.to_string()))?;
    let tmp = tmp_path(path);
    {
        let mut file = fs::File::create(&tmp).map_err(|e| EngineError::io(ctx(), &e))?;
        file.write_all(&text)
            .map_err(|e| EngineError::io(ctx(), &e))?;
        file.flush().map_err(|e| EngineError::io(ctx(), &e))?;
        win::fs::flush_file(&file).map_err(|code| EngineError::windows(ctx(), code))?;
    }
    win::fs::move_file(
        &tmp,
        path,
        win::fs::MOVE_REPLACE_EXISTING | win::fs::MOVE_WRITE_THROUGH,
    )
    .map_err(|code| EngineError::windows(ctx(), code))
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What reading one of CleanCraft's JSON files gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded<T> {
    /// The file was read and has the expected format and version.
    Present(T),
    /// There is no such file yet.
    Missing,
    /// The file carries another `"format"` or an unknown `"version"`. It must
    /// not be overwritten (F-03).
    UnknownVersion,
    /// The file could not be read or parsed. The text says why.
    Damaged(String),
}

/// Reads a JSON file and checks its `"format"` and `"version"` (F-03).
pub fn read_json<T: DeserializeOwned>(path: &Path, format: &str, version: u64) -> Loaded<T> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
        Err(e) => return Loaded::Damaged(e.to_string()),
    };
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return Loaded::Damaged(e.to_string()),
    };
    let file_format = value.get("format").and_then(|f| f.as_str());
    let file_version = value.get("version").and_then(|v| v.as_u64());
    match (file_format, file_version) {
        (Some(f), Some(v)) if f == format && v == version => {}
        (Some(_), Some(_)) => return Loaded::UnknownVersion,
        _ => return Loaded::Damaged(String::from("the file has no format or version field")),
    }
    match serde_json::from_value(value) {
        Ok(v) => Loaded::Present(v),
        Err(e) => Loaded::Damaged(e.to_string()),
    }
}

/// The log file (F-02, F-06). One line per event, each starting with the UTC
/// time. Callers record rule ids, counts, sizes and error codes; a path is
/// passed only through [`Logger::failed_item`].
pub struct Logger {
    path: PathBuf,
    lock: Mutex<()>,
}

impl Logger {
    /// A logger writing to `logs\cleancraft.log` in the data folder.
    pub fn new(data: &DataDir) -> Logger {
        Logger {
            path: data.log_file(),
            lock: Mutex::new(()),
        }
    }

    fn previous_path(&self) -> PathBuf {
        let mut name = self
            .path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(".1");
        self.path.with_file_name(name)
    }

    fn write_line(&self, now: DateTime<Utc>, text: &str) {
        // Logging must never fail a run; errors are dropped on purpose.
        let _guard = self.lock.lock();
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0) >= LOG_ROTATE_BYTES {
            let _ = win::fs::move_file(
                &self.path,
                &self.previous_path(),
                win::fs::MOVE_REPLACE_EXISTING,
            );
        }
        if let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let single_line = text.replace(['\r', '\n'], " ");
            let _ = writeln!(file, "{} {}", format_utc(now), single_line);
        }
    }

    /// Records an event that carries no path: rule ids, counts, sizes, error
    /// codes (F-06).
    pub fn event(&self, now: DateTime<Utc>, text: &str) {
        self.write_line(now, text);
    }

    /// Records an item that failed, with its full path, so that the user can
    /// act on it (F-06).
    pub fn failed_item(&self, now: DateTime<Utc>, rule: &str, path: &str, result: &str) {
        self.write_line(now, &format!("{rule} {result}: {path}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::TempDir;
    use serde::Deserialize;

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Sample {
        format: String,
        version: u64,
        n: u32,
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_tmp() {
        let tmp = TempDir::new("datafiles");
        let path = tmp.path().join("sub").join("sample.json");
        let first = Sample {
            format: "x".into(),
            version: 1,
            n: 1,
        };
        let second = Sample {
            format: "x".into(),
            version: 1,
            n: 2,
        };
        write_json_atomic(&path, &first).expect("first write");
        write_json_atomic(&path, &second).expect("second write");
        assert_eq!(read_json::<Sample>(&path, "x", 1), Loaded::Present(second));
        assert!(!tmp_path(&path).exists());
    }

    #[test]
    fn read_distinguishes_missing_unknown_and_damaged() {
        let tmp = TempDir::new("datafiles");
        let path = tmp.path().join("sample.json");
        assert_eq!(read_json::<Sample>(&path, "x", 1), Loaded::Missing);
        write_json_atomic(
            &path,
            &Sample {
                format: "x".into(),
                version: 2,
                n: 1,
            },
        )
        .expect("write");
        assert_eq!(read_json::<Sample>(&path, "x", 1), Loaded::UnknownVersion);
        assert_eq!(read_json::<Sample>(&path, "y", 2), Loaded::UnknownVersion);
        fs::write(&path, b"{ not json").expect("write");
        assert!(matches!(
            read_json::<Sample>(&path, "x", 1),
            Loaded::Damaged(_)
        ));
        fs::write(&path, b"{\"n\": 3}").expect("write");
        assert!(matches!(
            read_json::<Sample>(&path, "x", 1),
            Loaded::Damaged(_)
        ));
    }

    #[test]
    fn log_rotates_at_the_limit_and_keeps_one_previous_file() {
        let tmp = TempDir::new("datafiles");
        let data = DataDir::new(tmp.path());
        let logger = Logger::new(&data);
        let now = Utc::now();
        logger.event(now, "first");
        let log = data.log_file();
        assert!(fs::read_to_string(&log).expect("log").contains("first"));
        // Grow the file past the limit, then log again.
        fs::write(&log, vec![b'x'; LOG_ROTATE_BYTES as usize]).expect("grow");
        logger.event(now, "after rotation");
        let current = fs::read_to_string(&log).expect("log");
        assert!(current.contains("after rotation"));
        assert!(fs::metadata(&log).expect("meta").len() < LOG_ROTATE_BYTES);
        assert_eq!(
            fs::metadata(logger.previous_path())
                .expect("previous")
                .len(),
            LOG_ROTATE_BYTES
        );
        // A second rotation replaces the previous file instead of adding one.
        fs::write(&log, vec![b'y'; LOG_ROTATE_BYTES as usize + 5]).expect("grow");
        logger.failed_item(now, "D-01", r"C:\fixture\file.tmp", "failed: 5");
        let names: Vec<_> = fs::read_dir(log.parent().expect("parent"))
            .expect("dir")
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(names.len(), 2);
        assert!(
            fs::read_to_string(&log)
                .expect("log")
                .contains(r"C:\fixture\file.tmp")
        );
    }

    #[test]
    fn delete_all_removes_the_known_files() {
        let tmp = TempDir::new("datafiles");
        let root = tmp.path().join("CleanCraft");
        let data = DataDir::new(&root);
        fs::create_dir_all(data.registry_undo_dir().join("x")).expect("dirs");
        fs::write(data.settings_file(), b"{}").expect("write");
        fs::write(data.stats_file(), b"{}").expect("write");
        Logger::new(&data).event(Utc::now(), "x");
        data.delete_all().expect("delete");
        assert!(!root.exists());
    }
}
