//! Registry backup, removal and restore.
//!
//! Implements R-07..R-09 (who may remove, removal order, how keys and values
//! are deleted), R-20..R-22 (backup set, `backup.json`, `reg.exe export`),
//! R-23 (restore), R-25 (optional restore point) and the
//! `SHChangeNotify` call of R-14.
//!
//! Removal order (R-08): the backup is written and read back before anything
//! is deleted; each entry is read again and tested again immediately before
//! its deletion; each result is written to the backup file.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::roots::{LogicalHive, RegBase, RegRoots, RegView};
use super::{
    RegAction, RegCategory, RegEntry, RegistryEnv, SavedSubkey, SavedTree, SavedValue, Snapshot,
    from_hex, recheck,
};
use crate::engine::common::{Control, EngineError, ItemOutcome, Progress, Stage, format_utc};
use crate::engine::datafiles::{DataDir, Loaded, read_json, write_json_atomic};
use crate::engine::win;
use crate::engine::win::registry::{
    ACCESS_CREATE_SUB_KEY, ACCESS_DELETE, ACCESS_QUERY_VALUE, ACCESS_SCAN, ACCESS_SET_VALUE, Key,
};

/// `"format"` of `backup.json`.
pub const FORMAT: &str = "cleancraft-registry-backup";
/// `"version"` of `backup.json`.
pub const VERSION: u64 = 1;
/// File name of the backup description inside a backup set.
pub const BACKUP_FILE: &str = "backup.json";
/// Description of the optional restore point (R-25).
pub const RESTORE_POINT_DESCRIPTION: &str = "CleanCraft registry clean-up";

/// `result` of an entry that has not been processed yet.
pub const RESULT_PENDING: &str = "pending";
/// `result` of an entry that was removed.
pub const RESULT_REMOVED: &str = "removed";
/// `result` of an entry the run did not reach (cancelled).
pub const RESULT_NOT_REMOVED: &str = "not removed";
/// `restore_result` of a restored entry.
pub const RESTORE_DONE: &str = "restored";
/// `restore_result` when the key or value exists again (R-23).
pub const RESTORE_EXISTS: &str = "exists again — not overwritten";
/// `restore_result` when elevation is missing (R-23).
pub const RESTORE_NEEDS_ADMIN: &str = "needs administrator rights";

/// The note of a deleted key when CleanCraft runs elevated: `reg.exe` is not
/// started then, because a program started by an elevated process is
/// elevated too, and only `msiexec.exe` may be (rule 3 of ArtCraft's process
/// rules; see "Amendments" at the end of the specification).
pub const NO_REG_FILE_ELEVATED: &str = "No .reg file was written: CleanCraft is running with administrator rights and then starts no other program. The backup itself is complete.";

/// How long `reg.exe export` may take per key.
const EXPORT_TIMEOUT_MS: u32 = 60_000;

/// One entry of `backup.json` (R-21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupEntry {
    /// Entry number, starting at 1.
    pub n: u32,
    /// Rule id of the category, for example `R-10`.
    pub rule: String,
    /// `delete_key` or `delete_value`.
    pub action: RegAction,
    /// `HKLM` or `HKCU`.
    pub hive: LogicalHive,
    /// 64 or 32.
    pub view: RegView,
    /// Key path below the hive.
    pub path: String,
    /// For deleted keys in the default view: the `.reg` file written by
    /// `reg.exe`, relative to the backup folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reg_file: Option<String>,
    /// For `delete_key`: the key's content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<SavedTree>,
    /// For `delete_value`: the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<SavedValue>,
    /// What the removal did: `pending`, `removed`, `not removed` or one of
    /// the texts of rule G-20.
    pub result: String,
    /// True once the entry has been put back.
    pub restored: bool,
    /// What the last restore attempt did (U-02).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_result: Option<String>,
}

/// The content of `backup.json` (R-21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryBackup {
    /// Always [`FORMAT`].
    pub format: String,
    /// Always [`VERSION`].
    pub version: u64,
    /// The backup id, which is also the folder name (R-20).
    pub id: String,
    /// Creation time in UTC.
    pub created_utc: String,
    /// The account whose registry was changed.
    pub account: String,
    /// Whether the program was elevated.
    pub elevated: bool,
    /// The entries.
    pub entries: Vec<BackupEntry>,
}

/// Reads the `backup.json` of a backup set.
pub fn load_backup(set_dir: &Path) -> Loaded<RegistryBackup> {
    read_json(&set_dir.join(BACKUP_FILE), FORMAT, VERSION)
}

/// Makes a backup id: UTC time `YYYYMMDD-HHMMSS` plus four random hex digits
/// (R-20).
pub fn new_backup_id(now: DateTime<Utc>) -> Result<String, EngineError> {
    let mut random = [0u8; 2];
    win::random::fill_random(&mut random)
        .map_err(|code| EngineError::windows("creating a backup id", code))?;
    Ok(format!(
        "{}-{:02x}{:02x}",
        now.format("%Y%m%d-%H%M%S"),
        random[0],
        random[1]
    ))
}

/// Creates a new, empty backup folder below `parent` and returns its id and
/// path.
pub(crate) fn create_backup_folder(
    parent: &Path,
    now: DateTime<Utc>,
) -> Result<(String, PathBuf), EngineError> {
    std::fs::create_dir_all(parent).map_err(|e| EngineError::io("creating the undo folder", &e))?;
    let mut last_error = None;
    for _ in 0..8 {
        let id = new_backup_id(now)?;
        let dir = parent.join(&id);
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last_error = Some(e),
            Err(e) => return Err(EngineError::io("creating the backup folder", &e)),
        }
    }
    Err(match last_error {
        Some(e) => EngineError::io("creating the backup folder", &e),
        None => EngineError::Refused(String::from("no backup folder could be created")),
    })
}

/// What a removal run needs besides the registry itself.
pub struct RemovalContext<'a> {
    /// CleanCraft's data folder; the backup set is written below it.
    pub data: &'a DataDir,
    /// The current time, for the backup id.
    pub now: DateTime<Utc>,
    /// The account shown in the header (G-04), recorded in the backup.
    pub account: &'a str,
    /// `FOLDERID_System`; `reg.exe` is started from here by full path (R-22).
    pub system_dir: &'a Path,
    /// Called once after a fix in category R-14
    /// (`SHChangeNotify(SHCNE_ASSOCCHANGED)`).
    pub notify_associations_changed: &'a dyn Fn(),
}

/// The result of one entry of a removal run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegItemResult {
    /// Entry number in the backup.
    pub n: u32,
    /// The category.
    pub category: RegCategory,
    /// The key, for display.
    pub key: String,
    /// The value name, for display; empty for keys.
    pub value: String,
    /// The result; `None` if the run was cancelled before this entry.
    pub outcome: Option<ItemOutcome>,
    /// A note for the row, for example that no `.reg` file could be written.
    pub note: Option<String>,
}

/// The result of a removal run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RemovalReport {
    /// The id of the backup set that was written.
    pub backup_id: String,
    /// The folder of the backup set.
    pub backup_dir: PathBuf,
    /// One result per entry, in the order given.
    pub results: Vec<RegItemResult>,
    /// Number of entries removed.
    pub removed: u64,
    /// Number of entries skipped or failed.
    pub skipped: u64,
    /// True if the run was cancelled.
    pub cancelled: bool,
}

/// Runs `reg.exe export` for one key (R-22). Returns a note when no file
/// was written. `reg.exe` is started by its full path from `FOLDERID_System`
/// and without a console window; its result is the row's note. Never called
/// while CleanCraft runs elevated.
fn export_key(system_dir: &Path, base: &RegBase, path: &str, file: &Path) -> Result<(), String> {
    let key = base.reg_exe_path(path);
    let file_text = file.to_string_lossy();
    // The command line cannot carry a quotation mark inside an argument.
    if key.contains('"') || file_text.contains('"') {
        return Err(String::from(
            "No .reg file was written: the key name contains a quotation mark.",
        ));
    }
    let reg_exe = system_dir.join("reg.exe");
    let command = format!(
        "\"{}\" export \"{key}\" \"{file_text}\" /y",
        reg_exe.display()
    );
    let failed = |why: String| format!("No .reg file was written: {why}.");
    let process = win::process::spawn_command_line_hidden(&command).map_err(|code| {
        failed(format!(
            "reg.exe could not be started (Windows error {code})"
        ))
    })?;
    match process.wait(EXPORT_TIMEOUT_MS) {
        Ok(Some(0)) if file.is_file() => Ok(()),
        Ok(Some(code)) => Err(failed(format!("reg.exe ended with code {code}"))),
        Ok(None) => Err(failed(String::from("reg.exe did not finish in time"))),
        Err(code) => Err(failed(format!("Windows error {code}"))),
    }
}

fn delete_value(base: &RegBase, entry: &RegEntry) -> Result<(), u32> {
    let name = entry
        .value_name
        .as_deref()
        .ok_or(win::ERROR_INVALID_PARAMETER)?;
    // R-09: KEY_SET_VALUE is all that deleting a value needs.
    Key::open(
        base.hive,
        &base.full_path(&entry.path),
        entry.view.win(),
        ACCESS_SET_VALUE,
    )?
    .delete_value(name)
}

fn delete_key(base: &RegBase, entry: &RegEntry) -> Result<(), u32> {
    let (parent, name) = entry
        .path
        .rsplit_once('\\')
        .ok_or(win::ERROR_INVALID_PARAMETER)?;
    if name.is_empty() {
        return Err(win::ERROR_INVALID_PARAMETER);
    }
    // R-09: RegDeleteTreeW on the key, then RegDeleteKeyExW with the view
    // flag. DELETE plus the scanning rights; RegDeleteTreeW also needs
    // KEY_SET_VALUE when the key has values.
    Key::open(
        base.hive,
        &base.full_path(&entry.path),
        entry.view.win(),
        ACCESS_DELETE | ACCESS_SCAN | ACCESS_SET_VALUE,
    )?
    .delete_contents()?;
    Key::open(
        base.hive,
        &base.full_path(parent),
        entry.view.win(),
        ACCESS_QUERY_VALUE,
    )?
    .delete_subkey(name, entry.view.win())
}

fn outcome_of(code: u32) -> ItemOutcome {
    match code {
        win::ERROR_ACCESS_DENIED => ItemOutcome::SkippedAccessDenied,
        win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND => ItemOutcome::SkippedChanged,
        other => ItemOutcome::Failed(other),
    }
}

/// Removes the given entries (the ones the user ticked) under rule R-08.
///
/// Returns an error, with nothing removed, if the backup cannot be written
/// and read back. Entries under `HKEY_LOCAL_MACHINE` are skipped with
/// "access denied" when the program is not elevated (R-07).
pub fn remove_entries(
    env: &RegistryEnv<'_>,
    entries: &[RegEntry],
    context: &RemovalContext<'_>,
    control: &mut Control<'_>,
) -> Result<RemovalReport, EngineError> {
    if entries.is_empty() {
        return Err(EngineError::Refused(String::from(
            "No registry entry was selected.",
        )));
    }
    // Step 1: the backup.
    let (id, dir) = create_backup_folder(&context.data.registry_undo_dir(), context.now)?;
    let mut notes: Vec<Option<String>> = vec![None; entries.len()];
    let mut backup = RegistryBackup {
        format: FORMAT.to_owned(),
        version: VERSION,
        id: id.clone(),
        created_utc: format_utc(context.now),
        account: context.account.to_owned(),
        elevated: env.elevated,
        entries: Vec::with_capacity(entries.len()),
    };
    for (index, entry) in entries.iter().enumerate() {
        let n = index as u32 + 1;
        let (tree, value) = match &entry.snapshot {
            Snapshot::Key(tree) => (Some(tree.clone()), None),
            Snapshot::Value(value) => (None, Some(value.clone())),
        };
        let mut reg_file = None;
        // R-22: only keys, only the default view, and only keys this run may
        // delete at all.
        let may_remove = entry.hive != LogicalHive::Hklm || env.elevated;
        let wants_reg_file =
            entry.action == RegAction::DeleteKey && !entry.view.is_32bit() && may_remove;
        if wants_reg_file && env.elevated {
            // Elevated: no other program is started. The JSON snapshot
            // below is written and read back as always.
            if let Some(slot) = notes.get_mut(index) {
                *slot = Some(NO_REG_FILE_ELEVATED.to_owned());
            }
        } else if wants_reg_file {
            let relative = format!("keys/{n}.reg");
            let keys_dir = dir.join("keys");
            let exported = std::fs::create_dir_all(&keys_dir)
                .map_err(|e| format!("No .reg file was written: {e}."))
                .and_then(|()| {
                    export_key(
                        context.system_dir,
                        env.roots.base(entry.hive),
                        &entry.path,
                        &keys_dir.join(format!("{n}.reg")),
                    )
                });
            match exported {
                Ok(()) => reg_file = Some(relative),
                Err(note) => {
                    if let Some(slot) = notes.get_mut(index) {
                        *slot = Some(note);
                    }
                }
            }
        }
        backup.entries.push(BackupEntry {
            n,
            rule: entry.category.rule().to_owned(),
            action: entry.action,
            hive: entry.hive,
            view: entry.view,
            path: entry.path.clone(),
            reg_file,
            tree,
            value,
            result: RESULT_PENDING.to_owned(),
            restored: false,
            restore_result: None,
        });
    }
    let file = dir.join(BACKUP_FILE);
    write_json_atomic(&file, &backup)?;
    match read_json::<RegistryBackup>(&file, FORMAT, VERSION) {
        Loaded::Present(read_back) if read_back == backup => {}
        _ => {
            return Err(EngineError::Refused(String::from(
                "The backup could not be read back, so nothing was removed.",
            )));
        }
    }

    // Steps 3 to 5, entry by entry.
    let mut report = RemovalReport {
        backup_id: id,
        backup_dir: dir,
        results: Vec::with_capacity(entries.len()),
        removed: 0,
        skipped: 0,
        cancelled: false,
    };
    let mut associations_changed = false;
    let total = entries.len() as u64;
    for (index, entry) in entries.iter().enumerate() {
        let n = index as u32 + 1;
        let outcome = if report.cancelled || control.cancelled() {
            report.cancelled = true;
            None
        } else {
            control.report(&Progress::items(
                Stage::Cleaning,
                entry.category.rule(),
                index as u64,
                Some(total),
            ));
            let base = env.roots.base(entry.hive);
            Some(if entry.hive == LogicalHive::Hklm && !env.elevated {
                ItemOutcome::SkippedAccessDenied
            } else if recheck(env, entry).as_ref() != Some(entry) {
                // Changed, gone, or no longer broken.
                ItemOutcome::SkippedChanged
            } else {
                let deleted = match entry.action {
                    RegAction::DeleteValue => delete_value(base, entry),
                    RegAction::DeleteKey => delete_key(base, entry),
                };
                match deleted {
                    Ok(()) => ItemOutcome::Removed,
                    Err(code) => outcome_of(code),
                }
            })
        };
        match outcome {
            Some(ItemOutcome::Removed) => {
                report.removed += 1;
                associations_changed |= entry.category == RegCategory::UserFileAssociations;
            }
            Some(_) => report.skipped += 1,
            None => {}
        }
        let mut note = notes.get(index).cloned().flatten();
        if let Some(saved) = backup.entries.get_mut(index) {
            saved.result = match outcome {
                Some(o) => o.to_string(),
                None => RESULT_NOT_REMOVED.to_owned(),
            };
            // Step 5: record the result in the backup file.
            if let Err(e) = write_json_atomic(&file, &backup) {
                note = Some(format!(
                    "The result could not be recorded in the backup: {e}."
                ));
            }
        }
        report.results.push(RegItemResult {
            n,
            category: entry.category,
            key: entry.key_display(),
            value: entry.value_display(),
            outcome,
            note,
        });
    }
    if associations_changed {
        (context.notify_associations_changed)();
    }
    Ok(report)
}

/// The system call behind the optional restore point (R-25). The real
/// implementation is in [`crate::engine::system`].
pub trait RestorePoints {
    /// `SRSetRestorePointW` with `BEGIN_SYSTEM_CHANGE` and
    /// `MODIFY_SETTINGS`; returns the sequence number.
    fn begin(&self, description: &str) -> Result<i64, u32>;
    /// `SRSetRestorePointW` with `END_SYSTEM_CHANGE`.
    fn end(&self, sequence_number: i64) -> Result<(), u32>;
}

/// An open restore point; pass it to [`end_restore_point`] after the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OpenRestorePoint {
    /// The sequence number Windows returned.
    pub sequence_number: i64,
}

/// Starts the optional restore point (R-25). Only offered when elevated.
/// On failure the text is ready for display; the user may then continue
/// without a restore point or cancel.
///
/// Windows does not report when it skips the creation because another
/// restore point was made in the last 24 hours; the call then succeeds.
pub fn begin_restore_point(
    points: &dyn RestorePoints,
    elevated: bool,
) -> Result<OpenRestorePoint, String> {
    if !elevated {
        return Err(String::from(
            "No restore point was created: administrator rights are needed.",
        ));
    }
    points
        .begin(RESTORE_POINT_DESCRIPTION)
        .map(|sequence_number| OpenRestorePoint { sequence_number })
        .map_err(|code| {
            let reason = match code {
                win::ERROR_MOD_NOT_FOUND | win::ERROR_PROC_NOT_FOUND => {
                    String::from("System Restore is not available on this edition of Windows")
                }
                win::ERROR_ACCESS_DENIED => String::from("access was denied"),
                1058 => String::from("System Restore is turned off"),
                other => format!("Windows error {other}"),
            };
            format!("No restore point was created: {reason}.")
        })
}

/// Ends the change started by [`begin_restore_point`].
pub fn end_restore_point(points: &dyn RestorePoints, open: OpenRestorePoint) {
    // Nothing useful can be done if ending fails; the restore point exists.
    let _ = points.end(open.sequence_number);
}

/// The result of restoring one entry (R-23, U-02).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreItem {
    /// Entry number in the backup.
    pub n: u32,
    /// The registry key, or the shortcut's original path, for display.
    pub label: String,
    /// True if the entry is back in place.
    pub restored: bool,
    /// What happened, for display.
    pub result: String,
}

/// The result of a restore run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    /// One item per entry that was attempted.
    pub items: Vec<RestoreItem>,
    /// Number of entries put back.
    pub restored: u64,
    /// True if the run was cancelled.
    pub cancelled: bool,
}

fn write_values(key: &Key, values: &[SavedValue]) -> Result<(), u32> {
    for value in values {
        let data = from_hex(&value.data_hex).ok_or(win::ERROR_INVALID_PARAMETER)?;
        key.set_value(&value.name, value.kind, &data)?;
    }
    Ok(())
}

fn write_subkeys(
    base: &RegBase,
    path: &str,
    view: RegView,
    subkeys: &[SavedSubkey],
) -> Result<(), u32> {
    for sub in subkeys {
        let sub_path = format!("{path}\\{}", sub.name);
        let (key, _) = Key::create(
            base.hive,
            &base.full_path(&sub_path),
            view.win(),
            ACCESS_SET_VALUE | ACCESS_CREATE_SUB_KEY,
        )?;
        write_values(&key, &sub.values)?;
        write_subkeys(base, &sub_path, view, &sub.subkeys)?;
    }
    Ok(())
}

fn all_hex_valid(tree: &SavedTree) -> bool {
    fn subs(list: &[SavedSubkey]) -> bool {
        list.iter()
            .all(|s| s.values.iter().all(|v| from_hex(&v.data_hex).is_some()) && subs(&s.subkeys))
    }
    tree.values.iter().all(|v| from_hex(&v.data_hex).is_some()) && subs(&tree.subkeys)
}

/// Restores one entry (R-23). Returns `Ok(true)` when it was written,
/// `Ok(false)` when the key or value exists again.
fn restore_entry(roots: &RegRoots, entry: &BackupEntry) -> Result<bool, u32> {
    let base = roots.base(entry.hive);
    let full = base.full_path(&entry.path);
    match entry.action {
        RegAction::DeleteValue => {
            let value = entry.value.as_ref().ok_or(win::ERROR_INVALID_PARAMETER)?;
            let data = from_hex(&value.data_hex).ok_or(win::ERROR_INVALID_PARAMETER)?;
            // The key is created if it is missing.
            let (key, _) = Key::create(
                base.hive,
                &full,
                entry.view.win(),
                ACCESS_QUERY_VALUE | ACCESS_SET_VALUE,
            )?;
            if key.value(&value.name)?.is_some() {
                return Ok(false);
            }
            key.set_value(&value.name, value.kind, &data)?;
            Ok(true)
        }
        RegAction::DeleteKey => {
            let tree = entry.tree.as_ref().ok_or(win::ERROR_INVALID_PARAMETER)?;
            // Check the whole tree before creating anything.
            if !all_hex_valid(tree) {
                return Err(win::ERROR_INVALID_PARAMETER);
            }
            if win::registry::key_exists(base.hive, &full, entry.view.win())? {
                return Ok(false);
            }
            let (key, created) = Key::create(
                base.hive,
                &full,
                entry.view.win(),
                ACCESS_SET_VALUE | ACCESS_CREATE_SUB_KEY,
            )?;
            if !created {
                return Ok(false);
            }
            write_values(&key, &tree.values)?;
            write_subkeys(base, &entry.path, entry.view, &tree.subkeys)?;
            Ok(true)
        }
    }
}

/// Restores entries of a registry backup set (R-23, U-02).
///
/// `only` limits the run to the given entry numbers ("Restore selected");
/// `None` restores all. Only entries whose result is `removed` and that are
/// not restored yet are attempted. The `restored` flag and `restore_result`
/// are written back to `backup.json` after each entry.
pub fn restore_backup(
    roots: &RegRoots,
    elevated: bool,
    set_dir: &Path,
    only: Option<&[u32]>,
    notify_associations_changed: &dyn Fn(),
    control: &mut Control<'_>,
) -> Result<RestoreReport, EngineError> {
    let file = set_dir.join(BACKUP_FILE);
    let mut backup = match load_backup(set_dir) {
        Loaded::Present(backup) => backup,
        Loaded::Missing => {
            return Err(EngineError::Refused(String::from(
                "This backup has no backup.json file.",
            )));
        }
        Loaded::UnknownVersion => {
            return Err(EngineError::Refused(String::from(
                "This backup was written by another version of CleanCraft.",
            )));
        }
        Loaded::Damaged(why) => {
            return Err(EngineError::Format(format!("The backup is damaged: {why}")));
        }
    };
    let mut report = RestoreReport::default();
    let mut associations_changed = false;
    let wanted: Vec<usize> = backup
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.result == RESULT_REMOVED && !e.restored && only.is_none_or(|list| list.contains(&e.n))
        })
        .map(|(index, _)| index)
        .collect();
    let total = wanted.len() as u64;
    for (done, index) in wanted.into_iter().enumerate() {
        if control.cancelled() {
            report.cancelled = true;
            break;
        }
        control.report(&Progress::items(
            Stage::Restoring,
            "registry",
            done as u64,
            Some(total),
        ));
        let Some(entry) = backup.entries.get(index).cloned() else {
            continue;
        };
        let (restored, result) = if entry.hive == LogicalHive::Hklm && !elevated {
            (false, RESTORE_NEEDS_ADMIN.to_owned())
        } else {
            match restore_entry(roots, &entry) {
                Ok(true) => (true, RESTORE_DONE.to_owned()),
                Ok(false) => (false, RESTORE_EXISTS.to_owned()),
                Err(win::ERROR_ACCESS_DENIED) => (false, String::from("failed: access denied")),
                Err(code) => (false, format!("failed: {code}")),
            }
        };
        if restored {
            report.restored += 1;
            associations_changed |= entry.rule == RegCategory::UserFileAssociations.rule();
        }
        if let Some(saved) = backup.entries.get_mut(index) {
            saved.restored = restored;
            saved.restore_result = Some(result.clone());
        }
        let mut shown = result;
        if let Err(e) = write_json_atomic(&file, &backup) {
            shown = format!("{shown} (the backup file could not be updated: {e})");
        }
        report.items.push(RestoreItem {
            n: entry.n,
            label: format!("{}\\{}", entry.hive.short_name(), entry.path),
            restored,
            result: shown,
        });
    }
    if associations_changed {
        notify_associations_changed();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::super::{read_tree, scan_registry};
    use super::*;
    use crate::engine::testutil::{with_control, write_file};
    use std::cell::Cell;

    const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";

    struct Run<'a> {
        fixture: &'a Fixture,
        data: DataDir,
        notified: Cell<u32>,
        system_dir: PathBuf,
    }

    impl<'a> Run<'a> {
        fn new(fixture: &'a Fixture) -> Run<'a> {
            Run {
                fixture,
                data: DataDir::new(fixture.tmp.path().join("data")),
                notified: Cell::new(0),
                system_dir: win::sys::system_directory().expect("system directory"),
            }
        }

        fn remove(
            &self,
            entries: &[RegEntry],
            elevated: bool,
        ) -> Result<RemovalReport, EngineError> {
            let notify = || self.notified.set(self.notified.get() + 1);
            let context = RemovalContext {
                data: &self.data,
                now: Utc::now(),
                account: r"PC\tester",
                system_dir: &self.system_dir,
                notify_associations_changed: &notify,
            };
            with_control(|c| remove_entries(&self.fixture.env(elevated), entries, &context, c))
        }

        fn restore(&self, dir: &Path, elevated: bool, only: Option<&[u32]>) -> RestoreReport {
            let notify = || self.notified.set(self.notified.get() + 1);
            with_control(|c| restore_backup(&self.fixture.roots, elevated, dir, only, &notify, c))
                .expect("restore")
        }
    }

    fn snapshot_of_everything(f: &Fixture) -> Vec<SavedTree> {
        [&f.roots.hklm, &f.roots.hkcu, &f.roots.hkcr]
            .into_iter()
            .map(|base| read_tree(base, "", RegView::Bit64).expect("read tree"))
            .collect()
    }

    #[test]
    fn remove_all_writes_a_backup_and_restore_brings_everything_back() {
        let f = Fixture::new();
        f.populate();
        let before = snapshot_of_everything(&f);
        let scan = f.scan();
        let run = Run::new(&f);
        let report = run.remove(&scan.entries, true).expect("remove");

        assert_eq!(report.removed as usize, scan.entries.len());
        assert_eq!(report.skipped, 0);
        assert!(
            report
                .results
                .iter()
                .all(|r| r.outcome == Some(ItemOutcome::Removed))
        );
        // R-14: one notification for the whole run.
        assert_eq!(run.notified.get(), 1);
        // Nothing broken is left; the healthy neighbours are still there.
        assert!(f.scan().entries.is_empty());
        assert!(
            f.roots
                .hklm
                .read_text(&format!(r"{APP_PATHS}\alive.exe"), "", RegView::Bit64.win())
                .is_some()
        );
        assert!(
            f.roots
                .hkcu
                .read_text(RUN, "Working tool", RegView::Bit64.win())
                .is_some()
        );
        // R-14 A deletes only the default value of the extension key.
        let ext =
            read_tree(&f.roots.hkcu, r"Software\Classes\.ccgone", RegView::Bit64).expect("ext key");
        assert!(ext.values.is_empty());
        assert_eq!(ext.subkeys[0].name, "OpenWithProgids");

        // R-20, R-21: the backup set.
        assert!(report.backup_dir.starts_with(run.data.registry_undo_dir()));
        assert_eq!(
            report
                .backup_dir
                .file_name()
                .expect("name")
                .to_string_lossy(),
            report.backup_id
        );
        let parts: Vec<&str> = report.backup_id.split('-').collect();
        assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), [8, 6, 4]);
        let json: serde_json::Value = serde_json::from_slice(
            &std::fs::read(report.backup_dir.join(BACKUP_FILE)).expect("read"),
        )
        .expect("json");
        assert_eq!(json["format"], "cleancraft-registry-backup");
        assert_eq!(json["version"], 1);
        assert_eq!(json["account"], r"PC\tester");
        assert_eq!(json["elevated"], true);
        let entries = json["entries"].as_array().expect("entries");
        assert_eq!(entries.len(), scan.entries.len());
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry["n"], index as u64 + 1);
            assert_eq!(entry["view"], 64);
            assert_eq!(entry["result"], "removed");
            assert_eq!(entry["restored"], false);
            match entry["action"].as_str() {
                Some("delete_key") => {
                    assert!(
                        entry["tree"]["values"].is_array() && entry["tree"]["subkeys"].is_array()
                    );
                    assert!(entry.get("value").is_none());
                }
                Some("delete_value") => {
                    assert!(
                        entry["value"]["type"].is_u64() && entry["value"]["data_hex"].is_string()
                    );
                    assert!(entry.get("tree").is_none() && entry.get("reg_file").is_none());
                }
                other => panic!("unexpected action {other:?}"),
            }
            assert!(matches!(entry["hive"].as_str(), Some("HKLM" | "HKCU")));
        }
        // R-22: a .reg file per deleted key, or a note on the row.
        for (result, entry) in report.results.iter().zip(entries) {
            if entry["action"] == "delete_key" {
                match entry["reg_file"].as_str() {
                    Some(relative) => {
                        assert_eq!(relative, format!("keys/{}.reg", result.n));
                        assert!(report.backup_dir.join(relative).is_file());
                    }
                    None => assert!(result.note.is_some()),
                }
            }
        }

        // R-23: restore puts every key and value back unchanged.
        let restored = run.restore(&report.backup_dir, true, None);
        assert_eq!(restored.restored as usize, scan.entries.len());
        assert_eq!(snapshot_of_everything(&f), before);
        assert_eq!(f.scan(), scan);
        assert_eq!(run.notified.get(), 2);
        let Loaded::Present(backup) = load_backup(&report.backup_dir) else {
            panic!("backup")
        };
        assert!(backup.entries.iter().all(|e| e.restored));
        assert!(
            backup
                .entries
                .iter()
                .all(|e| e.restore_result.as_deref() == Some(RESTORE_DONE))
        );
        // A second restore has nothing left to do.
        assert!(run.restore(&report.backup_dir, true, None).items.is_empty());
    }

    #[test]
    fn r07_machine_entries_need_elevation_for_removal_and_restore() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        let run = Run::new(&f);
        let report = run.remove(&scan.entries, false).expect("remove");
        for (entry, result) in scan.entries.iter().zip(&report.results) {
            let expected = if entry.hive == LogicalHive::Hklm {
                ItemOutcome::SkippedAccessDenied
            } else {
                ItemOutcome::Removed
            };
            assert_eq!(result.outcome, Some(expected));
        }
        let left = f.scan();
        assert!(!left.entries.is_empty());
        assert!(left.entries.iter().all(|e| e.hive == LogicalHive::Hklm));

        // R-22: without elevation every deleted key of the current user got
        // its .reg file (reg.exe on the private test subtree).
        for (entry, result) in scan.entries.iter().zip(&report.results) {
            if entry.hive == LogicalHive::Hkcu && entry.action == RegAction::DeleteKey {
                assert_eq!(result.note, None);
                assert!(
                    report
                        .backup_dir
                        .join(format!("keys/{}.reg", result.n))
                        .is_file()
                );
            }
        }

        // Remove the machine entries elevated, then try to restore without.
        let report = run.remove(&left.entries, true).expect("remove");
        let restored = run.restore(&report.backup_dir, false, None);
        assert_eq!(restored.restored, 0);
        assert!(
            restored
                .items
                .iter()
                .all(|i| i.result == RESTORE_NEEDS_ADMIN)
        );
        assert!(f.scan().entries.is_empty());
        // The entries stay restorable.
        assert_eq!(
            run.restore(&report.backup_dir, true, None).restored as usize,
            left.entries.len()
        );
    }

    #[test]
    fn r08_entries_that_changed_or_work_again_are_skipped() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        let run = Run::new(&f);
        // A program rewrites one value after the scan …
        f.hkcu(RUN, "Old tool", &format!("\"{}\" --other", f.gone));
        // … another key gains a value …
        f.hklm(&format!(r"{APP_PATHS}\gone.exe"), "Added", "later");
        let changed: Vec<RegEntry> = scan
            .entries
            .iter()
            .filter(|e| {
                e.value_name.as_deref() == Some("Old tool")
                    || e.path.ends_with(r"App Paths\gone.exe")
            })
            .cloned()
            .collect();
        assert_eq!(changed.len(), 2);
        let report = run.remove(&changed, true).expect("remove");
        assert!(
            report
                .results
                .iter()
                .all(|r| r.outcome == Some(ItemOutcome::SkippedChanged))
        );
        assert_eq!(report.removed, 0);
        assert!(
            f.roots
                .hkcu
                .read_text(RUN, "Old tool", RegView::Bit64.win())
                .is_some()
        );
        let Loaded::Present(backup) = load_backup(&report.backup_dir) else {
            panic!("backup")
        };
        assert!(
            backup
                .entries
                .iter()
                .all(|e| e.result == "skipped: changed since scan")
        );
        // Nothing to restore from a run that removed nothing.
        assert!(run.restore(&report.backup_dir, true, None).items.is_empty());

        // … and the missing program is installed again: no entry is broken.
        let by_file: Vec<RegEntry> = f
            .scan()
            .entries
            .into_iter()
            .filter(|e| e.reason.contains("gone.exe"))
            .collect();
        assert!(by_file.len() >= 5);
        write_file(Path::new(&f.gone), b"MZ");
        let report = run.remove(&by_file, true).expect("remove");
        assert_eq!(report.removed, 0);
        assert!(
            report
                .results
                .iter()
                .all(|r| r.outcome == Some(ItemOutcome::SkippedChanged))
        );
    }

    #[test]
    fn r08_no_removal_without_a_backup() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        let mut run = Run::new(&f);
        // The data folder cannot be created: its path is a file.
        let blocker = f.tmp.path().join("blocked");
        write_file(&blocker, b"x");
        run.data = DataDir::new(&blocker);
        assert!(run.remove(&scan.entries, true).is_err());
        assert_eq!(f.scan(), scan);
        assert!(run.remove(&[], true).is_err());
    }

    #[test]
    fn r22_without_reg_exe_the_json_backup_alone_is_used() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        let mut run = Run::new(&f);
        run.system_dir = f.tmp.path().join("no-system-folder");
        let report = run.remove(&scan.entries, true).expect("remove");
        assert_eq!(report.removed as usize, scan.entries.len());
        for (entry, result) in scan.entries.iter().zip(&report.results) {
            assert_eq!(result.note.is_some(), entry.action == RegAction::DeleteKey);
        }
        assert_eq!(
            run.restore(&report.backup_dir, true, None).restored as usize,
            scan.entries.len()
        );
        assert_eq!(f.scan(), scan);
    }

    #[test]
    fn r22_when_elevated_reg_exe_is_not_started() {
        let f = Fixture::new();
        f.populate();
        let before = snapshot_of_everything(&f);
        let scan = f.scan();
        let run = Run::new(&f);
        let report = run.remove(&scan.entries, true).expect("remove");
        assert_eq!(report.removed as usize, scan.entries.len());
        // Every deleted key carries the note; values never get a .reg file.
        let mut keys = 0;
        for (entry, result) in scan.entries.iter().zip(&report.results) {
            if entry.action == RegAction::DeleteKey {
                keys += 1;
                assert_eq!(result.note.as_deref(), Some(NO_REG_FILE_ELEVATED));
            } else {
                assert_eq!(result.note, None);
            }
        }
        assert!(keys >= 4);
        // The folder for .reg files is made only on the way to reg.exe.
        assert!(!report.backup_dir.join("keys").exists());
        // The JSON snapshot was written and read back, names no .reg file,
        // and restore works from it alone.
        let Loaded::Present(backup) = load_backup(&report.backup_dir) else {
            panic!("backup")
        };
        assert!(backup.elevated);
        assert!(backup.entries.iter().all(|e| e.reg_file.is_none()));
        assert!(
            backup
                .entries
                .iter()
                .all(|e| e.tree.is_some() != e.value.is_some())
        );
        assert_eq!(
            run.restore(&report.backup_dir, true, None).restored as usize,
            scan.entries.len()
        );
        assert_eq!(snapshot_of_everything(&f), before);
    }

    #[test]
    fn r23_what_exists_again_is_not_overwritten() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        let run = Run::new(&f);
        let report = run.remove(&scan.entries, true).expect("remove");
        // A program writes a value and a key again before the restore.
        f.hkcu(RUN, "Old tool", "written by someone else");
        f.hklm(&format!(r"{APP_PATHS}\gone.exe"), "", "also new");
        let number_of = |needle: &str| {
            report
                .results
                .iter()
                .find(|r| r.key.ends_with(needle) || r.value == needle)
                .expect("entry")
                .n
        };
        let value_n = number_of("Old tool");
        let key_n = number_of(r"App Paths\gone.exe");

        // "Restore selected" touches only the chosen entries.
        let restored = run.restore(&report.backup_dir, true, Some(&[value_n, key_n]));
        assert_eq!(restored.items.len(), 2);
        assert_eq!(restored.restored, 0);
        assert!(restored.items.iter().all(|i| i.result == RESTORE_EXISTS));
        assert_eq!(
            f.roots
                .hkcu
                .read_text(RUN, "Old tool", RegView::Bit64.win())
                .as_deref(),
            Some("written by someone else")
        );
        assert_eq!(
            f.roots
                .hklm
                .read_text(&format!(r"{APP_PATHS}\gone.exe"), "", RegView::Bit64.win())
                .as_deref(),
            Some("also new")
        );
        let Loaded::Present(backup) = load_backup(&report.backup_dir) else {
            panic!("backup")
        };
        let restored_count = backup.entries.iter().filter(|e| e.restored).count();
        assert_eq!(restored_count, 0);

        // The rest is restored; the two stay "not overwritten".
        let rest = run.restore(&report.backup_dir, true, None);
        assert_eq!(rest.restored as usize, scan.entries.len() - 2);
        assert_eq!(
            rest.items
                .iter()
                .filter(|i| i.result == RESTORE_EXISTS)
                .count(),
            2
        );
    }

    #[test]
    fn r23_a_value_is_restored_into_a_key_that_is_created_again() {
        let f = Fixture::new();
        f.hkcu(r"Software\Classes\.ccgone", "", "CleanCraft.Gone.1");
        let scan = f.scan();
        assert_eq!(scan.entries.len(), 1);
        let run = Run::new(&f);
        let report = run.remove(&scan.entries, true).expect("remove");
        // The now empty extension key disappears as well.
        let classes = f.registry.create_key(&f.roots.hkcu, r"Software\Classes");
        classes
            .delete_subkey(".ccgone", RegView::Bit64.win())
            .expect("delete");
        assert_eq!(run.restore(&report.backup_dir, true, None).restored, 1);
        assert_eq!(f.scan(), scan);
    }

    #[test]
    fn restore_refuses_damaged_or_foreign_backups() {
        let f = Fixture::new();
        let run = Run::new(&f);
        let dir = f.tmp.path().join("set");
        let attempt = |content: &[u8]| {
            write_file(&dir.join(BACKUP_FILE), content);
            with_control(|c| restore_backup(&f.roots, true, &dir, None, &|| {}, c))
        };
        assert!(matches!(
            attempt(b"{ not json"),
            Err(EngineError::Format(_))
        ));
        assert!(matches!(
            attempt(br#"{ "format": "cleancraft-registry-backup", "version": 2, "entries": [] }"#),
            Err(EngineError::Refused(_))
        ));
        assert!(
            with_control(|c| {
                restore_backup(&f.roots, true, &f.tmp.path().join("none"), None, &|| {}, c)
            })
            .is_err()
        );
        assert_eq!(run.notified.get(), 0);

        // An entry with damaged data is reported and nothing is created.
        let damaged = br#"{ "format": "cleancraft-registry-backup", "version": 1, "id": "x",
            "created_utc": "2026-12-27T10:15:00Z", "account": "a", "elevated": false,
            "entries": [ { "n": 1, "rule": "R-10", "action": "delete_key", "hive": "HKCU", "view": 64,
              "path": "Software\\CleanCraftDamaged",
              "tree": { "values": [ { "name": "", "type": 1, "data_hex": "4" } ], "subkeys": [] },
              "result": "removed", "restored": false } ] }"#;
        let report = attempt(damaged).expect("report");
        assert_eq!(report.restored, 0);
        assert!(report.items[0].result.starts_with("failed"));
        assert!(
            f.roots
                .hkcu
                .open_read(r"Software\CleanCraftDamaged", RegView::Bit64.win())
                .is_err()
        );
    }

    struct FakePoints {
        begin: Result<i64, u32>,
        ended: Cell<Option<i64>>,
    }

    impl RestorePoints for FakePoints {
        fn begin(&self, description: &str) -> Result<i64, u32> {
            assert_eq!(description, "CleanCraft registry clean-up");
            self.begin
        }
        fn end(&self, sequence_number: i64) -> Result<(), u32> {
            self.ended.set(Some(sequence_number));
            Ok(())
        }
    }

    #[test]
    fn r25_restore_point_is_optional_and_failures_are_explained() {
        let ok = FakePoints {
            begin: Ok(42),
            ended: Cell::new(None),
        };
        let open = begin_restore_point(&ok, true).expect("begin");
        end_restore_point(&ok, open);
        assert_eq!(ok.ended.get(), Some(42));

        // Never attempted without elevation.
        assert!(begin_restore_point(&ok, false).is_err());
        // The library is missing (Windows Server) or System Restore is off.
        for code in [win::ERROR_MOD_NOT_FOUND, 1058, 5, 9999] {
            let failing = FakePoints {
                begin: Err(code),
                ended: Cell::new(None),
            };
            let text = begin_restore_point(&failing, true).expect_err("error");
            assert!(text.starts_with("No restore point was created: "));
            assert_eq!(failing.ended.get(), None);
        }
    }

    #[test]
    fn cancelled_run_removes_nothing_more() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        let run = Run::new(&f);
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let mut sink = |_: &Progress| {};
        let mut control = Control::new(&cancel, &mut sink);
        let context = RemovalContext {
            data: &run.data,
            now: Utc::now(),
            account: "a",
            system_dir: &run.system_dir,
            notify_associations_changed: &|| {},
        };
        let report =
            remove_entries(&f.env(true), &scan.entries, &context, &mut control).expect("report");
        assert!(report.cancelled);
        assert_eq!(report.removed, 0);
        assert!(report.results.iter().all(|r| r.outcome.is_none()));
        assert_eq!(with_control(|c| scan_registry(&f.env(true), c)), scan);
        let Loaded::Present(backup) = load_backup(&report.backup_dir) else {
            panic!("backup")
        };
        assert!(
            backup
                .entries
                .iter()
                .all(|e| e.result == RESULT_NOT_REMOVED)
        );
    }
}
