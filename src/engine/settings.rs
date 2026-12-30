//! Settings (section 11) and their file (F-04).
//!
//! Implements the settings table of section 11 with its allowed values and
//! defaults, A-04 (when the automatic clean-up is due), A-06 (reset) and the
//! `settings.json` format of F-04. Values outside the allowed sets fall back
//! to the default when the file is read.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::common::{EngineError, format_utc, parse_utc};
use super::datafiles::{DataDir, Loaded, read_json, write_json_atomic};

const FORMAT: &str = "cleancraft-settings";
const VERSION: u64 = 1;

/// Allowed age limits for temporary files (D-01, D-02), in days.
pub const TEMP_AGE_CHOICES: [u32; 5] = [1, 3, 7, 14, 30];
/// Allowed age limits for error reports and logs (D-03, D-04, D-07).
pub const REPORT_AGE_CHOICES: [u32; 3] = [7, 30, 90];
/// Allowed age limits for dumps (D-05, D-06).
pub const DUMP_AGE_CHOICES: [u32; 3] = [1, 7, 30];
/// Allowed values for "Worktrees of AI coding tools unused for" (days, W-04).
pub const WORKTREE_AGE_CHOICES: [u32; 5] = [3, 7, 14, 30, 90];
/// Allowed retention periods for undo backups; `None` is "never".
pub const UNDO_RETENTION_CHOICES: [u32; 3] = [30, 90, 365];
/// Allowed automatic clean-up intervals, in days.
pub const AUTOMATIC_INTERVAL_CHOICES: [u32; 4] = [1, 7, 14, 30];
/// Allowed shredder method ids.
pub const SHREDDER_METHOD_CHOICES: [&str; 4] = ["M-1", "M-2", "M-3", "M-4"];

/// Interface language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the system language, else English.
    #[default]
    System,
    /// English.
    En,
    /// German.
    De,
}

/// Interface theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follow the system theme.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

/// The three age limits of the settings table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgeDays {
    /// Temporary files (D-01, D-02).
    pub temp: u32,
    /// Error reports and logs (D-03, D-04, D-07).
    pub reports_logs: u32,
    /// Dumps (D-05, D-06).
    pub dumps: u32,
}

impl Default for AgeDays {
    fn default() -> Self {
        AgeDays {
            temp: 7,
            reports_logs: 30,
            dumps: 7,
        }
    }
}

/// Automatic clean-up settings (A-01..A-04).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Automatic {
    /// Off by default (A-01).
    pub enabled: bool,
    /// Days between runs.
    pub interval_days: u32,
    /// When the last automatic run finished (A-04).
    pub last_run_utc: Option<String>,
}

impl Default for Automatic {
    fn default() -> Self {
        Automatic {
            enabled: false,
            interval_days: 7,
            last_run_utc: None,
        }
    }
}

/// All settings, in the shape of `settings.json` (F-04).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Settings {
    /// Interface language.
    #[serde(default)]
    pub language: Language,
    /// Interface theme.
    #[serde(default)]
    pub theme: Theme,
    /// "Use system title bar": Windows draws the title bar, not CleanCraft.
    /// Not part of the F-04 shape: the key is written only when it is
    /// turned on, so a file with the default keeps the documented shape.
    #[serde(default, skip_serializing_if = "is_false")]
    pub system_title_bar: bool,
    /// Age limits.
    #[serde(default)]
    pub age_days: AgeDays,
    /// Days without a change before a worktree of an AI coding tool counts
    /// as old (W-04). Written to the file only when it is not the default,
    /// so that a file without it keeps the shape of F-04.
    #[serde(
        default = "default_worktree_age",
        skip_serializing_if = "is_default_worktree_age"
    )]
    pub worktree_age_days: u32,
    /// Default shredder method, `M-1`..`M-4`.
    #[serde(default = "default_method")]
    pub shredder_method: String,
    /// Sites to keep (B-50..B-52). Empty after installation.
    #[serde(default)]
    pub keep_sites: Vec<String>,
    /// Extra Chromium user data folders added by hand (B-08).
    #[serde(default)]
    pub extra_browser_folders: Vec<String>,
    /// Delete undo backups older than this many days; `None` is "never".
    #[serde(default)]
    pub undo_retention_days: Option<u32>,
    /// Automatic clean-up.
    #[serde(default)]
    pub automatic: Automatic,
}

fn default_worktree_age() -> u32 {
    14
}

fn is_default_worktree_age(days: &u32) -> bool {
    *days == default_worktree_age()
}

fn default_method() -> String {
    String::from("M-1")
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Serialize)]
struct SettingsFile<'a> {
    format: &'static str,
    version: u64,
    #[serde(flatten)]
    settings: &'a Settings,
}

impl Settings {
    /// The defaults of the settings table. `shredder_method` is `M-1`.
    pub fn defaults() -> Settings {
        Settings {
            shredder_method: default_method(),
            worktree_age_days: default_worktree_age(),
            ..Settings::default()
        }
    }

    /// Replaces every value that is not in its allowed set by the default,
    /// and drops keep-list entries that fail validation (B-51).
    pub fn sanitize(&mut self) {
        let d = AgeDays::default();
        if !TEMP_AGE_CHOICES.contains(&self.age_days.temp) {
            self.age_days.temp = d.temp;
        }
        if !REPORT_AGE_CHOICES.contains(&self.age_days.reports_logs) {
            self.age_days.reports_logs = d.reports_logs;
        }
        if !DUMP_AGE_CHOICES.contains(&self.age_days.dumps) {
            self.age_days.dumps = d.dumps;
        }
        if !WORKTREE_AGE_CHOICES.contains(&self.worktree_age_days) {
            self.worktree_age_days = default_worktree_age();
        }
        if !SHREDDER_METHOD_CHOICES.contains(&self.shredder_method.as_str()) {
            self.shredder_method = default_method();
        }
        if let Some(days) = self.undo_retention_days
            && !UNDO_RETENTION_CHOICES.contains(&days)
        {
            self.undo_retention_days = None;
        }
        if !AUTOMATIC_INTERVAL_CHOICES.contains(&self.automatic.interval_days) {
            self.automatic.interval_days = Automatic::default().interval_days;
        }
        if let Some(text) = &self.automatic.last_run_utc
            && parse_utc(text).is_none()
        {
            self.automatic.last_run_utc = None;
        }
        let mut kept: Vec<String> = Vec::new();
        for entry in &self.keep_sites {
            if let Ok(host) = super::browser::keep::validate_keep_entry(entry)
                && !kept.contains(&host)
            {
                kept.push(host);
            }
        }
        self.keep_sites = kept;
        self.extra_browser_folders.retain(|f| !f.trim().is_empty());
    }

    /// Rule A-04: the automatic clean-up is due when it is enabled and
    /// `now − last run ≥ interval`, when there was no run yet, or when the
    /// clock is earlier than the stored time.
    pub fn automatic_due(&self, now: DateTime<Utc>) -> bool {
        if !self.automatic.enabled {
            return false;
        }
        let Some(last) = self.automatic.last_run_utc.as_deref().and_then(parse_utc) else {
            return true;
        };
        if now < last {
            return true;
        }
        now.signed_duration_since(last) >= Duration::days(i64::from(self.automatic.interval_days))
    }

    /// Stores the time an automatic run finished (A-04), including a run
    /// that removed nothing.
    pub fn record_automatic_run(&mut self, finished: DateTime<Utc>) {
        self.automatic.last_run_utc = Some(format_utc(finished));
    }
}

/// How the settings were obtained at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SettingsOrigin {
    /// Read from `settings.json`.
    File,
    /// No file yet; defaults are used.
    Defaults,
    /// The file has an unknown version. Defaults are used and the file will
    /// not be overwritten; the interface must say so (F-03).
    UnknownVersion,
    /// The file could not be read; defaults are used. The text says why.
    Damaged(String),
}

/// Settings together with the knowledge whether they may be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsStore {
    /// The current settings.
    pub settings: Settings,
    /// Where they came from.
    pub origin: SettingsOrigin,
}

impl SettingsStore {
    /// Reads `settings.json` from the data folder (F-03, F-04).
    pub fn load(data: &DataDir) -> SettingsStore {
        match read_json::<Settings>(&data.settings_file(), FORMAT, VERSION) {
            Loaded::Present(mut settings) => {
                settings.sanitize();
                SettingsStore {
                    settings,
                    origin: SettingsOrigin::File,
                }
            }
            Loaded::Missing => SettingsStore {
                settings: Settings::defaults(),
                origin: SettingsOrigin::Defaults,
            },
            Loaded::UnknownVersion => SettingsStore {
                settings: Settings::defaults(),
                origin: SettingsOrigin::UnknownVersion,
            },
            Loaded::Damaged(why) => SettingsStore {
                settings: Settings::defaults(),
                origin: SettingsOrigin::Damaged(why),
            },
        }
    }

    /// Writes the settings (F-03). Refused when the existing file has an
    /// unknown version.
    pub fn save(&mut self, data: &DataDir) -> Result<(), EngineError> {
        if self.origin == SettingsOrigin::UnknownVersion {
            return Err(EngineError::Refused(String::from(
                "The settings file was written by another version of CleanCraft and is left unchanged.",
            )));
        }
        self.settings.sanitize();
        write_json_atomic(
            &data.settings_file(),
            &SettingsFile {
                format: FORMAT,
                version: VERSION,
                settings: &self.settings,
            },
        )?;
        self.origin = SettingsOrigin::File;
        Ok(())
    }

    /// "Reset settings" (A-06): restores the defaults. Statistics and undo
    /// backups are not touched.
    pub fn reset(&mut self) {
        self.settings = Settings::defaults();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::TempDir;

    #[test]
    fn default_file_matches_the_documented_shape() {
        let tmp = TempDir::new("settings");
        let data = DataDir::new(tmp.path());
        let mut store = SettingsStore::load(&data);
        assert_eq!(store.origin, SettingsOrigin::Defaults);
        store.save(&data).expect("save");
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(data.settings_file()).expect("read"))
                .expect("json");
        let documented: serde_json::Value = serde_json::from_str(
            r#"{ "format": "cleancraft-settings", "version": 1, "language": "system",
                 "theme": "system", "age_days": { "temp": 7, "reports_logs": 30, "dumps": 7 },
                 "shredder_method": "M-1", "keep_sites": [], "extra_browser_folders": [],
                 "undo_retention_days": null,
                 "automatic": { "enabled": false, "interval_days": 7, "last_run_utc": null } }"#,
        )
        .expect("json");
        assert_eq!(written, documented);
    }

    #[test]
    fn round_trip_and_sanitising() {
        let tmp = TempDir::new("settings");
        let data = DataDir::new(tmp.path());
        let mut store = SettingsStore::load(&data);
        store.settings.language = Language::De;
        store.settings.age_days.temp = 14;
        store.settings.age_days.dumps = 5; // not an allowed value
        store.settings.shredder_method = String::from("DoD");
        store.settings.keep_sites = vec![
            "Example.COM".into(),
            "https://bad/".into(),
            "example.com".into(),
        ];
        store.settings.undo_retention_days = Some(90);
        store.settings.automatic.interval_days = 2;
        store.save(&data).expect("save");
        let again = SettingsStore::load(&data);
        assert_eq!(again.origin, SettingsOrigin::File);
        assert_eq!(again.settings.language, Language::De);
        assert_eq!(again.settings.age_days.temp, 14);
        assert_eq!(again.settings.age_days.dumps, AgeDays::default().dumps);
        assert_eq!(again.settings.shredder_method, "M-1");
        assert_eq!(again.settings.keep_sites, vec![String::from("example.com")]);
        assert_eq!(again.settings.undo_retention_days, Some(90));
        assert_eq!(
            again.settings.automatic.interval_days,
            Automatic::default().interval_days
        );
    }

    #[test]
    fn unknown_version_is_not_overwritten() {
        let tmp = TempDir::new("settings");
        let data = DataDir::new(tmp.path());
        let foreign = br#"{ "format": "cleancraft-settings", "version": 99, "future": true }"#;
        std::fs::write(data.settings_file(), foreign).expect("write");
        let mut store = SettingsStore::load(&data);
        assert_eq!(store.origin, SettingsOrigin::UnknownVersion);
        assert_eq!(store.settings, Settings::defaults());
        assert!(store.save(&data).is_err());
        assert_eq!(std::fs::read(data.settings_file()).expect("read"), foreign);
    }

    #[test]
    fn automatic_due_follows_a04() {
        let now = parse_utc("2026-12-27T10:00:00Z").expect("time");
        let mut s = Settings::defaults();
        assert!(!s.automatic_due(now), "off by default");
        s.automatic.enabled = true;
        assert!(s.automatic_due(now), "never ran");
        s.record_automatic_run(now);
        assert!(!s.automatic_due(now + Duration::days(6)));
        assert!(s.automatic_due(now + Duration::days(7)));
        assert!(
            s.automatic_due(now - Duration::hours(1)),
            "clock went backwards"
        );
        let mut store = SettingsStore {
            settings: s,
            origin: SettingsOrigin::File,
        };
        store.reset();
        assert_eq!(store.settings, Settings::defaults());
    }
}
