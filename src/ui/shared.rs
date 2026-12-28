//! What every page shares: the facts about the PC, settings, statistics,
//! the log, and messages for the window.

use std::path::Path;
use std::sync::Arc;

use chrono::Utc;

use super::app::Page;
use super::i18n::tr;
use super::texts;
use super::widgets::Tone;
use crate::engine::datafiles::Logger;
use crate::engine::demo::DEMO_ALIAS;
use crate::engine::quick::QuickReport;
use crate::engine::records::{self, FailedItem};
use crate::engine::settings::SettingsStore;
use crate::engine::stats::{RunRecord, StatsStore};
use crate::engine::system::System;

/// A message shown above the page until the user closes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// How it is coloured.
    pub tone: Tone,
    /// The text, already in the interface language.
    pub text: String,
}

impl Notice {
    /// A warning.
    pub fn warn(text: String) -> Notice {
        Notice {
            tone: Tone::Warn,
            text,
        }
    }

    /// Plain information.
    pub fn info(text: String) -> Notice {
        Notice {
            tone: Tone::Info,
            text,
        }
    }
}

/// State shared by all pages. Lives on the window thread.
pub struct Shared {
    /// The PC (or the demo fixture), shared with worker threads.
    pub system: Arc<System>,
    /// `settings.json` (F-04).
    pub settings: SettingsStore,
    /// `stats.json` (F-05).
    pub stats: StatsStore,
    /// `logs\cleancraft.log` (F-06).
    pub logger: Arc<Logger>,
    /// Messages above the page.
    pub notices: Vec<Notice>,
    /// Set by a page to open another page.
    pub navigate: Option<Page>,
    /// Set to show a quick-clean report on the quick-clean page; the flag
    /// says whether it came from the automatic clean-up.
    pub show_quick_report: Option<(QuickReport, bool)>,
    /// Set when language or theme changed and must be applied.
    pub appearance_changed: bool,
    /// Set to open the "Sites to keep" dialog on the browser page.
    pub open_keep_dialog: bool,
    /// Set to open the confirmation of "Delete all CleanCraft data".
    pub ask_delete_data: bool,
    /// Set after all CleanCraft data was deleted, so that lists read from
    /// the data folder are read again.
    pub data_deleted: bool,
    /// True while any scan or action runs anywhere; pages then start
    /// nothing new.
    pub busy: bool,
    demo_root: Option<String>,
}

impl Shared {
    /// Reads settings and statistics of `system`'s data folder.
    pub fn load(system: Arc<System>) -> Shared {
        let settings = SettingsStore::load(&system.data);
        let stats = StatsStore::load(&system.data);
        let logger = Arc::new(Logger::new(&system.data));
        let demo_root = system
            .demo_root()
            .map(|root| root.to_string_lossy().into_owned());
        Shared {
            system,
            settings,
            stats,
            logger,
            notices: Vec::new(),
            navigate: None,
            show_quick_report: None,
            appearance_changed: false,
            open_keep_dialog: false,
            ask_delete_data: false,
            data_deleted: false,
            busy: false,
            demo_root,
        }
    }

    /// A path, key or message of the PC as it is shown. In demo mode the
    /// fixture folder is replaced by a short alias, so that no folder name
    /// of the real PC is on screen.
    pub fn show(&self, text: &str) -> String {
        match &self.demo_root {
            Some(root) => replace_ignoring_case(text, root, DEMO_ALIAS),
            None => text.to_owned(),
        }
    }

    /// [`Shared::show`] for a path.
    pub fn show_path(&self, path: &Path) -> String {
        self.show(&path.to_string_lossy())
    }

    /// Saves the settings; a failure becomes a notice (F-03).
    pub fn save_settings(&mut self) {
        if let Err(error) = self.settings.save(&self.system.data) {
            let text = texts::error_text(&error);
            // Say it once, not after every change.
            if !self.notices.iter().any(|n| n.text == text) {
                self.notices.push(Notice::warn(text));
            }
        }
    }

    /// After a cleaning run: one record in the statistics (ST-01) and the
    /// log lines of F-06.
    pub fn record_run(&mut self, record: RunRecord, failed: &[FailedItem]) {
        let now = Utc::now();
        if self.stats.is_writable() {
            self.stats.record(record.clone());
            if let Err(error) = self.stats.save(&self.system.data) {
                self.notices.push(Notice::warn(texts::error_text(&error)));
            }
        }
        records::log_run(&self.logger, now, &record, failed);
    }

    /// The hover text of a start button that is disabled because something
    /// else is running.
    pub fn busy_hint() -> String {
        tr("Another task is still running.")
    }
}

/// What a user can do about rows that need administrator rights.
/// CleanCraft never elevates itself, so the hint names the way Windows
/// offers. Shown as the hover text of the header badge and as a line under
/// every list that has such rows.
pub fn administrator_hint() -> String {
    tr(
        "CleanCraft never asks for administrator rights itself. Rows marked “needs administrator rights” are left alone. To include them, close CleanCraft and start it again from the Start menu entry of the installed version, which starts it with administrator rights, or with “Run as administrator” from the right-click menu of its icon.",
    )
}

/// What is different while CleanCraft runs with administrator rights: the
/// hover text of the header badge then.
pub fn elevated_hint() -> String {
    tr(
        "CleanCraft is running with administrator rights, as it does when it is started from its Start menu entry. This way it can clean the locations of Windows that need these rights. It starts no other program except Windows Installer: other uninstallers are not started, folders are not opened and no .reg file is written.",
    )
}

/// Replaces every occurrence of `needle` in `text`, comparing without
/// regard to ASCII case (Windows paths).
pub fn replace_ignoring_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_owned();
    }
    let lower_text = text.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = lower_text
        .get(at..)
        .and_then(|rest| rest.find(&lower_needle))
    {
        let start = at + found;
        out.push_str(text.get(at..start).unwrap_or_default());
        out.push_str(with);
        at = start + needle.len();
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_alias_replaces_the_fixture_folder_in_any_case() {
        let root = r"C:\Temp\cleancraft-demo-0011";
        assert_eq!(
            replace_ignoring_case(
                r"c:\temp\CleanCraft-Demo-0011\Programs\a.exe",
                root,
                DEMO_ALIAS
            ),
            r"Demo:\Programs\a.exe"
        );
        assert_eq!(
            replace_ignoring_case(
                r#""C:\Temp\cleancraft-demo-0011\a.exe" "C:\Temp\cleancraft-demo-0011\b""#,
                root,
                DEMO_ALIAS
            ),
            r#""Demo:\a.exe" "Demo:\b""#
        );
        assert_eq!(
            replace_ignoring_case("nothing here", root, DEMO_ALIAS),
            "nothing here"
        );
        assert_eq!(
            replace_ignoring_case("Größe: 5", "", DEMO_ALIAS),
            "Größe: 5"
        );
        assert_eq!(
            replace_ignoring_case("Größe C:\\x und c:\\X", r"C:\x", "D"),
            "Größe D und D"
        );
    }
}
