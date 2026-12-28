//! File enumeration and deletion (section 1.2).
//!
//! Implements G-10 (root guard), G-11 (enumeration through
//! [`win::fs::read_dir`]), G-12 (reparse points are never entered and never
//! deleted), G-13 (offline and recall-on-access entries are skipped), G-14
//! (age rule), G-15 (`DeleteFileW`, one retry after clearing read-only),
//! G-16/G-17 (permanent, never delayed), G-18 (empty old sub-directories are
//! removed, the root never), G-19 (re-check right before deleting), G-20
//! (one result per item, a failure never stops the run), G-21 (progress and
//! cancel) and G-22 (sizes and "freed").
//!
//! Every function takes its root folder as a parameter; nothing here knows
//! a real clean-up location.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::common::{
    Control, ItemOutcome, Progress, Stage, filetime_days_before, is_drive_path, is_drive_root,
    is_inside, normalize_path_text, wildcard_match,
};
use super::win;
use super::win::fs::{
    ATTR_DIRECTORY, ATTR_HIDDEN, ATTR_OFFLINE, ATTR_READONLY, ATTR_RECALL_ON_DATA_ACCESS,
    ATTR_RECALL_ON_OPEN, ATTR_REPARSE_POINT, ATTR_SYSTEM, DirEntry,
};

/// Attributes of entries whose data is not on this disk (G-13).
const NOT_LOCAL_ATTRS: u32 = ATTR_OFFLINE | ATTR_RECALL_ON_DATA_ACCESS | ATTR_RECALL_ON_OPEN;

/// Why a category root is "not usable" (G-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RootRejection {
    /// The resolved path is empty.
    Empty,
    /// The path is not a drive-letter path (for example a network share).
    NotLocal,
    /// The folder does not exist.
    Missing,
    /// The path is not a directory.
    NotDirectory,
    /// The folder is a reparse point.
    ReparsePoint,
    /// The path is a drive root.
    DriveRoot,
    /// The path is one of the folders that can never be a root, or contains
    /// one of them.
    Protected,
    /// The folder could not be examined (Windows error code).
    Unreadable(u32),
}

/// Rule G-10: decides whether a folder may be a category root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootGuard {
    forbidden: Vec<String>,
}

impl RootGuard {
    /// `forbidden` are the folders that can never be a root. In production
    /// these are `FOLDERID_Windows`, `FOLDERID_Profile`,
    /// `FOLDERID_ProgramData`, `FOLDERID_LocalAppData` and
    /// `FOLDERID_RoamingAppData`.
    pub fn new<P: AsRef<Path>>(forbidden: impl IntoIterator<Item = P>) -> RootGuard {
        RootGuard {
            forbidden: forbidden
                .into_iter()
                .map(|p| normalize_path_text(&p.as_ref().to_string_lossy()))
                .filter(|p| !p.is_empty())
                .collect(),
        }
    }

    /// The same guard with more forbidden folders (D-13 adds the system and
    /// program folders).
    pub fn with_extra<P: AsRef<Path>>(&self, extra: impl IntoIterator<Item = P>) -> RootGuard {
        let mut guard = self.clone();
        guard.forbidden.extend(
            extra
                .into_iter()
                .map(|p| normalize_path_text(&p.as_ref().to_string_lossy()))
                .filter(|p| !p.is_empty()),
        );
        guard
    }

    /// Checks a root. On success returns the absolute path to use.
    ///
    /// A root is rejected if it is empty, does not exist, is not a
    /// directory, is a reparse point, is a drive root, or equals one of the
    /// forbidden folders. Two stricter checks are CleanCraft's own: a root
    /// must be a drive-letter path, and a root that *contains* a forbidden
    /// folder is rejected as well.
    pub fn check(&self, root: &Path) -> Result<PathBuf, RootRejection> {
        if root.as_os_str().to_string_lossy().trim().is_empty() {
            return Err(RootRejection::Empty);
        }
        // The text as given must already be an absolute drive-letter path:
        // Windows would resolve `C:` or `temp` against the current
        // directory, which must never become a root.
        let given = normalize_path_text(root.as_os_str().to_string_lossy().trim());
        if is_drive_root(&given) {
            return Err(RootRejection::DriveRoot);
        }
        if !is_drive_path(&given) {
            return Err(RootRejection::NotLocal);
        }
        let full = win::fs::full_path(root).map_err(RootRejection::Unreadable)?;
        let normalized = normalize_path_text(&full.to_string_lossy());
        if normalized.is_empty() {
            return Err(RootRejection::Empty);
        }
        if !is_drive_path(&normalized) {
            return Err(RootRejection::NotLocal);
        }
        if is_drive_root(&normalized) {
            return Err(RootRejection::DriveRoot);
        }
        if self
            .forbidden
            .iter()
            .any(|f| *f == normalized || is_inside(f, &normalized))
        {
            return Err(RootRejection::Protected);
        }
        let info = match win::fs::file_info(&full) {
            Ok(i) => i,
            Err(win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND) => {
                return Err(RootRejection::Missing);
            }
            Err(code) => return Err(RootRejection::Unreadable(code)),
        };
        if info.attributes & ATTR_DIRECTORY == 0 {
            return Err(RootRejection::NotDirectory);
        }
        if info.attributes & ATTR_REPARSE_POINT != 0 {
            return Err(RootRejection::ReparsePoint);
        }
        Ok(full)
    }
}

/// How old an entry must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AgeRule {
    /// No age limit.
    None,
    /// G-14: creation time and last-write time are both earlier than
    /// now − N × 24 h.
    OlderThanDays(u32),
    /// D-13 `LastAccess`: N days have passed since a file was last accessed
    /// or a directory was created.
    LastAccessDays(u32),
}

/// Which files a rule may remove by attribute. The default allows all;
/// D-13 leaves read-only, system and hidden files unless its flags say
/// otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AttributeFilter {
    /// Read-only files may be removed.
    pub read_only: bool,
    /// System files may be removed.
    pub system: bool,
    /// Hidden files may be removed.
    pub hidden: bool,
}

impl Default for AttributeFilter {
    fn default() -> Self {
        AttributeFilter {
            read_only: true,
            system: true,
            hidden: true,
        }
    }
}

/// What the items of a rule are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RuleKind {
    /// Every matching file is an item.
    Files {
        /// Search sub-folders too.
        recursive: bool,
    },
    /// Every direct sub-folder of the root is one item, removed with its
    /// content (D-03, D-04). With `loose_files`, files directly in the root
    /// are items too.
    WholeSubfolders {
        /// Also offer files that lie directly in the root.
        loose_files: bool,
    },
    /// D-13 flag `0x40`: masks are matched against directories too; a
    /// matching directory is one item, removed with its content.
    FilesAndMatchingFolders {
        /// Search sub-folders too.
        recursive: bool,
    },
    /// `root` is not a folder but the one file the rule names (D-06 a).
    SingleFile,
}

/// One clean-up rule: a root, what to match, and the conditions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileRule {
    /// The category root (G-10), or the file itself for
    /// [`RuleKind::SingleFile`].
    pub root: PathBuf,
    /// What the items are.
    pub kind: RuleKind,
    /// File-name masks with `*` and `?`. Empty means every file.
    pub masks: Vec<String>,
    /// File names that are never touched (compared without case).
    pub exclude_names: Vec<String>,
    /// Age condition.
    pub age: AgeRule,
    /// Attribute condition.
    pub attributes: AttributeFilter,
    /// G-18: remove sub-directories that are empty afterwards.
    pub remove_empty_dirs: bool,
}

impl FileRule {
    /// All files below `root`, recursively, with G-18 clean-up of empty
    /// sub-directories.
    pub fn all_files_recursive(root: impl Into<PathBuf>, age: AgeRule) -> FileRule {
        FileRule {
            root: root.into(),
            kind: RuleKind::Files { recursive: true },
            masks: Vec::new(),
            exclude_names: Vec::new(),
            age,
            attributes: AttributeFilter::default(),
            remove_empty_dirs: true,
        }
    }

    /// Files matching `masks` in `root`.
    pub fn masked(
        root: impl Into<PathBuf>,
        masks: &[&str],
        recursive: bool,
        age: AgeRule,
    ) -> FileRule {
        FileRule {
            root: root.into(),
            kind: RuleKind::Files { recursive },
            masks: masks.iter().map(|m| (*m).to_owned()).collect(),
            exclude_names: Vec::new(),
            age,
            attributes: AttributeFilter::default(),
            remove_empty_dirs: false,
        }
    }

    /// Whole sub-folders of `root` (D-03, D-04).
    pub fn whole_subfolders(root: impl Into<PathBuf>, loose_files: bool, age: AgeRule) -> FileRule {
        FileRule {
            root: root.into(),
            kind: RuleKind::WholeSubfolders { loose_files },
            masks: Vec::new(),
            exclude_names: Vec::new(),
            age,
            attributes: AttributeFilter::default(),
            remove_empty_dirs: false,
        }
    }

    /// One named file (D-06 a).
    pub fn single_file(file: impl Into<PathBuf>, masks: &[&str], age: AgeRule) -> FileRule {
        FileRule {
            root: file.into(),
            kind: RuleKind::SingleFile,
            masks: masks.iter().map(|m| (*m).to_owned()).collect(),
            exclude_names: Vec::new(),
            age,
            attributes: AttributeFilter::default(),
            remove_empty_dirs: false,
        }
    }

    fn name_matches(&self, name: &str) -> bool {
        if self
            .exclude_names
            .iter()
            .any(|x| x.eq_ignore_ascii_case(name) || x.to_lowercase() == name.to_lowercase())
        {
            return false;
        }
        self.masks.is_empty() || self.masks.iter().any(|m| wildcard_match(m, name))
    }

    fn attributes_allowed(&self, attributes: u32) -> bool {
        (self.attributes.read_only || attributes & ATTR_READONLY == 0)
            && (self.attributes.system || attributes & ATTR_SYSTEM == 0)
            && (self.attributes.hidden || attributes & ATTR_HIDDEN == 0)
    }
}

/// The time limits derived from an [`AgeRule`] for one moment.
#[derive(Debug, Clone, Copy)]
struct Cutoff {
    rule: AgeRule,
    before: u64,
}

impl Cutoff {
    fn new(rule: AgeRule, now: DateTime<Utc>) -> Cutoff {
        let before = match rule {
            AgeRule::None => u64::MAX,
            AgeRule::OlderThanDays(d) | AgeRule::LastAccessDays(d) => filetime_days_before(now, d),
        };
        Cutoff { rule, before }
    }

    fn file_passes(&self, created: u64, last_write: u64, last_access: u64) -> bool {
        match self.rule {
            AgeRule::None => true,
            AgeRule::OlderThanDays(_) => created < self.before && last_write < self.before,
            AgeRule::LastAccessDays(_) => last_access < self.before,
        }
    }

    fn dir_passes(&self, created: u64, last_write: u64) -> bool {
        match self.rule {
            AgeRule::None => true,
            AgeRule::OlderThanDays(_) => created < self.before && last_write < self.before,
            AgeRule::LastAccessDays(_) => created < self.before,
        }
    }
}

/// One item found by a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanItem {
    /// Full path of the file, or of the folder for a whole-folder item.
    pub path: PathBuf,
    /// Size in bytes: the file size, or the sum of the file sizes in the
    /// folder (G-22).
    pub size: u64,
    /// Last-write time of the file or folder (FILETIME ticks), recorded for
    /// the re-check of G-19.
    pub last_write: u64,
    /// True for a whole-folder item.
    pub is_folder: bool,
    /// Number of files: 1, or the files in the folder.
    pub files: u64,
}

/// What scanning one rule found.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct RuleScan {
    /// The items, in enumeration order.
    pub items: Vec<ScanItem>,
    /// Sum of the item sizes.
    pub size: u64,
    /// Number of files in all items.
    pub files: u64,
    /// Sub-folders that could not be read and were left out.
    pub unreadable_folders: u64,
}

impl RuleScan {
    fn push(&mut self, item: ScanItem) {
        self.size = self.size.saturating_add(item.size);
        self.files = self.files.saturating_add(item.files);
        self.items.push(item);
    }
}

fn entry_is_local_plain(e: &DirEntry) -> bool {
    e.attributes & (ATTR_REPARSE_POINT | NOT_LOCAL_ATTRS) == 0
}

/// What a folder holds, measured without entering reparse points.
struct TreeMeasure {
    size: u64,
    files: u64,
    /// Every file passes the rule's age and attribute conditions and no
    /// entry is a reparse point or a placeholder.
    removable: bool,
    readable: bool,
}

fn measure_tree(rule: &FileRule, cutoff: &Cutoff, dir: &Path) -> TreeMeasure {
    let mut m = TreeMeasure {
        size: 0,
        files: 0,
        removable: true,
        readable: true,
    };
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = match win::fs::read_dir(&current) {
            Ok(e) => e,
            Err(_) => {
                m.readable = false;
                m.removable = false;
                continue;
            }
        };
        for e in entries {
            if !entry_is_local_plain(&e) {
                m.removable = false;
                continue;
            }
            if e.is_dir() {
                stack.push(current.join(&e.name));
            } else {
                m.size = m.size.saturating_add(e.size);
                m.files += 1;
                if !cutoff.file_passes(e.created, e.last_write, e.last_access)
                    || !rule.attributes_allowed(e.attributes)
                {
                    m.removable = false;
                }
            }
        }
    }
    m
}

fn folder_item(rule: &FileRule, cutoff: &Cutoff, path: PathBuf, e: &DirEntry) -> Option<ScanItem> {
    // The times of a folder are read from the folder itself: the copy that
    // the parent's enumeration returns can lag behind, and the re-check of
    // G-19 compares against the folder itself.
    let e = &single_file_entry(&path)
        .ok()
        .filter(|own| own.is_dir() && entry_is_local_plain(own) && entry_is_local_plain(e))?;
    if !cutoff.dir_passes(e.created, e.last_write) {
        return None;
    }
    let m = measure_tree(rule, cutoff, &path);
    // A folder is offered only as a whole: if something in it is too new,
    // protected or not removable, the folder is left out.
    if !m.removable || !m.readable {
        return None;
    }
    Some(ScanItem {
        path,
        size: m.size,
        last_write: e.last_write,
        is_folder: true,
        files: m.files,
    })
}

fn file_item(rule: &FileRule, cutoff: &Cutoff, path: PathBuf, e: &DirEntry) -> Option<ScanItem> {
    let name = e.name.to_string_lossy();
    if !rule.name_matches(&name)
        || !rule.attributes_allowed(e.attributes)
        || !cutoff.file_passes(e.created, e.last_write, e.last_access)
    {
        return None;
    }
    Some(ScanItem {
        path,
        size: e.size,
        last_write: e.last_write,
        is_folder: false,
        files: 1,
    })
}

fn single_file_entry(path: &Path) -> Result<DirEntry, u32> {
    let info = win::fs::file_info(path)?;
    Ok(DirEntry {
        name: path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default(),
        attributes: info.attributes,
        size: info.size,
        created: info.created,
        last_write: info.last_write,
        last_access: info.last_access,
    })
}

/// Scans one rule (G-02: reads only). Returns the rejection when the root
/// fails G-10.
pub fn scan_rule(
    rule: &FileRule,
    guard: &RootGuard,
    now: DateTime<Utc>,
    category: &str,
    control: &mut Control<'_>,
) -> Result<RuleScan, RootRejection> {
    let cutoff = Cutoff::new(rule.age, now);
    let mut scan = RuleScan::default();

    if rule.kind == RuleKind::SingleFile {
        let full = win::fs::full_path(&rule.root).map_err(RootRejection::Unreadable)?;
        if !is_drive_path(&normalize_path_text(&full.to_string_lossy())) {
            return Err(RootRejection::NotLocal);
        }
        match single_file_entry(&full) {
            Ok(e) => {
                if !e.is_dir()
                    && entry_is_local_plain(&e)
                    && let Some(item) = file_item(rule, &cutoff, full, &e)
                {
                    scan.push(item);
                }
            }
            Err(win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND) => {}
            Err(code) => return Err(RootRejection::Unreadable(code)),
        }
        return Ok(scan);
    }

    let root = guard.check(&rule.root)?;
    let (recursive, folders_as_items, match_folders, loose_files) = match rule.kind {
        RuleKind::Files { recursive } => (recursive, false, false, true),
        RuleKind::WholeSubfolders { loose_files } => (false, true, false, loose_files),
        RuleKind::FilesAndMatchingFolders { recursive } => (recursive, false, true, true),
        RuleKind::SingleFile => (false, false, false, false),
    };
    let mut stack = vec![root.clone()];
    let mut is_root = true;
    while let Some(dir) = stack.pop() {
        if control.cancelled() {
            break;
        }
        let entries = match win::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(code) => {
                if is_root {
                    return Err(RootRejection::Unreadable(code));
                }
                scan.unreadable_folders += 1;
                continue;
            }
        };
        is_root = false;
        for e in entries {
            // G-12, G-13
            if !entry_is_local_plain(&e) {
                continue;
            }
            let path = dir.join(&e.name);
            if e.is_dir() {
                let as_item = folders_as_items
                    || (match_folders && rule.name_matches(&e.name.to_string_lossy()));
                if as_item {
                    if let Some(item) = folder_item(rule, &cutoff, path, &e) {
                        scan.push(item);
                    }
                } else if recursive {
                    stack.push(path);
                }
            } else if loose_files && let Some(item) = file_item(rule, &cutoff, path, &e) {
                scan.push(item);
            }
        }
        control.report(&Progress::items(
            Stage::Scanning,
            category,
            scan.items.len() as u64,
            None,
        ));
    }
    Ok(scan)
}

/// The result of one item (G-20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItemResult {
    /// Full path of the item. Meant for the "details" list.
    pub path: String,
    /// Size recorded by the scan.
    pub size: u64,
    /// What happened.
    pub outcome: ItemOutcome,
}

/// The summary of cleaning one rule or category (G-20, G-22).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct CleanReport {
    /// One result per item, in the order processed.
    pub results: Vec<ItemResult>,
    /// Bytes of the items with result `removed`.
    pub bytes_freed: u64,
    /// Items removed.
    pub removed: u64,
    /// Items skipped or failed.
    pub skipped: u64,
    /// True if the run was cancelled before all items were processed.
    pub cancelled: bool,
}

impl CleanReport {
    /// Adds one result and updates the totals.
    pub fn push(&mut self, path: String, size: u64, outcome: ItemOutcome) {
        if outcome.is_removed() {
            self.bytes_freed = self.bytes_freed.saturating_add(size);
            self.removed += 1;
        } else {
            self.skipped += 1;
        }
        self.results.push(ItemResult {
            path,
            size,
            outcome,
        });
    }

    /// Appends another report.
    pub fn merge(&mut self, other: CleanReport) {
        self.bytes_freed = self.bytes_freed.saturating_add(other.bytes_freed);
        self.removed += other.removed;
        self.skipped += other.skipped;
        self.cancelled |= other.cancelled;
        self.results.extend(other.results);
    }
}

/// Deletes one file with `DeleteFileW`; for a read-only file the attribute
/// is cleared and the delete retried once (G-15).
fn delete_one(path: &Path, attributes: u32) -> Result<(), u32> {
    match win::fs::delete_file(path) {
        Ok(()) => Ok(()),
        Err(win::ERROR_ACCESS_DENIED) if attributes & ATTR_READONLY != 0 => {
            win::fs::set_attributes(path, attributes & !ATTR_READONLY)
                .map_err(|_| win::ERROR_ACCESS_DENIED)?;
            win::fs::delete_file(path)
        }
        Err(code) => Err(code),
    }
}

/// Checks that every folder between the root and the item is still a plain
/// directory (G-12): a folder that was replaced by a junction since the scan
/// must not be followed.
fn ancestors_are_plain(root_norm: &str, item: &Path, checked: &mut HashSet<String>) -> bool {
    let mut current = item.parent();
    while let Some(dir) = current {
        let norm = normalize_path_text(&dir.to_string_lossy());
        if norm == root_norm || !is_inside(&norm, root_norm) {
            break;
        }
        if !checked.contains(&norm) {
            match win::fs::file_info(dir) {
                Ok(i)
                    if i.attributes & ATTR_DIRECTORY != 0
                        && i.attributes & ATTR_REPARSE_POINT == 0 => {}
                _ => return false,
            }
            checked.insert(norm);
        }
        current = dir.parent();
    }
    true
}

/// Removes the content of a folder item and the folder itself. Reparse
/// points and placeholders inside are neither entered nor deleted, so the
/// folder then stays.
fn delete_tree(rule: &FileRule, dir: &Path) -> Result<(), u32> {
    let mut first_error: Option<u32> = None;
    // (path, entered) pairs give a post-order walk without recursion.
    let mut stack: Vec<(PathBuf, bool)> = vec![(dir.to_path_buf(), false)];
    while let Some((current, entered)) = stack.pop() {
        if entered {
            if let Err(code) = win::fs::remove_dir(&current) {
                first_error.get_or_insert(code);
            }
            continue;
        }
        let entries = match win::fs::read_dir(&current) {
            Ok(e) => e,
            Err(code) => {
                first_error.get_or_insert(code);
                continue;
            }
        };
        stack.push((current.clone(), true));
        for e in entries {
            if !entry_is_local_plain(&e) {
                first_error.get_or_insert(win::ERROR_DIR_NOT_EMPTY);
                continue;
            }
            let path = current.join(&e.name);
            if e.is_dir() {
                stack.push((path, false));
            } else if !rule.attributes_allowed(e.attributes) {
                first_error.get_or_insert(win::ERROR_ACCESS_DENIED);
            } else if let Err(code) = delete_one(&path, e.attributes) {
                first_error.get_or_insert(code);
            }
        }
    }
    match first_error {
        None => Ok(()),
        Some(code) => Err(code),
    }
}

/// G-19 and deletion for one item.
fn clean_item(rule: &FileRule, cutoff: &Cutoff, item: &ScanItem) -> ItemOutcome {
    let entry = match single_file_entry(&item.path) {
        Ok(e) => e,
        Err(win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND) => {
            return ItemOutcome::SkippedChanged;
        }
        Err(win::ERROR_ACCESS_DENIED) => return ItemOutcome::SkippedAccessDenied,
        Err(code) => return ItemOutcome::Failed(code),
    };
    // G-12, G-13, and the item must still be what the scan saw.
    if !entry_is_local_plain(&entry)
        || entry.is_dir() != item.is_folder
        || entry.last_write != item.last_write
    {
        return ItemOutcome::SkippedChanged;
    }
    if item.is_folder {
        if !cutoff.dir_passes(entry.created, entry.last_write) {
            return ItemOutcome::SkippedChanged;
        }
        let m = measure_tree(rule, cutoff, &item.path);
        if !m.removable || !m.readable || m.size != item.size || m.files != item.files {
            return ItemOutcome::SkippedChanged;
        }
        match delete_tree(rule, &item.path) {
            Ok(()) => ItemOutcome::Removed,
            Err(code) => ItemOutcome::from_delete_error(code),
        }
    } else {
        if entry.size != item.size || file_item(rule, cutoff, item.path.clone(), &entry).is_none() {
            return ItemOutcome::SkippedChanged;
        }
        match delete_one(&item.path, entry.attributes) {
            Ok(()) => ItemOutcome::Removed,
            Err(code) => ItemOutcome::from_delete_error(code),
        }
    }
}

/// G-18: removes sub-directories of `root` that are empty and themselves
/// pass the age rule, bottom-up. The root itself is never removed. Age is
/// judged on the directory's current times.
fn remove_empty_dirs(root: &Path, cutoff: &Cutoff) {
    // `Some(times)` marks a folder whose children have been pushed.
    let mut stack: Vec<(PathBuf, Option<(u64, u64)>)> = Vec::new();
    let push_children = |dir: &Path, stack: &mut Vec<(PathBuf, Option<(u64, u64)>)>| {
        if let Ok(entries) = win::fs::read_dir(dir) {
            for e in entries {
                if e.is_dir() && entry_is_local_plain(&e) {
                    stack.push((dir.join(&e.name), None));
                }
            }
        }
    };
    push_children(root, &mut stack);
    while let Some((dir, entered)) = stack.pop() {
        if let Some((created, last_write)) = entered {
            if cutoff.dir_passes(created, last_write) {
                // Fails for a folder that is not empty; that is the test.
                let _ = win::fs::remove_dir(&dir);
            }
            continue;
        }
        // The folder's own times, read before anything below it is removed
        // by this pass (the copy in the parent's enumeration can lag). A
        // folder whose files were deleted in this run has a new last-write
        // time and therefore stays until a later run.
        let Ok(own) = win::fs::file_info(&dir) else {
            continue;
        };
        stack.push((dir.clone(), Some((own.created, own.last_write))));
        push_children(&dir, &mut stack);
    }
}

/// Removes the given items of one rule (G-15..G-22). `items` normally come
/// from [`scan_rule`] with the same rule; anything that no longer matches is
/// skipped as "changed since scan".
pub fn clean_rule(
    rule: &FileRule,
    guard: &RootGuard,
    items: &[ScanItem],
    now: DateTime<Utc>,
    category: &str,
    control: &mut Control<'_>,
) -> CleanReport {
    let mut report = CleanReport::default();
    let cutoff = Cutoff::new(rule.age, now);
    let total = items.len() as u64;

    let root = if rule.kind == RuleKind::SingleFile {
        win::fs::full_path(&rule.root).ok()
    } else {
        guard.check(&rule.root).ok()
    };
    let Some(root) = root else {
        for item in items {
            report.push(
                item.path.to_string_lossy().into_owned(),
                item.size,
                ItemOutcome::SkippedChanged,
            );
        }
        return report;
    };
    let root_norm = normalize_path_text(&root.to_string_lossy());
    let mut checked_dirs: HashSet<String> = HashSet::new();

    for (index, item) in items.iter().enumerate() {
        if control.cancelled() {
            report.cancelled = true;
            break;
        }
        let item_norm = normalize_path_text(&item.path.to_string_lossy());
        // The item path must already be in its absolute form: a path with
        // `..` or a relative path could name something outside the root.
        let is_canonical = win::fs::full_path(&item.path)
            .is_ok_and(|full| normalize_path_text(&full.to_string_lossy()) == item_norm);
        let in_scope = if !is_canonical {
            false
        } else if rule.kind == RuleKind::SingleFile {
            item_norm == root_norm
        } else {
            is_inside(&item_norm, &root_norm)
                && ancestors_are_plain(&root_norm, &item.path, &mut checked_dirs)
        };
        let outcome = if in_scope {
            clean_item(rule, &cutoff, item)
        } else {
            ItemOutcome::SkippedChanged
        };
        report.push(item.path.to_string_lossy().into_owned(), item.size, outcome);
        if index % 32 == 31 || index + 1 == items.len() {
            control.report(&Progress::items(
                Stage::Cleaning,
                category,
                index as u64 + 1,
                Some(total),
            ));
        }
    }

    if rule.remove_empty_dirs && rule.kind != RuleKind::SingleFile && !report.cancelled {
        remove_empty_dirs(&root, &cutoff);
    }
    report
}

/// True if any file below `root` cannot be opened with share mode 0, which
/// means another program has it open (D-18, B-04). Reparse points are not
/// entered.
pub fn any_file_in_use(root: &Path) -> bool {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = win::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries {
            if !entry_is_local_plain(&e) {
                continue;
            }
            let path = dir.join(&e.name);
            if e.is_dir() {
                stack.push(path);
            } else if win::fs::probe_open(&path, win::fs::GENERIC_READ, win::fs::SHARE_NONE)
                == Err(win::ERROR_SHARING_VIOLATION)
            {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::common::parse_utc;
    use crate::engine::testutil::{TempDir, age, make_junction, with_control, write_file};
    use std::sync::atomic::{AtomicBool, Ordering};

    fn now() -> DateTime<Utc> {
        Utc::now()
    }

    fn open_guard() -> RootGuard {
        RootGuard::new(Vec::<PathBuf>::new())
    }

    fn scan(rule: &FileRule, guard: &RootGuard) -> Result<RuleScan, RootRejection> {
        with_control(|c| scan_rule(rule, guard, now(), "T", c))
    }

    fn clean(rule: &FileRule, guard: &RootGuard, items: &[ScanItem]) -> CleanReport {
        with_control(|c| clean_rule(rule, guard, items, now(), "T", c))
    }

    #[test]
    fn g10_root_guard_rejections() {
        let tmp = TempDir::new("g10");
        let protected = tmp.path().join("profile");
        let inner = protected.join("AppData");
        std::fs::create_dir_all(&inner).expect("dirs");
        let file = tmp.path().join("file.txt");
        write_file(&file, b"x");
        let good = tmp.path().join("good");
        std::fs::create_dir_all(&good).expect("dir");
        let guard = RootGuard::new([&inner]);

        assert_eq!(guard.check(Path::new("")), Err(RootRejection::Empty));
        assert_eq!(guard.check(Path::new("   ")), Err(RootRejection::Empty));
        assert_eq!(
            guard.check(&tmp.path().join("missing")),
            Err(RootRejection::Missing)
        );
        assert_eq!(guard.check(&file), Err(RootRejection::NotDirectory));
        assert_eq!(
            guard.check(Path::new(r"C:\")),
            Err(RootRejection::DriveRoot)
        );
        assert_eq!(guard.check(Path::new("C:")), Err(RootRejection::DriveRoot));
        // Relative paths would be resolved against the current directory.
        assert_eq!(guard.check(Path::new("good")), Err(RootRejection::NotLocal));
        assert_eq!(
            guard.check(Path::new(r"C:good")),
            Err(RootRejection::NotLocal)
        );
        assert_eq!(
            guard.check(Path::new(r"\\server\share\temp")),
            Err(RootRejection::NotLocal)
        );
        // Equal to a forbidden folder, in another spelling.
        let spelled = PathBuf::from(format!("{}\\", inner.to_string_lossy().to_uppercase()));
        assert_eq!(guard.check(&spelled), Err(RootRejection::Protected));
        // A folder that contains a forbidden folder.
        assert_eq!(guard.check(&protected), Err(RootRejection::Protected));
        // A folder inside a forbidden folder is fine (for example Temp).
        let temp = inner.join("Temp");
        std::fs::create_dir_all(&temp).expect("dir");
        assert_eq!(guard.check(&temp), Ok(temp.clone()));
        assert_eq!(guard.check(&good), Ok(good.clone()));
        // The extra list of D-13.
        assert_eq!(
            guard.with_extra([&good]).check(&good),
            Err(RootRejection::Protected)
        );
    }

    #[test]
    fn g10_reparse_point_root_is_rejected() {
        let tmp = TempDir::new("g10r");
        let target = tmp.path().join("target");
        std::fs::create_dir_all(&target).expect("dir");
        let link = tmp.path().join("link");
        if !make_junction(&link, &target) {
            return;
        }
        assert_eq!(open_guard().check(&link), Err(RootRejection::ReparsePoint));
        let rule = FileRule::all_files_recursive(&link, AgeRule::None);
        assert_eq!(scan(&rule, &open_guard()), Err(RootRejection::ReparsePoint));
    }

    #[test]
    fn g12_junctions_are_not_followed_and_not_deleted() {
        let tmp = TempDir::new("g12");
        let outside = tmp.path().join("outside");
        write_file(&outside.join("precious.txt"), b"keep me");
        let root = tmp.path().join("root");
        write_file(&root.join("a.tmp"), b"aaaa");
        write_file(&root.join("sub").join("b.tmp"), b"bb");
        let link = root.join("sub").join("link");
        if !make_junction(&link, &outside) {
            return;
        }
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        let names: Vec<String> = found
            .items
            .iter()
            .map(|i| {
                i.path
                    .file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(names.contains(&"a.tmp".to_owned()) && names.contains(&"b.tmp".to_owned()));
        assert!(!names.contains(&"precious.txt".to_owned()));
        assert_eq!(found.size, 6);

        let report = clean(&rule, &open_guard(), &found.items);
        assert_eq!(report.removed, 2);
        assert_eq!(report.bytes_freed, 6);
        // The junction, its folder and the data behind it are untouched.
        assert!(outside.join("precious.txt").exists());
        assert!(link.exists());
        assert!(root.join("sub").exists());
        assert!(root.exists());
    }

    #[test]
    fn g12_folder_swapped_for_a_junction_after_the_scan_is_not_followed() {
        let tmp = TempDir::new("g12swap");
        let outside = tmp.path().join("outside");
        write_file(&outside.join("b.tmp"), b"bb");
        let root = tmp.path().join("root");
        write_file(&root.join("sub").join("b.tmp"), b"bb");
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        assert_eq!(found.items.len(), 1);
        // Replace the sub-folder by a junction to a folder with a file of the
        // same name and size.
        std::fs::remove_dir_all(root.join("sub")).expect("remove");
        if !make_junction(&root.join("sub"), &outside) {
            return;
        }
        let report = clean(&rule, &open_guard(), &found.items);
        assert_eq!(report.removed, 0);
        assert_eq!(report.results[0].outcome, ItemOutcome::SkippedChanged);
        assert!(outside.join("b.tmp").exists());
    }

    #[test]
    fn g14_age_needs_both_times_to_be_old() {
        let tmp = TempDir::new("g14");
        let root = tmp.path().join("root");
        let t = now();
        let old = root.join("old.tmp");
        let fresh = root.join("fresh.tmp");
        let old_created_new_write = root.join("rewritten.tmp");
        let new_created_old_write = root.join("copied.tmp");
        let edge = root.join("edge.tmp");
        for f in [
            &old,
            &fresh,
            &old_created_new_write,
            &new_created_old_write,
            &edge,
        ] {
            write_file(f, b"12345");
        }
        age(&old, t, 8);
        crate::engine::testutil::set_times(
            &old_created_new_write,
            t - chrono::Duration::days(30),
            t - chrono::Duration::days(1),
        );
        crate::engine::testutil::set_times(
            &new_created_old_write,
            t - chrono::Duration::days(1),
            t - chrono::Duration::days(30),
        );
        // Just short of seven days.
        age(&edge, t, 6);

        let rule = FileRule::all_files_recursive(&root, AgeRule::OlderThanDays(7));
        let found = with_control(|c| scan_rule(&rule, &open_guard(), t, "T", c)).expect("scan");
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].path, old);
        // Without an age limit everything is found.
        let all = FileRule::all_files_recursive(&root, AgeRule::None);
        assert_eq!(scan(&all, &open_guard()).expect("scan").items.len(), 5);
    }

    #[test]
    fn g15_read_only_files_are_deleted_after_one_retry() {
        let tmp = TempDir::new("g15");
        let root = tmp.path().join("root");
        let file = root.join("ro.tmp");
        write_file(&file, b"abc");
        let mut perms = std::fs::metadata(&file).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).expect("set read-only");
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        let report = clean(&rule, &open_guard(), &found.items);
        assert_eq!(report.results[0].outcome, ItemOutcome::Removed);
        assert!(!file.exists());
    }

    #[test]
    fn g18_empty_old_folders_go_but_the_root_stays() {
        let tmp = TempDir::new("g18");
        let root = tmp.path().join("root");
        let t = now();
        // An empty old folder, an empty new folder, a folder that still has
        // a (too new) file.
        std::fs::create_dir_all(root.join("empty-old").join("nested")).expect("dirs");
        std::fs::create_dir_all(root.join("empty-new")).expect("dirs");
        write_file(&root.join("busy").join("new.tmp"), b"n");
        age(&root.join("empty-old").join("nested"), t, 20);
        age(&root.join("empty-old"), t, 20);
        age(&root.join("busy"), t, 20);
        let rule = FileRule::all_files_recursive(&root, AgeRule::OlderThanDays(7));
        let found = with_control(|c| scan_rule(&rule, &open_guard(), t, "T", c)).expect("scan");
        assert!(found.items.is_empty());
        let report = with_control(|c| clean_rule(&rule, &open_guard(), &[], t, "T", c));
        assert_eq!(report.removed, 0);
        assert!(!root.join("empty-old").exists());
        assert!(root.join("empty-new").exists());
        assert!(root.join("busy").join("new.tmp").exists());
        assert!(root.exists());

        // With no age limit an emptied folder goes at once; the root stays.
        let root2 = tmp.path().join("root2");
        write_file(&root2.join("sub").join("x.bin"), b"x");
        let rule2 = FileRule::all_files_recursive(&root2, AgeRule::None);
        let found2 = scan(&rule2, &open_guard()).expect("scan");
        clean(&rule2, &open_guard(), &found2.items);
        assert!(!root2.join("sub").exists());
        assert!(root2.exists());
    }

    #[test]
    fn g19_changed_items_are_skipped() {
        let tmp = TempDir::new("g19");
        let root = tmp.path().join("root");
        let t = now();
        let same = root.join("same.tmp");
        let grown = root.join("grown.tmp");
        let touched = root.join("touched.tmp");
        let gone = root.join("gone.tmp");
        let became_dir = root.join("became-dir.tmp");
        for f in [&same, &grown, &touched, &gone, &became_dir] {
            write_file(f, b"12345");
            age(f, t, 10);
        }
        let rule = FileRule::all_files_recursive(&root, AgeRule::OlderThanDays(7));
        let found = with_control(|c| scan_rule(&rule, &open_guard(), t, "T", c)).expect("scan");
        assert_eq!(found.items.len(), 5);

        // Size changed, but times put back to the scanned values.
        write_file(&grown, b"1234567890");
        age(&grown, t, 10);
        // Same size, newer write time: no longer passes the age rule either.
        write_file(&touched, b"54321");
        std::fs::remove_file(&gone).expect("remove");
        std::fs::remove_file(&became_dir).expect("remove");
        std::fs::create_dir(&became_dir).expect("mkdir");

        let report = with_control(|c| clean_rule(&rule, &open_guard(), &found.items, t, "T", c));
        let outcome = |p: &Path| {
            report
                .results
                .iter()
                .find(|r| Path::new(&r.path) == p)
                .expect("result")
                .outcome
        };
        assert_eq!(outcome(&same), ItemOutcome::Removed);
        for p in [&grown, &touched, &gone, &became_dir] {
            assert_eq!(outcome(p), ItemOutcome::SkippedChanged, "{}", p.display());
        }
        assert!(grown.exists() && touched.exists());
        assert_eq!(report.removed, 1);
        assert_eq!(report.skipped, 4);
        // G-22: freed counts only removed items.
        assert_eq!(report.bytes_freed, 5);
    }

    #[test]
    fn g19_items_outside_the_root_are_never_deleted() {
        let tmp = TempDir::new("g19o");
        let root = tmp.path().join("root");
        std::fs::create_dir_all(&root).expect("dir");
        let outside = tmp.path().join("outside.tmp");
        write_file(&outside, b"1");
        let info = win::fs::file_info(&outside).expect("info");
        let forged = ScanItem {
            path: outside.clone(),
            size: 1,
            last_write: info.last_write,
            is_folder: false,
            files: 1,
        };
        let sneaky = ScanItem {
            path: root.join("..").join("outside.tmp"),
            ..forged.clone()
        };
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let report = clean(&rule, &open_guard(), &[forged, sneaky]);
        assert_eq!(report.removed, 0);
        assert!(outside.exists());
    }

    #[test]
    fn g20_file_in_use_is_skipped_and_the_run_continues() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = TempDir::new("g20");
        let root = tmp.path().join("root");
        let held = root.join("a-held.tmp");
        let free = root.join("b-free.tmp");
        write_file(&held, b"hh");
        write_file(&free, b"f");
        // Open without FILE_SHARE_DELETE.
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1)
            .open(&held)
            .expect("hold");
        // Share mode 0 fails as soon as any other handle is open (B-04, D-18).
        assert!(any_file_in_use(&root));
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        let report = clean(&rule, &open_guard(), &found.items);
        drop(handle);
        let by = |p: &Path| {
            report
                .results
                .iter()
                .find(|r| Path::new(&r.path) == p)
                .expect("result")
                .outcome
        };
        assert_eq!(by(&held), ItemOutcome::SkippedInUse);
        assert_eq!(by(&free), ItemOutcome::Removed);
        assert!(held.exists());

        assert!(!any_file_in_use(&root));
    }

    #[test]
    fn g21_cancel_stops_before_the_next_item() {
        let tmp = TempDir::new("g21");
        let root = tmp.path().join("root");
        for i in 0..5 {
            write_file(&root.join(format!("{i}.tmp")), b"x");
        }
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        let cancel = AtomicBool::new(true);
        let mut sink = |_: &Progress| {};
        let mut control = Control::new(&cancel, &mut sink);
        let report = clean_rule(&rule, &open_guard(), &found.items, now(), "T", &mut control);
        assert!(report.cancelled);
        assert!(report.results.is_empty());
        assert_eq!(std::fs::read_dir(&root).expect("dir").count(), 5);

        // Progress is reported while cleaning.
        cancel.store(false, Ordering::Relaxed);
        let mut seen = Vec::new();
        let mut sink = |p: &Progress| seen.push(p.clone());
        let mut control = Control::new(&cancel, &mut sink);
        let report = clean_rule(&rule, &open_guard(), &found.items, now(), "T", &mut control);
        assert_eq!(report.removed, 5);
        let last = seen.last().expect("progress");
        assert_eq!(last.stage, Stage::Cleaning);
        assert_eq!(last.items_done, 5);
        assert_eq!(last.items_total, Some(5));
    }

    #[test]
    fn masks_exclusions_and_non_recursive_search() {
        let tmp = TempDir::new("masks");
        let root = tmp.path().join("CBS");
        for name in ["CBS.log", "CbsPersist_1.log", "old.cab", "trace.etl"] {
            write_file(&root.join(name), b"1");
        }
        write_file(&root.join("deeper").join("x.etl"), b"1");
        let mut all_but_active = FileRule::masked(&root, &[], false, AgeRule::None);
        all_but_active.exclude_names = vec![String::from("cbs.LOG")];
        let found = scan(&all_but_active, &open_guard()).expect("scan");
        assert_eq!(found.items.len(), 3);
        assert!(
            found
                .items
                .iter()
                .all(|i| i.path.file_name().expect("n") != "CBS.log")
        );

        let etl = FileRule::masked(&root, &["*.etl"], false, AgeRule::None);
        assert_eq!(scan(&etl, &open_guard()).expect("scan").items.len(), 1);
        let etl_deep = FileRule::masked(&root, &["*.etl"], true, AgeRule::None);
        assert_eq!(scan(&etl_deep, &open_guard()).expect("scan").items.len(), 2);
        // A masked, non-recursive rule leaves folders alone.
        let report = clean(
            &etl,
            &open_guard(),
            &scan(&etl, &open_guard()).expect("scan").items,
        );
        assert_eq!(report.removed, 1);
        assert!(root.join("deeper").join("x.etl").exists());
        assert!(root.join("CBS.log").exists());
    }

    #[test]
    fn whole_subfolders_are_offered_only_when_everything_in_them_is_old() {
        let tmp = TempDir::new("whole");
        let root = tmp.path().join("ReportArchive");
        let t = parse_utc("2026-06-01T00:00:00Z").expect("time");
        let old = root.join("Report-old");
        let mixed = root.join("Report-mixed");
        let fresh = root.join("Report-new");
        for (dir, file_age) in [(&old, 60), (&mixed, 2), (&fresh, 1)] {
            write_file(&dir.join("Report.wer"), b"0123456789");
            write_file(&dir.join("inner").join("dump.bin"), b"01234");
            age(&dir.join("inner").join("dump.bin"), t, 60);
            age(&dir.join("Report.wer"), t, file_age);
            age(&dir.join("inner"), t, 60);
        }
        age(&old, t, 60);
        age(&mixed, t, 60);
        age(&fresh, t, 1);
        write_file(&root.join("loose.txt"), b"l");
        age(&root.join("loose.txt"), t, 60);

        let rule = FileRule::whole_subfolders(&root, false, AgeRule::OlderThanDays(30));
        let found = with_control(|c| scan_rule(&rule, &open_guard(), t, "T", c)).expect("scan");
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].path, old);
        assert!(found.items[0].is_folder);
        assert_eq!(found.items[0].size, 15);
        assert_eq!(found.items[0].files, 2);

        let with_loose = FileRule::whole_subfolders(&root, true, AgeRule::OlderThanDays(30));
        let both =
            with_control(|c| scan_rule(&with_loose, &open_guard(), t, "T", c)).expect("scan");
        assert_eq!(both.items.len(), 2);

        let report = with_control(|c| clean_rule(&rule, &open_guard(), &found.items, t, "T", c));
        assert_eq!(report.removed, 1);
        assert_eq!(report.bytes_freed, 15);
        assert!(!old.exists());
        assert!(mixed.exists() && fresh.exists() && root.join("loose.txt").exists());
    }

    #[test]
    fn whole_subfolder_changed_since_scan_is_skipped() {
        let tmp = TempDir::new("whole19");
        let root = tmp.path().join("root");
        let dir = root.join("report");
        write_file(&dir.join("a.bin"), b"aaaa");
        let rule = FileRule::whole_subfolders(&root, false, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        assert_eq!(found.items.len(), 1);
        write_file(&dir.join("added-later.bin"), b"bb");
        let report = clean(&rule, &open_guard(), &found.items);
        assert_eq!(report.results[0].outcome, ItemOutcome::SkippedChanged);
        assert!(dir.join("a.bin").exists());
    }

    #[test]
    fn single_file_rule() {
        let tmp = TempDir::new("single");
        let dump = tmp.path().join("Memory.dmp");
        let other = tmp.path().join("other.dmp");
        let not_dump = tmp.path().join("ntoskrnl.exe");
        for f in [&dump, &other, &not_dump] {
            write_file(f, b"12345678");
        }
        let guard = RootGuard::new([tmp.path()]);
        let rule = FileRule::single_file(&dump, &["*.dmp"], AgeRule::None);
        let found = scan(&rule, &guard).expect("scan");
        assert_eq!(found.items.len(), 1);
        // A value that names something else than a dump file gives nothing.
        let wrong = FileRule::single_file(&not_dump, &["*.dmp"], AgeRule::None);
        assert!(scan(&wrong, &guard).expect("scan").items.is_empty());
        // Missing file: nothing, no error.
        let missing = FileRule::single_file(tmp.path().join("no.dmp"), &["*.dmp"], AgeRule::None);
        assert!(scan(&missing, &guard).expect("scan").items.is_empty());
        // Only the named file can be deleted through the rule.
        let forged = ScanItem {
            path: other.clone(),
            ..found.items[0].clone()
        };
        let report = clean(&rule, &guard, &[forged, found.items[0].clone()]);
        assert_eq!(report.removed, 1);
        assert!(!dump.exists() && other.exists() && not_dump.exists());
    }

    #[test]
    fn rejected_root_at_clean_time_skips_everything() {
        let tmp = TempDir::new("reject");
        let root = tmp.path().join("root");
        write_file(&root.join("a.tmp"), b"a");
        let rule = FileRule::all_files_recursive(&root, AgeRule::None);
        let found = scan(&rule, &open_guard()).expect("scan");
        let strict = RootGuard::new([&root]);
        let report = clean(&rule, &strict, &found.items);
        assert_eq!(report.removed, 0);
        assert_eq!(report.results[0].outcome, ItemOutcome::SkippedChanged);
        assert!(root.join("a.tmp").exists());
    }
}
