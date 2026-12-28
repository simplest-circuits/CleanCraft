//! Undo centre (section 9).
//!
//! Implements U-01 (the list of backup sets, built from every `backup.json`
//! and `manifest.json` below `undo\`), U-02 (restore entry by entry, through
//! R-23 and S-09), U-03 (sets are kept until the user deletes them; optional
//! retention) and U-04 (only registry and shortcut removals can be undone).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use super::common::{Control, EngineError, normalize_path_text, parse_utc};
use super::datafiles::{DataDir, Loaded};
use super::registry::backup::{self as regbackup, RestoreReport};
use super::registry::roots::RegRoots;
use super::shortcuts;
use super::win;

/// U-04, for the confirmation dialogs of the features that have no undo.
pub const NO_UNDO_NOTE: &str = "This cannot be undone. Only registry and shortcut removals can be put back from the undo centre.";

/// What a backup set holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BackupKind {
    /// `undo\registry\<id>` (R-20)
    Registry,
    /// `undo\shortcuts\<id>` (S-08)
    Shortcuts,
}

impl BackupKind {
    /// The kind as shown in the list.
    pub fn label(self) -> &'static str {
        match self {
            BackupKind::Registry => "registry",
            BackupKind::Shortcuts => "shortcuts",
        }
    }
}

/// The state shown in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BackupState {
    /// Nothing has been restored.
    Complete,
    /// Some entries have been restored.
    PartlyRestored,
    /// Every entry that was removed has been restored.
    Restored,
    /// The description file cannot be read; the set can only be opened in
    /// the folder view.
    Damaged,
}

impl BackupState {
    /// The state as shown in the list.
    pub fn label(self) -> &'static str {
        match self {
            BackupState::Complete => "complete",
            BackupState::PartlyRestored => "partly restored",
            BackupState::Restored => "restored",
            BackupState::Damaged => "damaged",
        }
    }
}

/// One entry of a backup set, for the detail view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UndoEntry {
    /// Entry number.
    pub n: u32,
    /// The registry key (with value name) or the shortcut's original path.
    pub label: String,
    /// What the removal did.
    pub result: String,
    /// True if the entry was removed and has not been put back.
    pub can_restore: bool,
    /// True once the entry has been put back.
    pub restored: bool,
    /// What the last restore attempt did.
    pub restore_result: Option<String>,
}

/// One backup set in the list (U-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupSet {
    /// Registry or shortcuts.
    pub kind: BackupKind,
    /// The id, which is the folder name.
    pub id: String,
    /// The folder ("Open folder").
    pub dir: PathBuf,
    /// Creation time in UTC as stored; `None` for a damaged set.
    pub created_utc: Option<String>,
    /// The state.
    pub state: BackupState,
    /// The entries; empty for a damaged set.
    pub entries: Vec<UndoEntry>,
}

fn state_of(entries: &[UndoEntry]) -> BackupState {
    let restored = entries.iter().filter(|e| e.restored).count();
    let open = entries.iter().filter(|e| e.can_restore).count();
    match (restored, open) {
        (0, _) => BackupState::Complete,
        (_, 0) => BackupState::Restored,
        _ => BackupState::PartlyRestored,
    }
}

fn registry_set(id: String, dir: PathBuf) -> BackupSet {
    match regbackup::load_backup(&dir) {
        Loaded::Present(backup) => {
            let entries: Vec<UndoEntry> = backup
                .entries
                .iter()
                .map(|e| UndoEntry {
                    n: e.n,
                    label: match &e.value {
                        Some(value) if value.name.is_empty() => {
                            format!("{}\\{} — (Default)", e.hive.short_name(), e.path)
                        }
                        Some(value) => {
                            format!("{}\\{} — {}", e.hive.short_name(), e.path, value.name)
                        }
                        None => format!("{}\\{}", e.hive.short_name(), e.path),
                    },
                    result: e.result.clone(),
                    can_restore: e.result == regbackup::RESULT_REMOVED && !e.restored,
                    restored: e.restored,
                    restore_result: e.restore_result.clone(),
                })
                .collect();
            BackupSet {
                kind: BackupKind::Registry,
                id,
                dir,
                created_utc: Some(backup.created_utc),
                state: state_of(&entries),
                entries,
            }
        }
        _ => damaged(BackupKind::Registry, id, dir),
    }
}

fn shortcut_set(id: String, dir: PathBuf) -> BackupSet {
    match shortcuts::load_manifest(&dir) {
        Loaded::Present(manifest) => {
            let entries: Vec<UndoEntry> = manifest
                .entries
                .iter()
                .map(|e| UndoEntry {
                    n: e.n,
                    label: e.original_path.clone(),
                    result: e.result.clone(),
                    can_restore: shortcuts::is_restorable(&dir, e),
                    restored: e.restored,
                    restore_result: e.restore_result.clone(),
                })
                .collect();
            BackupSet {
                kind: BackupKind::Shortcuts,
                id,
                dir,
                created_utc: Some(manifest.created_utc),
                state: state_of(&entries),
                entries,
            }
        }
        _ => damaged(BackupKind::Shortcuts, id, dir),
    }
}

fn damaged(kind: BackupKind, id: String, dir: PathBuf) -> BackupSet {
    BackupSet {
        kind,
        id,
        dir,
        created_utc: None,
        state: BackupState::Damaged,
        entries: Vec::new(),
    }
}

fn set_folders(parent: &Path) -> Vec<(String, PathBuf)> {
    win::fs::read_dir(parent)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.is_dir() && !e.is_reparse())
        .map(|e| (e.name.to_string_lossy().into_owned(), parent.join(&e.name)))
        .collect()
}

/// Lists all backup sets, newest first (U-01).
pub fn list_backup_sets(data: &DataDir) -> Vec<BackupSet> {
    let mut sets: Vec<BackupSet> = Vec::new();
    for (id, dir) in set_folders(&data.registry_undo_dir()) {
        sets.push(registry_set(id, dir));
    }
    for (id, dir) in set_folders(&data.shortcut_undo_dir()) {
        sets.push(shortcut_set(id, dir));
    }
    // The id starts with the UTC time, so it sorts by age.
    sets.sort_by(|a, b| b.id.cmp(&a.id));
    sets
}

/// Restores entries of a backup set (U-02): all of them, or only the entry
/// numbers in `only`. Restoring registry entries under `HKEY_LOCAL_MACHINE`
/// needs elevation (R-23).
pub fn restore_set(
    set: &BackupSet,
    only: Option<&[u32]>,
    roots: &RegRoots,
    elevated: bool,
    notify_associations_changed: &dyn Fn(),
    control: &mut Control<'_>,
) -> Result<RestoreReport, EngineError> {
    match set.kind {
        BackupKind::Registry => regbackup::restore_backup(
            roots,
            elevated,
            &set.dir,
            only,
            notify_associations_changed,
            control,
        ),
        BackupKind::Shortcuts => shortcuts::restore_shortcuts(&set.dir, only, control),
    }
}

/// True if `dir` is a backup-set folder directly inside one of the two undo
/// folders of this data folder.
fn is_set_folder(data: &DataDir, dir: &Path) -> bool {
    let Some(parent) = dir.parent() else {
        return false;
    };
    let parent = normalize_path_text(&parent.to_string_lossy());
    let inside = [data.registry_undo_dir(), data.shortcut_undo_dir()]
        .iter()
        .any(|undo| normalize_path_text(&undo.to_string_lossy()) == parent);
    inside
        && dir.file_name().is_some()
        && win::fs::file_info(dir).is_ok_and(|info| {
            info.attributes & win::fs::ATTR_DIRECTORY != 0
                && info.attributes & win::fs::ATTR_REPARSE_POINT == 0
        })
}

/// Deletes a backup set for good ("Delete backup", after the user's
/// confirmation). What it held can no longer be restored.
pub fn delete_backup_set(data: &DataDir, set: &BackupSet) -> Result<(), EngineError> {
    if !is_set_folder(data, &set.dir) {
        return Err(EngineError::Refused(String::from(
            "This folder is not a backup set of CleanCraft.",
        )));
    }
    std::fs::remove_dir_all(&set.dir).map_err(|e| EngineError::io("deleting the backup", &e))
}

/// U-03: deletes the sets that are older than `days` days, if the setting is
/// on (`None` means "never", the default). Sets that cannot be read are
/// never deleted this way. Returns the number of sets deleted.
pub fn apply_retention(data: &DataDir, days: Option<u32>, now: DateTime<Utc>) -> u64 {
    let Some(days) = days else {
        return 0;
    };
    let Some(cutoff) = now.checked_sub_signed(Duration::days(i64::from(days))) else {
        return 0;
    };
    let mut deleted = 0;
    for set in list_backup_sets(data) {
        let old = set
            .created_utc
            .as_deref()
            .and_then(parse_utc)
            .is_some_and(|created| created < cutoff);
        if old && delete_backup_set(data, &set).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::common::ItemOutcome;
    use crate::engine::registry::backup::{RemovalContext, remove_entries};
    use crate::engine::registry::tests::Fixture as RegFixture;
    use crate::engine::shortcuts::tests::Fixture as LinkFixture;
    use crate::engine::shortcuts::{remove_shortcuts, scan_shortcuts};
    use crate::engine::testutil::{with_control, write_file};
    use chrono::TimeZone;

    fn registry_run(f: &RegFixture, data: &DataDir, now: DateTime<Utc>) -> PathBuf {
        let scan = f.scan();
        let system_dir = f.tmp.path().join("no-system-folder");
        let context = RemovalContext {
            data,
            now,
            account: "a",
            system_dir: &system_dir,
            notify_associations_changed: &|| {},
        };
        let report = with_control(|c| remove_entries(&f.env(true), &scan.entries, &context, c))
            .expect("remove");
        assert!(
            report
                .results
                .iter()
                .all(|r| r.outcome == Some(ItemOutcome::Removed))
        );
        report.backup_dir
    }

    #[test]
    fn u01_list_shows_both_kinds_newest_first_with_states() {
        let reg = RegFixture::new();
        reg.populate();
        let links = LinkFixture::new();
        links.link(&links.desktop.join("Old.lnk"), &links.gone);
        let data = DataDir::new(reg.tmp.path().join("data"));
        assert!(list_backup_sets(&data).is_empty());

        let older = Utc
            .with_ymd_and_hms(2026, 3, 1, 8, 0, 0)
            .single()
            .expect("time");
        let newer = Utc
            .with_ymd_and_hms(2026, 6, 1, 8, 0, 0)
            .single()
            .expect("time");
        let registry_dir = registry_run(&reg, &data, older);
        let scan = with_control(|c| scan_shortcuts(&links.env(true), c));
        let removal =
            with_control(|c| remove_shortcuts(&links.env(true), &scan.shortcuts, &data, newer, c))
                .expect("remove");
        // A folder whose description cannot be parsed.
        write_file(
            &data
                .registry_undo_dir()
                .join("20260101-000000-zzzz")
                .join("backup.json"),
            b"{",
        );

        let sets = list_backup_sets(&data);
        let kinds: Vec<(BackupKind, BackupState)> =
            sets.iter().map(|s| (s.kind, s.state)).collect();
        assert_eq!(
            kinds,
            [
                (BackupKind::Shortcuts, BackupState::Complete),
                (BackupKind::Registry, BackupState::Complete),
                (BackupKind::Registry, BackupState::Damaged),
            ]
        );
        assert_eq!(sets[0].dir, removal.backup_dir);
        assert_eq!(sets[1].dir, registry_dir);
        assert_eq!(sets[1].created_utc.as_deref(), Some("2026-03-01T08:00:00Z"));
        assert!(sets[1].entries.iter().all(|e| e.can_restore && !e.restored));
        assert!(
            sets[1]
                .entries
                .iter()
                .any(|e| e.label.ends_with("— (Default)"))
        );
        assert!(sets[2].entries.is_empty());

        // U-02: restore selected, then all; the state follows.
        let first = sets[1].entries[0].n;
        let report =
            with_control(|c| restore_set(&sets[1], Some(&[first]), &reg.roots, true, &|| {}, c))
                .expect("restore");
        assert_eq!(report.restored, 1);
        let sets = list_backup_sets(&data);
        assert_eq!(sets[1].state, BackupState::PartlyRestored);
        assert_eq!(
            sets[1].entries[0].restore_result.as_deref(),
            Some("restored")
        );
        with_control(|c| restore_set(&sets[1], None, &reg.roots, true, &|| {}, c))
            .expect("restore");
        with_control(|c| restore_set(&sets[0], None, &reg.roots, true, &|| {}, c))
            .expect("restore");
        let sets = list_backup_sets(&data);
        assert_eq!(sets[0].state, BackupState::Restored);
        assert_eq!(sets[1].state, BackupState::Restored);
        assert!(links.desktop.join("Old.lnk").is_file());
        // A damaged set cannot be restored.
        assert!(
            with_control(|c| restore_set(&sets[2], None, &reg.roots, true, &|| {}, c)).is_err()
        );

        // "Delete backup".
        delete_backup_set(&data, &sets[0]).expect("delete");
        assert!(!sets[0].dir.exists());
        assert_eq!(list_backup_sets(&data).len(), 2);
    }

    #[test]
    fn delete_refuses_folders_that_are_not_backup_sets() {
        let reg = RegFixture::new();
        let data = DataDir::new(reg.tmp.path().join("data"));
        let elsewhere = reg.tmp.path().join("elsewhere");
        write_file(&elsewhere.join("keep.txt"), b"x");
        std::fs::create_dir_all(data.registry_undo_dir()).expect("dir");
        let fake = |dir: PathBuf| BackupSet {
            kind: BackupKind::Registry,
            id: String::from("x"),
            dir,
            created_utc: None,
            state: BackupState::Damaged,
            entries: Vec::new(),
        };
        for dir in [
            elsewhere.clone(),
            data.registry_undo_dir(),
            data.root().to_path_buf(),
            data.registry_undo_dir()
                .join("..")
                .join("..")
                .join("..")
                .join("elsewhere"),
            data.registry_undo_dir().join("missing"),
        ] {
            assert!(delete_backup_set(&data, &fake(dir)).is_err());
        }
        assert!(elsewhere.join("keep.txt").is_file());
        assert!(data.registry_undo_dir().is_dir());
    }

    #[test]
    fn u03_retention_is_off_by_default_and_spares_damaged_sets() {
        let reg = RegFixture::new();
        reg.populate();
        let data = DataDir::new(reg.tmp.path().join("data"));
        let now = Utc
            .with_ymd_and_hms(2026, 12, 27, 10, 0, 0)
            .single()
            .expect("time");
        let old_dir = registry_run(&reg, &data, now - Duration::days(100));
        reg.populate();
        let recent_dir = registry_run(&reg, &data, now - Duration::days(10));
        write_file(
            &data
                .registry_undo_dir()
                .join("20200101-000000-zzzz")
                .join("backup.json"),
            b"{",
        );

        assert_eq!(apply_retention(&data, None, now), 0);
        assert_eq!(list_backup_sets(&data).len(), 3);
        assert_eq!(apply_retention(&data, Some(365), now), 0);
        assert_eq!(apply_retention(&data, Some(90), now), 1);
        assert!(!old_dir.exists());
        assert!(recent_dir.exists());
        let left = list_backup_sets(&data);
        assert_eq!(left.len(), 2);
        assert!(left.iter().any(|s| s.state == BackupState::Damaged));
    }
}
