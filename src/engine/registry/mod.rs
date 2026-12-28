//! Broken registry entries (section 5).
//!
//! Implements the scan of the categories R-10..R-14 under the general rules
//! R-03..R-07, using the shared tests T-01..T-05 and X-01..X-04 from
//! [`crate::engine::target`]. Backup, removal and restore (R-08, R-09,
//! R-20..R-25) are in [`backup`].
//!
//! R-03: only the five documented keys are read. Nothing here names COM
//! registrations, services, drivers, fonts, machine-wide file associations,
//! `RunOnce` or anything under `HKLM\SYSTEM`.
//!
//! Every function takes its registry roots through [`RegistryEnv`]; the real
//! hives are passed only by [`crate::engine::system`].

pub mod backup;
pub mod roots;

use serde::{Deserialize, Serialize};

use self::roots::{LogicalHive, RegBase, RegRoots, RegView};
use super::common::{Control, Progress, Stage};
use super::target::{PathEnvironment, TargetState, command_target, target_state};
use super::win;
use super::win::registry::{REG_DWORD, REG_EXPAND_SZ, REG_SZ, RawValue};

/// The notice of rule R-01, shown on the page and in the confirmation
/// dialog.
pub const NOTICE: &str = "Windows does not need registry cleaning to work well, and Microsoft does not support the use of registry cleaners. Removing a wrong entry can stop a program from working, and such damage is not always repairable. CleanCraft only lists entries that point to a file that no longer exists on a fixed drive of this PC, removes nothing you have not ticked, and writes a backup first that you can restore in the undo centre.";

/// The limit of rule R-24, stated in the undo centre.
pub const RESTORE_LIMIT_NOTE: &str = "Access-control lists of a deleted key are not saved; a restored key inherits those of its parent key.";

const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const SHARED_DLLS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const USER_CLASSES: &str = r"Software\Classes";

/// How deep a key tree may be for it to be backed up (and so offered).
const MAX_TREE_DEPTH: usize = 32;
/// How many keys a tree may hold for it to be backed up (and so offered).
const MAX_TREE_KEYS: usize = 5_000;

/// The categories of section 5.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RegCategory {
    /// R-10
    ApplicationPaths,
    /// R-11
    StartupPrograms,
    /// R-12
    SharedFileCounters,
    /// R-13
    UninstallEntries,
    /// R-14
    UserFileAssociations,
}

impl RegCategory {
    /// All categories in display order.
    pub const ALL: [RegCategory; 5] = [
        RegCategory::ApplicationPaths,
        RegCategory::StartupPrograms,
        RegCategory::SharedFileCounters,
        RegCategory::UninstallEntries,
        RegCategory::UserFileAssociations,
    ];

    /// The rule id, used in backups and statistics.
    pub fn rule(self) -> &'static str {
        match self {
            RegCategory::ApplicationPaths => "R-10",
            RegCategory::StartupPrograms => "R-11",
            RegCategory::SharedFileCounters => "R-12",
            RegCategory::UninstallEntries => "R-13",
            RegCategory::UserFileAssociations => "R-14",
        }
    }

    /// Group heading for display.
    pub fn title(self) -> &'static str {
        match self {
            RegCategory::ApplicationPaths => "Application paths",
            RegCategory::StartupPrograms => "Programs started at sign-in",
            RegCategory::SharedFileCounters => "Shared file counters",
            RegCategory::UninstallEntries => "Uninstall entries",
            RegCategory::UserFileAssociations => "File associations of the current user",
        }
    }
}

/// What removing an entry does (R-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegAction {
    /// The key and everything below it is deleted.
    DeleteKey,
    /// One value is deleted; the key stays.
    DeleteValue,
}

/// One registry value as stored in a backup (R-21): the numeric type exactly
/// as Windows returned it and the raw bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedValue {
    /// Value name; `""` is the default value.
    pub name: String,
    /// Numeric registry type.
    #[serde(rename = "type")]
    pub kind: u32,
    /// The raw data bytes in hexadecimal.
    pub data_hex: String,
}

impl SavedValue {
    fn from_raw(value: &RawValue) -> SavedValue {
        SavedValue {
            name: value.name.clone(),
            kind: value.kind,
            data_hex: to_hex(&value.data),
        }
    }
}

/// The values and sub-keys of a key (R-21 `tree`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTree {
    /// The key's values.
    pub values: Vec<SavedValue>,
    /// The key's sub-keys.
    pub subkeys: Vec<SavedSubkey>,
}

/// A named sub-key inside a [`SavedTree`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSubkey {
    /// Key name.
    pub name: String,
    /// The sub-key's values.
    pub values: Vec<SavedValue>,
    /// The sub-key's sub-keys.
    pub subkeys: Vec<SavedSubkey>,
}

/// What the scan read and what removal would delete. Removal compares a
/// fresh read against it (R-08 step 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Snapshot {
    /// The value an entry of action [`RegAction::DeleteValue`] removes.
    Value(SavedValue),
    /// The key an entry of action [`RegAction::DeleteKey`] removes.
    Key(SavedTree),
}

/// One broken entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegEntry {
    /// The category.
    pub category: RegCategory,
    /// What removal does.
    pub action: RegAction,
    /// The logical hive.
    pub hive: LogicalHive,
    /// The view the key is opened in.
    pub view: RegView,
    /// Key path below the hive: the key that is deleted, or the key that
    /// holds the value.
    pub path: String,
    /// For [`RegAction::DeleteValue`]: the value name (`""` is the default
    /// value).
    pub value_name: Option<String>,
    /// The stored data, for display.
    pub data: String,
    /// The reason in plain words, for display.
    pub reason: String,
    /// An extra warning for the row (R-13).
    pub warning: Option<String>,
    /// True for entries under `HKEY_LOCAL_MACHINE` (R-07). Without
    /// elevation the row is greyed out (G-07).
    pub needs_elevation: bool,
    /// What the scan read.
    pub snapshot: Snapshot,
}

impl RegEntry {
    /// The key as shown to the user, for example `HKLM\SOFTWARE\…` with
    /// "(32-bit view)" appended where that applies.
    pub fn key_display(&self) -> String {
        let suffix = if self.view.is_32bit() {
            " (32-bit view)"
        } else {
            ""
        };
        format!("{}\\{}{suffix}", self.hive.short_name(), self.path)
    }

    /// The value name as shown to the user.
    pub fn value_display(&self) -> String {
        match self.value_name.as_deref() {
            None => String::new(),
            Some("") => String::from("(Default)"),
            Some(name) => name.to_owned(),
        }
    }
}

/// The result of a registry scan. Nothing is pre-selected (OC-53).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RegistryScan {
    /// All broken entries, grouped by category in display order.
    pub entries: Vec<RegEntry>,
}

impl RegistryScan {
    /// Number of entries in one category.
    pub fn count(&self, category: RegCategory) -> usize {
        self.entries
            .iter()
            .filter(|e| e.category == category)
            .count()
    }
}

/// What the registry feature needs to know about the PC.
pub struct RegistryEnv<'a> {
    /// The registry roots.
    pub roots: &'a RegRoots,
    /// The file-system questions of T-01..T-05.
    pub paths: &'a dyn PathEnvironment,
    /// Whether the process is elevated (G-03, R-07).
    pub elevated: bool,
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        // Writing to a String cannot fail.
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub(crate) fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let s = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(s, 16).ok()
        })
        .collect()
}

/// A value of type `REG_SZ` or `REG_EXPAND_SZ` with non-empty text (R-05).
fn text_of(value: &RawValue) -> Option<String> {
    if value.kind != REG_SZ && value.kind != REG_EXPAND_SZ {
        return None;
    }
    value.as_string().filter(|s| !s.trim().is_empty())
}

fn sorted_values(mut values: Vec<RawValue>) -> Vec<SavedValue> {
    values.sort_by_key(|v| v.name.to_lowercase());
    values.iter().map(SavedValue::from_raw).collect()
}

fn read_level(
    base: &RegBase,
    path: &str,
    view: RegView,
    depth: usize,
    budget: &mut usize,
) -> Result<SavedTree, u32> {
    if depth > MAX_TREE_DEPTH || *budget == 0 {
        return Err(win::ERROR_INVALID_PARAMETER);
    }
    *budget -= 1;
    let key = base.open_read(path, view.win())?;
    let values = sorted_values(key.values()?);
    let mut names = key.subkey_names()?;
    names.sort_by_key(|n| n.to_lowercase());
    let mut subkeys = Vec::with_capacity(names.len());
    for name in names {
        let child = read_level(base, &format!("{path}\\{name}"), view, depth + 1, budget)?;
        subkeys.push(SavedSubkey {
            name,
            values: child.values,
            subkeys: child.subkeys,
        });
    }
    Ok(SavedTree { values, subkeys })
}

/// Reads a key with all values and sub-keys, sorted by name. Fails for
/// trees that are deeper or larger than the backup limits.
pub fn read_tree(base: &RegBase, path: &str, view: RegView) -> Result<SavedTree, u32> {
    let mut budget = MAX_TREE_KEYS;
    read_level(base, path, view, 0, &mut budget)
}

fn points_to(target: &str) -> String {
    format!("Points to {target}, which does not exist")
}

struct Scanner<'a> {
    env: &'a RegistryEnv<'a>,
}

impl Scanner<'_> {
    fn base(&self, hive: LogicalHive) -> &RegBase {
        self.env.roots.base(hive)
    }

    fn key_entry(
        &self,
        category: RegCategory,
        hive: LogicalHive,
        view: RegView,
        path: String,
        data: String,
        reason: String,
    ) -> Option<RegEntry> {
        // A key that cannot be read completely cannot be backed up, so it is
        // not offered.
        let tree = read_tree(self.base(hive), &path, view).ok()?;
        Some(RegEntry {
            category,
            action: RegAction::DeleteKey,
            hive,
            view,
            path,
            value_name: None,
            data,
            reason,
            warning: None,
            needs_elevation: hive == LogicalHive::Hklm,
            snapshot: Snapshot::Key(tree),
        })
    }

    fn value_entry(
        category: RegCategory,
        hive: LogicalHive,
        view: RegView,
        path: &str,
        value: &RawValue,
        data: String,
        reason: String,
    ) -> RegEntry {
        RegEntry {
            category,
            action: RegAction::DeleteValue,
            hive,
            view,
            path: path.to_owned(),
            value_name: Some(value.name.clone()),
            data,
            reason,
            warning: None,
            needs_elevation: hive == LogicalHive::Hklm,
            snapshot: Snapshot::Value(SavedValue::from_raw(value)),
        }
    }

    /// R-10 for one sub-key of `App Paths`.
    fn app_path(&self, hive: LogicalHive, name: &str) -> Option<RegEntry> {
        let path = format!("{APP_PATHS}\\{name}");
        let key = self
            .base(hive)
            .open_read(&path, RegView::Bit64.win())
            .ok()?;
        // A DropTarget value names a handler object; such an entry may work
        // without a path (OC-95). An unreadable value counts as present.
        if !matches!(key.value("DropTarget"), Ok(None)) {
            return None;
        }
        let target = text_of(&key.value("").ok()??)?;
        if target_state(self.env.paths, &target, false) != TargetState::Missing {
            return None;
        }
        let reason = points_to(&target);
        self.key_entry(
            RegCategory::ApplicationPaths,
            hive,
            RegView::Bit64,
            path,
            target,
            reason,
        )
    }

    /// R-11 for one value of a `Run` key.
    fn run_value(&self, hive: LogicalHive, view: RegView, name: &str) -> Option<RegEntry> {
        // The unnamed default value is not a "description-string" entry.
        if name.is_empty() {
            return None;
        }
        let key = self.base(hive).open_read(RUN, view.win()).ok()?;
        let value = key.value(name).ok()??;
        let command = text_of(&value)?;
        let found = command_target(self.env.paths, &command, view.is_32bit(), true);
        if found.state != TargetState::Missing {
            return None;
        }
        let reason = points_to(found.executable.as_deref().unwrap_or(&command));
        Some(Self::value_entry(
            RegCategory::StartupPrograms,
            hive,
            view,
            RUN,
            &value,
            command,
            reason,
        ))
    }

    /// R-12 for one value of `SharedDLLs`.
    fn shared_file(&self, view: RegView, name: &str) -> Option<RegEntry> {
        // Never flagged: value names that are not a drive-letter path.
        if !super::common::is_drive_path(name) {
            return None;
        }
        let key = self
            .base(LogicalHive::Hklm)
            .open_read(SHARED_DLLS, view.win())
            .ok()?;
        let value = key.value(name).ok()??;
        // The documented data is a REG_DWORD counter; the data is not used.
        if value.kind != REG_DWORD {
            return None;
        }
        if target_state(self.env.paths, name, view.is_32bit()) != TargetState::Missing {
            return None;
        }
        Some(Self::value_entry(
            RegCategory::SharedFileCounters,
            LogicalHive::Hklm,
            view,
            SHARED_DLLS,
            &value,
            name.to_owned(),
            points_to(name),
        ))
    }

    /// R-13 for one sub-key of `Uninstall`.
    fn uninstall_entry(&self, view: RegView, name: &str) -> Option<RegEntry> {
        // Windows Installer owns the entries named by a product code.
        let trimmed = name.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            return None;
        }
        let path = format!("{UNINSTALL}\\{name}");
        let key = self
            .base(LogicalHive::Hklm)
            .open_read(&path, view.win())
            .ok()?;
        // (a) DisplayName is present.
        let display_name = text_of(&key.value("DisplayName").ok()??)?;
        // (b) UninstallString is present and its executable is missing.
        let command = text_of(&key.value("UninstallString").ok()??)?;
        let found = command_target(self.env.paths, &command, view.is_32bit(), true);
        if found.state != TargetState::Missing {
            return None;
        }
        // (c) InstallLocation is absent, empty or missing.
        match key.value("InstallLocation").ok()? {
            None => {}
            Some(value) if value.kind == REG_SZ || value.kind == REG_EXPAND_SZ => {
                let location = value.as_string().unwrap_or_default();
                if !location.trim().is_empty()
                    && target_state(self.env.paths, &location, view.is_32bit())
                        != TargetState::Missing
                {
                    return None;
                }
            }
            // Data of another type cannot be judged.
            Some(_) => return None,
        }
        let reason = format!(
            "The uninstaller of \"{display_name}\" ({}) does not exist",
            found.executable.as_deref().unwrap_or(&command)
        );
        let mut entry = self.key_entry(
            RegCategory::UninstallEntries,
            LogicalHive::Hklm,
            view,
            path,
            command,
            reason,
        )?;
        entry.warning = Some(String::from(
            "The program will disappear from the list of installed programs.",
        ));
        Some(entry)
    }

    /// R-14 test A for one extension key.
    fn extension(&self, name: &str) -> Option<RegEntry> {
        if !name.starts_with('.') {
            return None;
        }
        let path = format!("{USER_CLASSES}\\{name}");
        let key = self
            .base(LogicalHive::Hkcu)
            .open_read(&path, RegView::Bit64.win())
            .ok()?;
        let value = key.value("").ok()??;
        let identifier = text_of(&value)?;
        // A program identifier is one key name.
        if identifier.contains('\\') || identifier.trim() != identifier {
            return None;
        }
        match self
            .env
            .roots
            .hkcr
            .open_read(&identifier, RegView::Bit64.win())
        {
            Err(win::ERROR_FILE_NOT_FOUND) => {}
            _ => return None,
        }
        let reason =
            format!("Linked to the program identifier {identifier}, which is not registered");
        Some(Self::value_entry(
            RegCategory::UserFileAssociations,
            LogicalHive::Hkcu,
            RegView::Bit64,
            &path,
            &value,
            identifier,
            reason,
        ))
    }

    /// R-14 test B for one sub-key of `Applications`.
    fn application(&self, name: &str) -> Option<RegEntry> {
        let path = format!("{USER_CLASSES}\\Applications\\{name}");
        let base = self.base(LogicalHive::Hkcu);
        let shell = format!("{path}\\shell");
        let verbs = base
            .open_read(&shell, RegView::Bit64.win())
            .ok()?
            .subkey_names()
            .ok()?;
        let mut commands = Vec::new();
        let mut first_missing = None;
        for verb in verbs {
            let command_key = format!("{shell}\\{verb}\\command");
            let key = match base.open_read(&command_key, RegView::Bit64.win()) {
                Ok(key) => key,
                // A verb without a command key is not judged.
                Err(win::ERROR_FILE_NOT_FOUND) => continue,
                Err(_) => return None,
            };
            let Some(command) = key.value("").ok()?.as_ref().and_then(text_of) else {
                continue;
            };
            let found = command_target(self.env.paths, &command, false, true);
            if found.state != TargetState::Missing {
                return None;
            }
            if first_missing.is_none() {
                first_missing = found.executable.clone();
            }
            commands.push(command);
        }
        if commands.is_empty() {
            return None;
        }
        let reason = points_to(first_missing.as_deref().unwrap_or(name));
        self.key_entry(
            RegCategory::UserFileAssociations,
            LogicalHive::Hkcu,
            RegView::Bit64,
            path,
            commands.join(" | "),
            reason,
        )
    }

    /// Runs the broken test of the entry's category again on the same key
    /// or value. Used by removal (R-08 step 3).
    fn recheck(&self, entry: &RegEntry) -> Option<RegEntry> {
        let leaf = entry.path.rsplit('\\').next().unwrap_or_default();
        match (entry.category, entry.action) {
            (RegCategory::ApplicationPaths, RegAction::DeleteKey) => {
                self.app_path(entry.hive, leaf)
            }
            (RegCategory::StartupPrograms, RegAction::DeleteValue) => {
                self.run_value(entry.hive, entry.view, entry.value_name.as_deref()?)
            }
            (RegCategory::SharedFileCounters, RegAction::DeleteValue) => {
                self.shared_file(entry.view, entry.value_name.as_deref()?)
            }
            (RegCategory::UninstallEntries, RegAction::DeleteKey) => {
                self.uninstall_entry(entry.view, leaf)
            }
            (RegCategory::UserFileAssociations, RegAction::DeleteValue) => self.extension(leaf),
            (RegCategory::UserFileAssociations, RegAction::DeleteKey) => self.application(leaf),
            _ => None,
        }
    }

    fn subkeys(&self, hive: LogicalHive, path: &str, view: RegView) -> Vec<String> {
        self.base(hive)
            .open_read(path, view.win())
            .and_then(|key| key.subkey_names())
            .unwrap_or_default()
    }

    fn value_names(&self, hive: LogicalHive, path: &str, view: RegView) -> Vec<String> {
        self.base(hive)
            .open_read(path, view.win())
            .and_then(|key| key.values())
            .map(|values| values.into_iter().map(|v| v.name).collect())
            .unwrap_or_default()
    }

    /// R-06: a result from the 32-bit view is dropped when the 64-bit view
    /// holds the same key or value with the same content. Then either the
    /// 64-bit scan listed it already (the identical results are merged), or
    /// the 64-bit test did not call it broken and that verdict stands.
    fn same_in_64bit_view(&self, entry: &RegEntry) -> bool {
        let base = self.base(entry.hive);
        match &entry.snapshot {
            Snapshot::Key(tree) => {
                read_tree(base, &entry.path, RegView::Bit64).is_ok_and(|other| &other == tree)
            }
            Snapshot::Value(saved) => base
                .open_read(&entry.path, RegView::Bit64.win())
                .ok()
                .and_then(|key| key.value(&saved.name).ok().flatten())
                .is_some_and(|value| &SavedValue::from_raw(&value) == saved),
        }
    }
}

/// Returns the entry as the scan would list it now, or `None` if the key or
/// value is gone or no longer broken (R-08 step 3).
pub(crate) fn recheck(env: &RegistryEnv<'_>, entry: &RegEntry) -> Option<RegEntry> {
    Scanner { env }.recheck(entry)
}

/// Scans the categories R-10..R-14 (G-02: reads only).
pub fn scan_registry(env: &RegistryEnv<'_>, control: &mut Control<'_>) -> RegistryScan {
    let scanner = Scanner { env };
    let mut entries: Vec<RegEntry> = Vec::new();
    let both = [RegView::Bit64, RegView::Bit32];
    let add = |entries: &mut Vec<RegEntry>, entry: Option<RegEntry>| {
        if let Some(entry) = entry
            && !(entry.view.is_32bit() && scanner.same_in_64bit_view(&entry))
        {
            entries.push(entry);
        }
    };

    'scan: for category in RegCategory::ALL {
        control.report(&Progress::items(
            Stage::Scanning,
            category.rule(),
            entries.len() as u64,
            None,
        ));
        match category {
            RegCategory::ApplicationPaths => {
                // App Paths is shared between the views.
                for hive in [LogicalHive::Hklm, LogicalHive::Hkcu] {
                    for name in scanner.subkeys(hive, APP_PATHS, RegView::Bit64) {
                        if control.cancelled() {
                            break 'scan;
                        }
                        add(&mut entries, scanner.app_path(hive, &name));
                    }
                }
            }
            RegCategory::StartupPrograms => {
                // HKCU\Software is shared between the views.
                for name in scanner.value_names(LogicalHive::Hkcu, RUN, RegView::Bit64) {
                    if control.cancelled() {
                        break 'scan;
                    }
                    add(
                        &mut entries,
                        scanner.run_value(LogicalHive::Hkcu, RegView::Bit64, &name),
                    );
                }
                for view in both {
                    for name in scanner.value_names(LogicalHive::Hklm, RUN, view) {
                        if control.cancelled() {
                            break 'scan;
                        }
                        add(
                            &mut entries,
                            scanner.run_value(LogicalHive::Hklm, view, &name),
                        );
                    }
                }
            }
            RegCategory::SharedFileCounters => {
                for view in both {
                    for name in scanner.value_names(LogicalHive::Hklm, SHARED_DLLS, view) {
                        if control.cancelled() {
                            break 'scan;
                        }
                        add(&mut entries, scanner.shared_file(view, &name));
                    }
                }
            }
            RegCategory::UninstallEntries => {
                for view in both {
                    for name in scanner.subkeys(LogicalHive::Hklm, UNINSTALL, view) {
                        if control.cancelled() {
                            break 'scan;
                        }
                        add(&mut entries, scanner.uninstall_entry(view, &name));
                    }
                }
            }
            RegCategory::UserFileAssociations => {
                for name in scanner.subkeys(LogicalHive::Hkcu, USER_CLASSES, RegView::Bit64) {
                    if control.cancelled() {
                        break 'scan;
                    }
                    add(&mut entries, scanner.extension(&name));
                }
                let applications = format!("{USER_CLASSES}\\Applications");
                for name in scanner.subkeys(LogicalHive::Hkcu, &applications, RegView::Bit64) {
                    if control.cancelled() {
                        break 'scan;
                    }
                    add(&mut entries, scanner.application(&name));
                }
            }
        }
    }
    RegistryScan { entries }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::target::SystemPaths;
    use crate::engine::testutil::{TempDir, TestRegistry, with_control, write_file};
    use crate::engine::win::registry::{REG_BINARY, encode_sz};

    /// A private registry subtree plus a folder with one existing program.
    pub struct Fixture {
        pub tmp: TempDir,
        pub registry: TestRegistry,
        pub roots: RegRoots,
        pub alive: String,
        pub gone: String,
    }

    impl Fixture {
        pub fn new() -> Fixture {
            let tmp = TempDir::new("registry");
            let alive = tmp.path().join("tools").join("alive.exe");
            write_file(&alive, b"MZ");
            let gone = tmp.path().join("tools").join("gone.exe");
            let registry = TestRegistry::new();
            let roots = registry.roots();
            Fixture {
                alive: alive.to_string_lossy().into_owned(),
                gone: gone.to_string_lossy().into_owned(),
                tmp,
                registry,
                roots,
            }
        }

        pub fn env(&self, elevated: bool) -> RegistryEnv<'_> {
            RegistryEnv {
                roots: &self.roots,
                paths: &SystemPaths,
                elevated,
            }
        }

        pub fn scan(&self) -> RegistryScan {
            with_control(|c| scan_registry(&self.env(true), c))
        }

        pub fn hklm(&self, path: &str, name: &str, text: &str) {
            self.registry.set_sz(&self.roots.hklm, path, name, text);
        }

        pub fn hkcu(&self, path: &str, name: &str, text: &str) {
            self.registry.set_sz(&self.roots.hkcu, path, name, text);
        }

        /// One broken entry of every category, plus healthy neighbours.
        pub fn populate(&self) {
            let gone = &self.gone;
            let alive = &self.alive;
            // R-10
            self.hklm(&format!(r"{APP_PATHS}\gone.exe"), "", gone);
            self.hklm(&format!(r"{APP_PATHS}\gone.exe"), "Path", r"C:\Tools");
            self.hklm(&format!(r"{APP_PATHS}\gone.exe\Sub\Deeper"), "x", "y");
            self.hklm(&format!(r"{APP_PATHS}\alive.exe"), "", alive);
            self.hkcu(&format!(r"{APP_PATHS}\usergone.exe"), "", gone);
            // R-11
            self.hkcu(RUN, "Old tool", &format!("\"{gone}\" --minimized"));
            self.hkcu(RUN, "Working tool", &format!("\"{alive}\" --minimized"));
            self.hklm(RUN, "Machine tool", &format!("{gone} /start"));
            // R-12
            self.registry
                .set_dword(&self.roots.hklm, SHARED_DLLS, gone, 1);
            self.registry
                .set_dword(&self.roots.hklm, SHARED_DLLS, alive, 2);
            // R-13
            self.hklm(
                &format!(r"{UNINSTALL}\OldProgram"),
                "DisplayName",
                "Old program",
            );
            self.hklm(&format!(r"{UNINSTALL}\OldProgram"), "UninstallString", gone);
            self.hklm(
                &format!(r"{UNINSTALL}\GoodProgram"),
                "DisplayName",
                "Good program",
            );
            self.hklm(
                &format!(r"{UNINSTALL}\GoodProgram"),
                "UninstallString",
                alive,
            );
            // R-14
            self.hkcu(&format!(r"{USER_CLASSES}\.ccgone"), "", "CleanCraft.Gone.1");
            self.hkcu(
                &format!(r"{USER_CLASSES}\.ccgone\OpenWithProgids"),
                "Other.Prog",
                "",
            );
            self.hkcu(
                &format!(r"{USER_CLASSES}\.ccalive"),
                "",
                "CleanCraft.Alive.1",
            );
            self.registry
                .set_sz(&self.roots.hkcr, "CleanCraft.Alive.1", "", "A file type");
            self.hkcu(
                &format!(r"{USER_CLASSES}\Applications\gone.exe\shell\open\command"),
                "",
                &format!("\"{gone}\" \"%1\""),
            );
            self.hkcu(
                &format!(r"{USER_CLASSES}\Applications\alive.exe\shell\open\command"),
                "",
                &format!("\"{alive}\" \"%1\""),
            );
        }
    }

    fn find<'a>(
        scan: &'a RegistryScan,
        category: RegCategory,
        needle: &str,
    ) -> Option<&'a RegEntry> {
        scan.entries.iter().find(|e| {
            e.category == category
                && (e.path.contains(needle) || e.value_name.as_deref() == Some(needle))
        })
    }

    #[test]
    fn one_broken_entry_per_category_and_nothing_healthy() {
        let f = Fixture::new();
        f.populate();
        let scan = f.scan();
        assert_eq!(scan.count(RegCategory::ApplicationPaths), 2);
        assert_eq!(scan.count(RegCategory::StartupPrograms), 2);
        assert_eq!(scan.count(RegCategory::SharedFileCounters), 1);
        assert_eq!(scan.count(RegCategory::UninstallEntries), 1);
        assert_eq!(scan.count(RegCategory::UserFileAssociations), 2);
        // The private subtree is the same key in both views: identical
        // results are merged and listed in the 64-bit view (R-06).
        assert!(scan.entries.iter().all(|e| e.view == RegView::Bit64));
        // R-07
        assert!(
            scan.entries
                .iter()
                .all(|e| e.needs_elevation == (e.hive == LogicalHive::Hklm))
        );
        for entry in &scan.entries {
            assert!(
                entry.reason.contains("gone.exe") || entry.reason.contains("CleanCraft.Gone.1")
            );
            assert!(!entry.path.contains("alive") && !entry.path.contains("GoodProgram"));
        }
        let app = find(&scan, RegCategory::ApplicationPaths, r"App Paths\gone.exe").expect("R-10");
        assert_eq!(app.action, RegAction::DeleteKey);
        assert_eq!(app.key_display(), format!(r"HKLM\{APP_PATHS}\gone.exe"));
        let Snapshot::Key(tree) = &app.snapshot else {
            panic!("key snapshot")
        };
        assert_eq!(tree.values.len(), 2);
        assert_eq!(tree.subkeys[0].subkeys[0].name, "Deeper");
        let run = find(&scan, RegCategory::StartupPrograms, "Old tool").expect("R-11");
        assert_eq!(run.action, RegAction::DeleteValue);
        assert_eq!(run.hive, LogicalHive::Hkcu);
        let uninstall = find(&scan, RegCategory::UninstallEntries, "OldProgram").expect("R-13");
        assert!(uninstall.warning.is_some());
        let ext = find(&scan, RegCategory::UserFileAssociations, ".ccgone").expect("R-14 A");
        assert_eq!(ext.action, RegAction::DeleteValue);
        assert_eq!(ext.value_name.as_deref(), Some(""));
        assert_eq!(ext.value_display(), "(Default)");
        let application = find(
            &scan,
            RegCategory::UserFileAssociations,
            r"Applications\gone.exe",
        )
        .expect("R-14 B");
        assert_eq!(application.action, RegAction::DeleteKey);
    }

    #[test]
    fn r10_never_flagged_cases() {
        let f = Fixture::new();
        // No default value.
        f.hklm(&format!(r"{APP_PATHS}\nodefault.exe"), "Path", &f.gone);
        // DropTarget present.
        f.hklm(&format!(r"{APP_PATHS}\droptarget.exe"), "", &f.gone);
        f.hklm(
            &format!(r"{APP_PATHS}\droptarget.exe"),
            "DropTarget",
            "{11111111-1111-1111-1111-111111111111}",
        );
        // Unknown targets: network path, bare name, undefined variable, empty.
        f.hklm(
            &format!(r"{APP_PATHS}\network.exe"),
            "",
            r"\\server\share\tool.exe",
        );
        f.hklm(&format!(r"{APP_PATHS}\bare.exe"), "", "bare.exe");
        f.hklm(
            &format!(r"{APP_PATHS}\variable.exe"),
            "",
            r"%CLEANCRAFT_NO_SUCH_VARIABLE%\tool.exe",
        );
        f.hklm(&format!(r"{APP_PATHS}\empty.exe"), "", "");
        // T-02: the documented data is a path, which starts with a drive
        // letter; a value in quotation marks is not judged.
        f.hklm(
            &format!(r"{APP_PATHS}\quoted.exe"),
            "",
            &format!("\"{}\"", f.gone),
        );
        // A default value that is not a string.
        f.registry
            .create_key(&f.roots.hklm, &format!(r"{APP_PATHS}\binary.exe"))
            .set_value("", REG_BINARY, &encode_sz(&f.gone))
            .expect("set");
        assert!(f.scan().entries.is_empty());
    }

    #[test]
    fn r11_never_flagged_cases() {
        let f = Fixture::new();
        let system = crate::engine::win::sys::system_directory().expect("system directory");
        // Host programs (X-03): the real target is in the arguments.
        f.hkcu(
            RUN,
            "Host",
            &format!(r"{}\rundll32.exe {},Start", system.display(), f.gone),
        );
        f.hkcu(
            RUN,
            "Missing host",
            r"C:\CleanCraftNoSuchFolder\rundll32.exe x.dll,Start",
        );
        f.hkcu(RUN, "Bare", "tool.exe --start");
        f.hkcu(RUN, "Existing", &f.alive);
        f.hkcu(RUN, "", &f.gone);
        f.registry.set_dword(&f.roots.hkcu, RUN, "Number", 1);
        // RunOnce is never scanned.
        f.hkcu(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
            "Once",
            &f.gone,
        );
        assert!(f.scan().entries.is_empty());
    }

    #[test]
    fn unquoted_command_lines_with_spaces() {
        let f = Fixture::new();
        let folder = f.tmp.path().join("Sample Player");
        let present = folder.join("player helper.exe");
        write_file(&present, b"MZ");
        let present = present.to_string_lossy().into_owned();
        let absent = folder
            .join("removed helper.exe")
            .to_string_lossy()
            .into_owned();
        assert!(present.contains(' '));
        // The program file exists: not reported, with or without arguments,
        // in every category that reads a command line.
        f.hkcu(RUN, "Present", &format!("{present} /background"));
        f.hkcu(RUN, "Present bare", &present);
        f.hklm(RUN, "Present machine", &format!("{present} --port 7"));
        f.hklm(
            &format!(r"{UNINSTALL}\PresentProgram"),
            "DisplayName",
            "Present program",
        );
        f.hklm(
            &format!(r"{UNINSTALL}\PresentProgram"),
            "UninstallString",
            &format!("{present} /remove"),
        );
        f.hkcu(
            &format!(r"{USER_CLASSES}\Applications\present.exe\shell\open\command"),
            "",
            &format!("{present} %1"),
        );
        assert!(f.scan().entries.is_empty());

        // No reading exists: reported, and the reason names the program
        // file, not the text up to the first space.
        f.hkcu(RUN, "Absent", &format!("{absent} /background"));
        let scan = f.scan();
        assert_eq!(scan.entries.len(), 1);
        let entry = &scan.entries[0];
        assert_eq!(entry.value_name.as_deref(), Some("Absent"));
        assert_eq!(entry.data, format!("{absent} /background"));
        assert_eq!(
            entry.reason,
            format!("Points to {absent}, which does not exist")
        );
    }

    #[test]
    fn r12_never_flagged_cases() {
        let f = Fixture::new();
        f.registry
            .set_dword(&f.roots.hklm, SHARED_DLLS, "shared.dll", 1);
        f.registry
            .set_dword(&f.roots.hklm, SHARED_DLLS, r"\\server\share\x.dll", 1);
        // A drive letter that is not in use: the drive may only be unplugged.
        let drives = crate::engine::win::fs::logical_drives();
        if let Some(free) = ('D'..='Z').find(|c| drives & (1 << (*c as u32 - 'A' as u32)) == 0) {
            let name = format!(r"{free}:\CleanCraftNoSuchDrive\x.dll");
            f.registry.set_dword(&f.roots.hklm, SHARED_DLLS, &name, 1);
        }
        // Not the documented counter type.
        f.hklm(SHARED_DLLS, &f.gone, "1");
        assert!(f.scan().entries.is_empty());
    }

    #[test]
    fn r13_needs_all_signs() {
        let f = Fixture::new();
        let key = |name: &str| format!(r"{UNINSTALL}\{name}");
        // Product code: owned by Windows Installer.
        let code = "{01234567-89AB-CDEF-0123-456789ABCDEF}";
        f.hklm(&key(code), "DisplayName", "MSI product");
        f.hklm(&key(code), "UninstallString", &f.gone);
        // No DisplayName.
        f.hklm(&key("NoName"), "UninstallString", &f.gone);
        // No UninstallString.
        f.hklm(&key("NoUninstaller"), "DisplayName", "No uninstaller");
        // The install location still exists.
        f.hklm(&key("LocationExists"), "DisplayName", "Location exists");
        f.hklm(&key("LocationExists"), "UninstallString", &f.gone);
        f.hklm(
            &key("LocationExists"),
            "InstallLocation",
            &f.tmp.path().to_string_lossy(),
        );
        // The install location cannot be judged.
        f.hklm(&key("LocationUnknown"), "DisplayName", "Location unknown");
        f.hklm(&key("LocationUnknown"), "UninstallString", &f.gone);
        f.hklm(
            &key("LocationUnknown"),
            "InstallLocation",
            r"\\server\share\app",
        );
        // A host program as uninstaller.
        f.hklm(&key("Host"), "DisplayName", "Host");
        f.hklm(
            &key("Host"),
            "UninstallString",
            r"MsiExec.exe /X{01234567-89AB-CDEF-0123-456789ABCDEF}",
        );
        assert!(f.scan().entries.is_empty());

        // Both signs agree: missing uninstaller and missing (or empty) location.
        f.hklm(&key("LocationMissing"), "DisplayName", "Location missing");
        f.hklm(
            &key("LocationMissing"),
            "UninstallString",
            &format!("\"{}\" /S", f.gone),
        );
        f.hklm(
            &key("LocationMissing"),
            "InstallLocation",
            &f.tmp.path().join("no-such-folder").to_string_lossy(),
        );
        f.hklm(&key("LocationEmpty"), "DisplayName", "Location empty");
        f.hklm(&key("LocationEmpty"), "UninstallString", &f.gone);
        f.hklm(&key("LocationEmpty"), "InstallLocation", "");
        let scan = f.scan();
        assert_eq!(scan.count(RegCategory::UninstallEntries), 2);
        assert_eq!(scan.entries.len(), 2);
    }

    #[test]
    fn r14_never_flagged_cases() {
        let f = Fixture::new();
        // Identifier registered (in the merged view).
        f.hkcu(&format!(r"{USER_CLASSES}\.ccok"), "", "CleanCraft.Ok");
        f.registry.set_sz(&f.roots.hkcr, "CleanCraft.Ok", "", "");
        // No default value; a program identifier key itself.
        f.hkcu(&format!(r"{USER_CLASSES}\.ccnone\OpenWithProgids"), "X", "");
        f.hkcu(
            &format!(r"{USER_CLASSES}\CleanCraft.Dangling\shell\open\command"),
            "",
            &f.gone,
        );
        // One of two verbs still works.
        let app = format!(r"{USER_CLASSES}\Applications\mixed.exe\shell");
        f.hkcu(
            &format!(r"{app}\open\command"),
            "",
            &format!("\"{}\" \"%1\"", f.gone),
        );
        f.hkcu(
            &format!(r"{app}\edit\command"),
            "",
            &format!("\"{}\" \"%1\"", f.alive),
        );
        // Verbs without a command default value.
        let app = format!(r"{USER_CLASSES}\Applications\noverbs.exe\shell");
        f.hkcu(&format!(r"{app}\open"), "FriendlyAppName", "x");
        f.hkcu(
            &format!(r"{app}\edit\command"),
            "DelegateExecute",
            "{22222222-2222-2222-2222-222222222222}",
        );
        // An application without a shell key.
        f.hkcu(
            &format!(r"{USER_CLASSES}\Applications\plain.exe"),
            "NoOpenWith",
            "",
        );
        assert!(f.scan().entries.is_empty());

        // Every command of an application is missing; a verb without a
        // command does not count.
        let app = format!(r"{USER_CLASSES}\Applications\dead.exe\shell");
        f.hkcu(
            &format!(r"{app}\open\command"),
            "",
            &format!("\"{}\" \"%1\"", f.gone),
        );
        f.hkcu(
            &format!(r"{app}\print\command"),
            "",
            &format!("{} /p %1", f.gone),
        );
        f.hkcu(&format!(r"{app}\other"), "x", "y");
        let scan = f.scan();
        assert_eq!(scan.entries.len(), 1);
        assert!(scan.entries[0].path.ends_with(r"Applications\dead.exe"));
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(to_hex(&[0x43, 0x00, 0x3a, 0xff]), "43003aff");
        assert_eq!(from_hex("43003AFF"), Some(vec![0x43, 0x00, 0x3a, 0xff]));
        assert_eq!(from_hex(""), Some(Vec::new()));
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
    }

    #[test]
    fn cancelled_scan_returns_what_it_has() {
        let f = Fixture::new();
        f.populate();
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let mut sink = |_: &Progress| {};
        let mut control = Control::new(&cancel, &mut sink);
        assert!(scan_registry(&f.env(true), &mut control).entries.is_empty());
    }
}
