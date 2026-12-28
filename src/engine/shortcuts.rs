//! Broken shortcuts (section 6).
//!
//! Implements S-01..S-03 (which folders and files are examined), S-04..S-07
//! (reading a shortcut without resolving it, and the broken test built on
//! T-01..T-04), S-08 (removal by moving into the undo store) and S-09
//! (restore).
//!
//! The folders come in through [`ShortcutEnv`]; the real known folders are
//! passed only by [`crate::engine::system`].

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::common::{
    Control, EngineError, ItemOutcome, Progress, Stage, format_utc, is_inside, normalize_path_text,
};
use super::datafiles::{DataDir, Loaded, read_json, write_json_atomic};
use super::registry::backup::{RestoreItem, RestoreReport, create_backup_folder};
use super::target::{PathEnvironment, TargetState, target_state};
use super::win;
use super::win::shell::{ComApartment, SLDF_HAS_DARWINID, ShortcutData};

/// `"format"` of `manifest.json`.
pub const FORMAT: &str = "cleancraft-shortcut-backup";
/// `"version"` of `manifest.json`.
pub const VERSION: u64 = 1;
/// File name of the manifest inside a backup set.
pub const MANIFEST_FILE: &str = "manifest.json";
/// S-01: how many folder levels below a root are searched (OC-61).
pub const DEPTH_LIMIT: usize = 8;

/// `result` of an entry that has not been moved yet.
pub const RESULT_PENDING: &str = "pending";
/// `result` of a moved shortcut.
pub const RESULT_MOVED: &str = "moved";
/// The text of the confirmation dialog.
pub const CONFIRM_TEXT: &str =
    "The shortcuts are moved to CleanCraft's undo store and can be put back from the undo centre.";

const NOT_LOCAL: u32 =
    win::fs::ATTR_OFFLINE | win::fs::ATTR_RECALL_ON_DATA_ACCESS | win::fs::ATTR_RECALL_ON_OPEN;

/// One folder of rule S-01.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShortcutRoot {
    /// The folder.
    pub path: PathBuf,
    /// True for the all-users folders (public desktop, common start menu):
    /// removing a shortcut there needs elevation (S-08).
    pub all_users: bool,
}

/// What the shortcut feature needs to know about the PC.
pub struct ShortcutEnv<'a> {
    /// The folders of rule S-01.
    pub roots: Vec<ShortcutRoot>,
    /// The sub-trees of rule S-02 that are never searched.
    pub excluded: Vec<PathBuf>,
    /// The file-system questions of T-01..T-04.
    pub paths: &'a dyn PathEnvironment,
    /// Whether the process is elevated (G-03).
    pub elevated: bool,
}

/// One broken shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokenShortcut {
    /// Full path of the `.lnk` file.
    pub path: PathBuf,
    /// File name without the extension, for display.
    pub name: String,
    /// The folder that holds it, for display.
    pub folder: String,
    /// The missing target, for display.
    pub target: String,
    /// True if the shortcut is in an all-users folder (S-08). Without
    /// elevation the row is greyed out (G-07).
    pub needs_elevation: bool,
    /// File size recorded by the scan.
    pub size: u64,
    /// Last-write time recorded by the scan (FILETIME ticks).
    pub last_write: u64,
}

/// The result of a shortcut scan. Nothing is pre-selected (OC-60).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ShortcutScan {
    /// The broken shortcuts.
    pub shortcuts: Vec<BrokenShortcut>,
    /// Number of `.lnk` files examined.
    pub examined: u64,
}

/// S-05 and S-06 on what a shortcut says about itself. Returns the missing
/// target if the shortcut is broken.
pub fn broken_target(paths: &dyn PathEnvironment, data: &ShortcutData) -> Option<String> {
    // S-05: a Windows Installer link; its target is supplied by the installer.
    if data.flags & SLDF_HAS_DARWINID != 0 {
        return None;
    }
    // S-05: not a file-system path.
    let raw = data.raw_path.as_deref().filter(|p| !p.is_empty())?;
    // S-06: `raw` must be missing …
    if target_state(paths, raw, false) != TargetState::Missing {
        return None;
    }
    // … and so must `plain`, when it says something else.
    match data.plain_path.as_deref() {
        Some(plain) if !plain.is_empty() && plain != raw => {
            (target_state(paths, plain, false) == TargetState::Missing).then(|| raw.to_owned())
        }
        _ => Some(raw.to_owned()),
    }
}

fn is_lnk(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

fn is_excluded(env: &ShortcutEnv<'_>, dir: &Path) -> bool {
    let dir = normalize_path_text(&dir.to_string_lossy());
    env.excluded.iter().any(|excluded| {
        let excluded = normalize_path_text(&excluded.to_string_lossy());
        dir == excluded || is_inside(&dir, &excluded)
    })
}

/// The root a shortcut path belongs to, if it lies in a searched folder and
/// outside the excluded sub-trees.
fn root_of<'e>(env: &'e ShortcutEnv<'_>, file: &Path) -> Option<&'e ShortcutRoot> {
    let parent = file.parent()?;
    if is_excluded(env, parent) {
        return None;
    }
    let parent = normalize_path_text(&parent.to_string_lossy());
    env.roots.iter().find(|root| {
        let root = normalize_path_text(&root.path.to_string_lossy());
        parent == root || is_inside(&parent, &root)
    })
}

fn examine(
    env: &ShortcutEnv<'_>,
    root: &ShortcutRoot,
    dir: &Path,
    entry: &win::fs::DirEntry,
) -> Option<BrokenShortcut> {
    let path = dir.join(&entry.name);
    // S-05: a shortcut that cannot be loaded is skipped.
    let data = win::shell::read_shortcut(&path).ok()?;
    let target = broken_target(env.paths, &data)?;
    Some(BrokenShortcut {
        name: path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        folder: dir.to_string_lossy().into_owned(),
        target,
        needs_elevation: root.all_users,
        size: entry.size,
        last_write: entry.last_write,
        path,
    })
}

/// Scans the folders of S-01 for broken shortcuts (G-02: reads only;
/// `IShellLinkW::Resolve` is never called, S-04).
pub fn scan_shortcuts(env: &ShortcutEnv<'_>, control: &mut Control<'_>) -> ShortcutScan {
    let _com = ComApartment::new();
    let mut scan = ShortcutScan::default();
    let mut visited: Vec<String> = Vec::new();
    'roots: for root in &env.roots {
        // The root itself must be a plain, local folder (G-12).
        let plain_root = win::fs::file_info(&root.path).is_ok_and(|info| {
            info.attributes & win::fs::ATTR_DIRECTORY != 0
                && info.attributes & win::fs::ATTR_REPARSE_POINT == 0
        });
        if !plain_root {
            continue;
        }
        let mut stack: Vec<(PathBuf, usize)> = vec![(root.path.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            if control.cancelled() {
                break 'roots;
            }
            let key = normalize_path_text(&dir.to_string_lossy());
            if visited.contains(&key) || is_excluded(env, &dir) {
                continue;
            }
            visited.push(key);
            // G-11: enumeration with long-path support.
            let Ok(entries) = win::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries {
                // G-12 and G-13: links and cloud placeholders are skipped.
                if entry.is_reparse() || entry.attributes & NOT_LOCAL != 0 {
                    continue;
                }
                if entry.is_dir() {
                    if depth < DEPTH_LIMIT {
                        stack.push((dir.join(&entry.name), depth + 1));
                    }
                    continue;
                }
                // S-03
                if !is_lnk(&entry.name.to_string_lossy()) {
                    continue;
                }
                scan.examined += 1;
                if let Some(broken) = examine(env, root, &dir, &entry) {
                    scan.shortcuts.push(broken);
                }
                control.report(&Progress::items(
                    Stage::Scanning,
                    "shortcuts",
                    scan.examined,
                    None,
                ));
            }
        }
    }
    scan
}

/// One entry of `manifest.json` (S-08).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Entry number, starting at 1.
    pub n: u32,
    /// Where the shortcut was.
    pub original_path: String,
    /// The missing target.
    pub target: String,
    /// The stored file, relative to the backup folder: `files/<n>.lnk`.
    pub stored_as: String,
    /// `pending`, `moved` or one of the texts of rule G-20.
    pub result: String,
    /// True once the shortcut has been put back.
    pub restored: bool,
    /// What the last restore attempt did (U-02).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_result: Option<String>,
}

/// The content of `manifest.json` (S-08).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutManifest {
    /// Always [`FORMAT`].
    pub format: String,
    /// Always [`VERSION`].
    pub version: u64,
    /// The backup id, which is also the folder name.
    pub id: String,
    /// Creation time in UTC.
    pub created_utc: String,
    /// The entries.
    pub entries: Vec<ManifestEntry>,
}

/// Reads the `manifest.json` of a backup set.
pub fn load_manifest(set_dir: &Path) -> Loaded<ShortcutManifest> {
    read_json(&set_dir.join(MANIFEST_FILE), FORMAT, VERSION)
}

/// The result of one shortcut of a removal run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShortcutResult {
    /// Entry number in the manifest.
    pub n: u32,
    /// Where the shortcut was.
    pub path: String,
    /// The result; [`ItemOutcome::Removed`] means "moved to the undo store".
    /// `None` if the run was cancelled before this shortcut.
    pub outcome: Option<ItemOutcome>,
}

impl ShortcutResult {
    /// The result text for display.
    pub fn text(&self) -> String {
        match self.outcome {
            Some(ItemOutcome::Removed) => RESULT_MOVED.to_owned(),
            Some(other) => other.to_string(),
            None => String::from("not moved"),
        }
    }
}

/// The result of a removal run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShortcutRemoval {
    /// The id of the backup set.
    pub backup_id: String,
    /// The folder of the backup set.
    pub backup_dir: PathBuf,
    /// One result per shortcut, in the order given.
    pub results: Vec<ShortcutResult>,
    /// Number of shortcuts moved.
    pub moved: u64,
    /// Bytes of the moved files.
    pub bytes: u64,
    /// Number of shortcuts skipped or failed.
    pub skipped: u64,
    /// True if the run was cancelled.
    pub cancelled: bool,
}

/// Decides and performs the move of one shortcut.
fn move_one(env: &ShortcutEnv<'_>, item: &BrokenShortcut, stored: &Path) -> ItemOutcome {
    // The path must be a shortcut inside a searched folder.
    let Some(root) = root_of(env, &item.path) else {
        return ItemOutcome::SkippedChanged;
    };
    if !is_lnk(&item.path.to_string_lossy()) {
        return ItemOutcome::SkippedChanged;
    }
    if root.all_users && !env.elevated {
        return ItemOutcome::SkippedAccessDenied;
    }
    // Same file as scanned, and still broken (G-19).
    let unchanged = win::fs::file_info(&item.path).is_ok_and(|info| {
        info.attributes & (win::fs::ATTR_DIRECTORY | win::fs::ATTR_REPARSE_POINT | NOT_LOCAL) == 0
            && info.size == item.size
            && info.last_write == item.last_write
    });
    let still_broken = unchanged
        && win::shell::read_shortcut(&item.path)
            .ok()
            .and_then(|data| broken_target(env.paths, &data))
            .is_some();
    if !still_broken {
        return ItemOutcome::SkippedChanged;
    }
    // The store may be on another volume.
    match win::fs::move_file(&item.path, stored, win::fs::MOVE_COPY_ALLOWED) {
        Ok(()) => ItemOutcome::Removed,
        Err(code) => ItemOutcome::from_delete_error(code),
    }
}

/// Moves the given shortcuts (the ones the user ticked) into a new backup
/// set below `undo\shortcuts\` (S-08). Each manifest entry is written before
/// its move and updated after it.
pub fn remove_shortcuts(
    env: &ShortcutEnv<'_>,
    items: &[BrokenShortcut],
    data: &DataDir,
    now: DateTime<Utc>,
    control: &mut Control<'_>,
) -> Result<ShortcutRemoval, EngineError> {
    if items.is_empty() {
        return Err(EngineError::Refused(String::from(
            "No shortcut was selected.",
        )));
    }
    let _com = ComApartment::new();
    let (id, dir) = create_backup_folder(&data.shortcut_undo_dir(), now)?;
    let files = dir.join("files");
    std::fs::create_dir_all(&files)
        .map_err(|e| EngineError::io("creating the backup folder", &e))?;
    let manifest_file = dir.join(MANIFEST_FILE);
    let mut manifest = ShortcutManifest {
        format: FORMAT.to_owned(),
        version: VERSION,
        id: id.clone(),
        created_utc: format_utc(now),
        entries: Vec::with_capacity(items.len()),
    };
    write_json_atomic(&manifest_file, &manifest)?;
    let mut report = ShortcutRemoval {
        backup_id: id,
        backup_dir: dir,
        results: Vec::with_capacity(items.len()),
        moved: 0,
        bytes: 0,
        skipped: 0,
        cancelled: false,
    };
    let total = items.len() as u64;
    for (index, item) in items.iter().enumerate() {
        let n = index as u32 + 1;
        let original = item.path.to_string_lossy().into_owned();
        if report.cancelled || control.cancelled() {
            report.cancelled = true;
            report.results.push(ShortcutResult {
                n,
                path: original,
                outcome: None,
            });
            continue;
        }
        control.report(&Progress::items(
            Stage::Cleaning,
            "shortcuts",
            index as u64,
            Some(total),
        ));
        // The entry is recorded before the move …
        manifest.entries.push(ManifestEntry {
            n,
            original_path: original.clone(),
            target: item.target.clone(),
            stored_as: format!("files/{n}.lnk"),
            result: RESULT_PENDING.to_owned(),
            restored: false,
            restore_result: None,
        });
        let outcome = match write_json_atomic(&manifest_file, &manifest) {
            Ok(()) => move_one(env, item, &files.join(format!("{n}.lnk"))),
            // Without the record there is no undo, so nothing is moved.
            Err(_) => ItemOutcome::Failed(win::ERROR_ACCESS_DENIED),
        };
        // … and updated after it.
        if let Some(entry) = manifest.entries.last_mut() {
            entry.result = if outcome.is_removed() {
                RESULT_MOVED.to_owned()
            } else {
                outcome.to_string()
            };
        }
        // If this write fails the entry stays "pending"; the undo centre
        // then finds the stored file and still offers it.
        let _ = write_json_atomic(&manifest_file, &manifest);
        if outcome.is_removed() {
            report.moved += 1;
            report.bytes = report.bytes.saturating_add(item.size);
        } else {
            report.skipped += 1;
        }
        report.results.push(ShortcutResult {
            n,
            path: original,
            outcome: Some(outcome),
        });
    }
    Ok(report)
}

/// S-09: where a shortcut goes back to. The original path, or
/// `<name> (restored).lnk` when a file of that name exists now.
fn restore_destination(original: &Path) -> Option<PathBuf> {
    if !original.exists() {
        return Some(original.to_path_buf());
    }
    let stem = original.file_stem()?.to_string_lossy().into_owned();
    let alternative = original.with_file_name(format!("{stem} (restored).lnk"));
    (!alternative.exists()).then_some(alternative)
}

fn restore_one(set_dir: &Path, entry: &ManifestEntry) -> Result<PathBuf, String> {
    let original = PathBuf::from(&entry.original_path);
    // The stored file name follows from the entry number; a manifest that
    // says otherwise is not trusted.
    if entry.stored_as != format!("files/{}.lnk", entry.n)
        || !is_lnk(&entry.original_path)
        || !super::common::is_drive_path(&entry.original_path)
    {
        return Err(String::from("failed: the backup entry is damaged"));
    }
    let stored = set_dir.join("files").join(format!("{}.lnk", entry.n));
    if !stored.is_file() {
        return Err(String::from("failed: the stored shortcut is missing"));
    }
    // If the folder no longer exists it is created.
    if let Some(parent) = original.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("failed: {e}"))?;
    }
    let destination = restore_destination(&original)
        .ok_or_else(|| String::from("failed: a shortcut of that name exists already"))?;
    win::fs::move_file(&stored, &destination, win::fs::MOVE_COPY_ALLOWED).map_err(|code| {
        if code == win::ERROR_ACCESS_DENIED {
            String::from("failed: access denied")
        } else {
            format!("failed: {code}")
        }
    })?;
    Ok(destination)
}

/// Restores shortcuts of a backup set (S-09, U-02).
///
/// `only` limits the run to the given entry numbers; `None` restores all.
/// Entries whose result is `moved` (or still `pending` with the stored file
/// present) and that are not restored yet are attempted. The manifest is
/// written back after each entry.
pub fn restore_shortcuts(
    set_dir: &Path,
    only: Option<&[u32]>,
    control: &mut Control<'_>,
) -> Result<RestoreReport, EngineError> {
    let manifest_file = set_dir.join(MANIFEST_FILE);
    let mut manifest = match load_manifest(set_dir) {
        Loaded::Present(manifest) => manifest,
        Loaded::Missing => {
            return Err(EngineError::Refused(String::from(
                "This backup has no manifest.json file.",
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
    let wanted: Vec<usize> = manifest
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| is_restorable(set_dir, e) && only.is_none_or(|list| list.contains(&e.n)))
        .map(|(index, _)| index)
        .collect();
    let mut report = RestoreReport::default();
    let total = wanted.len() as u64;
    for (done, index) in wanted.into_iter().enumerate() {
        if control.cancelled() {
            report.cancelled = true;
            break;
        }
        control.report(&Progress::items(
            Stage::Restoring,
            "shortcuts",
            done as u64,
            Some(total),
        ));
        let Some(entry) = manifest.entries.get(index).cloned() else {
            continue;
        };
        let (restored, result) = match restore_one(set_dir, &entry) {
            Ok(destination) if destination == Path::new(&entry.original_path) => {
                (true, String::from("restored"))
            }
            Ok(destination) => (
                true,
                format!(
                    "restored as {}",
                    destination
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
            ),
            Err(why) => (false, why),
        };
        if restored {
            report.restored += 1;
        }
        if let Some(saved) = manifest.entries.get_mut(index) {
            saved.restored = restored;
            saved.restore_result = Some(result.clone());
            if restored {
                saved.result = RESULT_MOVED.to_owned();
            }
        }
        let mut shown = result;
        if let Err(e) = write_json_atomic(&manifest_file, &manifest) {
            shown = format!("{shown} (the backup file could not be updated: {e})");
        }
        report.items.push(RestoreItem {
            n: entry.n,
            label: entry.original_path,
            restored,
            result: shown,
        });
    }
    Ok(report)
}

/// True if the entry's shortcut is in the store and can be put back.
pub(crate) fn is_restorable(set_dir: &Path, entry: &ManifestEntry) -> bool {
    if entry.restored {
        return false;
    }
    entry.result == RESULT_MOVED
        || (entry.result == RESULT_PENDING
            && set_dir
                .join("files")
                .join(format!("{}.lnk", entry.n))
                .is_file())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::target::SystemPaths;
    use crate::engine::testutil::{TempDir, make_junction, with_control, write_file};
    use crate::engine::win::shell::create_shortcut;

    pub struct Fixture {
        pub tmp: TempDir,
        pub desktop: PathBuf,
        pub public: PathBuf,
        pub pinned: PathBuf,
        pub alive: PathBuf,
        pub gone: PathBuf,
        _com: ComApartment,
    }

    impl Fixture {
        pub fn new() -> Fixture {
            let tmp = TempDir::new("shortcuts");
            let desktop = tmp.path().join("Desktop");
            let public = tmp.path().join("Public Desktop");
            let pinned = desktop.join("Quick Launch").join("User Pinned");
            for dir in [&desktop, &public, &pinned] {
                std::fs::create_dir_all(dir).expect("dir");
            }
            let alive = tmp.path().join("tools").join("alive.exe");
            write_file(&alive, b"MZ");
            let gone = tmp.path().join("tools").join("gone.exe");
            Fixture {
                desktop,
                public,
                pinned,
                alive,
                gone,
                tmp,
                _com: ComApartment::new(),
            }
        }

        pub fn env(&self, elevated: bool) -> ShortcutEnv<'static> {
            ShortcutEnv {
                roots: vec![
                    ShortcutRoot {
                        path: self.desktop.clone(),
                        all_users: false,
                    },
                    ShortcutRoot {
                        path: self.public.clone(),
                        all_users: true,
                    },
                ],
                excluded: vec![self.pinned.clone()],
                paths: &SystemPaths,
                elevated,
            }
        }

        pub fn link(&self, at: &Path, target: &Path) {
            if let Some(parent) = at.parent() {
                std::fs::create_dir_all(parent).expect("dir");
            }
            create_shortcut(at, &target.to_string_lossy()).expect("create shortcut");
        }

        pub fn scan(&self) -> ShortcutScan {
            with_control(|c| scan_shortcuts(&self.env(true), c))
        }
    }

    fn names(scan: &ShortcutScan) -> Vec<String> {
        let mut names: Vec<String> = scan.shortcuts.iter().map(|s| s.name.clone()).collect();
        names.sort();
        names
    }

    #[test]
    fn scan_finds_only_shortcuts_with_a_missing_target() {
        let f = Fixture::new();
        f.link(&f.desktop.join("Old tool.lnk"), &f.gone);
        f.link(&f.desktop.join("Working tool.lnk"), &f.alive);
        f.link(
            &f.desktop.join("Sub").join("Deeper").join("UPPER.LNK"),
            &f.gone,
        );
        f.link(&f.public.join("Shared old tool.lnk"), &f.gone);
        // S-02: pins are never examined.
        f.link(&f.pinned.join("Pinned.lnk"), &f.gone);
        f.link(&f.pinned.join("Taskbar").join("Pinned too.lnk"), &f.gone);
        // S-03: other extensions are ignored, whatever they contain.
        std::fs::copy(
            f.desktop.join("Old tool.lnk"),
            f.desktop.join("Old tool.lnk.bak"),
        )
        .expect("copy");
        // S-05: a file that is not a shortcut cannot be loaded.
        write_file(&f.desktop.join("Not a shortcut.lnk"), b"plain text");

        let scan = f.scan();
        assert_eq!(names(&scan), ["Old tool", "Shared old tool", "UPPER"]);
        assert_eq!(scan.examined, 5);
        let old = scan
            .shortcuts
            .iter()
            .find(|s| s.name == "Old tool")
            .expect("entry");
        assert_eq!(old.path, f.desktop.join("Old tool.lnk"));
        assert_eq!(old.folder, f.desktop.to_string_lossy());
        assert!(old.target.to_lowercase().ends_with(r"tools\gone.exe"));
        assert!(!old.needs_elevation);
        assert!(
            scan.shortcuts
                .iter()
                .find(|s| s.name == "Shared old tool")
                .expect("entry")
                .needs_elevation
        );
        // The scan changed nothing.
        assert!(f.desktop.join("Old tool.lnk").is_file());
    }

    #[test]
    fn s01_depth_limit_and_links_are_respected() {
        let f = Fixture::new();
        let mut dir = f.desktop.clone();
        for level in 1..=DEPTH_LIMIT {
            dir = dir.join(format!("level{level}"));
        }
        f.link(&dir.join("At the limit.lnk"), &f.gone);
        f.link(&dir.join("too deep").join("Beyond.lnk"), &f.gone);
        // G-12: a junction inside a searched folder is not entered.
        let outside = f.tmp.path().join("Outside");
        f.link(&outside.join("Outside.lnk"), &f.gone);
        let junction_made = make_junction(&f.desktop.join("Junction"), &outside);
        let scan = f.scan();
        assert_eq!(names(&scan), ["At the limit"]);
        assert!(junction_made, "the junction fixture could not be created");
    }

    #[test]
    fn s05_and_s06_decisions() {
        let mut paths = crate::engine::target::fake::FakePaths::with_c();
        paths.add(r"C:\Tools\alive.exe");
        paths.vars.insert("TOOLS".into(), r"C:\Tools".into());
        let data = |flags: u32, raw: Option<&str>, plain: Option<&str>| ShortcutData {
            flags,
            raw_path: raw.map(str::to_owned),
            plain_path: plain.map(str::to_owned),
        };
        let gone = r"C:\Tools\gone.exe";
        // Broken: raw missing; plain absent, empty, equal, or missing too.
        for plain in [None, Some(""), Some(gone), Some(r"C:\Other\gone.exe")] {
            assert_eq!(
                broken_target(&paths, &data(0, Some(gone), plain)).as_deref(),
                Some(gone)
            );
        }
        // Not broken: the expanded form exists although the raw form with a
        // different text does not.
        assert_eq!(
            broken_target(&paths, &data(0, Some(gone), Some(r"C:\Tools\alive.exe"))),
            None
        );
        // Raw with an environment reference that expands to an existing file.
        assert_eq!(
            broken_target(&paths, &data(0, Some(r"%TOOLS%\alive.exe"), None)),
            None
        );
        assert!(broken_target(&paths, &data(0, Some(r"%TOOLS%\gone.exe"), Some(gone))).is_some());
        // S-05: Windows Installer link, no file-system path, empty path.
        assert_eq!(
            broken_target(&paths, &data(SLDF_HAS_DARWINID, Some(gone), None)),
            None
        );
        assert_eq!(broken_target(&paths, &data(0, None, Some(gone))), None);
        assert_eq!(broken_target(&paths, &data(0, Some(""), None)), None);
        // Unknown is never broken: other drive, relative path, plain unknown.
        assert_eq!(
            broken_target(&paths, &data(0, Some(r"E:\gone.exe"), None)),
            None
        );
        assert_eq!(
            broken_target(&paths, &data(0, Some("gone.exe"), None)),
            None
        );
        assert_eq!(
            broken_target(&paths, &data(0, Some(gone), Some(r"E:\gone.exe"))),
            None
        );
    }

    #[test]
    fn s08_removal_moves_into_the_undo_store_and_s09_restores() {
        let f = Fixture::new();
        f.link(&f.desktop.join("Old tool.lnk"), &f.gone);
        f.link(&f.desktop.join("Sub").join("Second.lnk"), &f.gone);
        f.link(&f.desktop.join("Working tool.lnk"), &f.alive);
        let original_bytes = std::fs::read(f.desktop.join("Old tool.lnk")).expect("read");
        let scan = f.scan();
        let data = DataDir::new(f.tmp.path().join("data"));
        let report =
            with_control(|c| remove_shortcuts(&f.env(true), &scan.shortcuts, &data, Utc::now(), c))
                .expect("remove");
        assert_eq!((report.moved, report.skipped), (2, 0));
        assert!(report.results.iter().all(|r| r.text() == "moved"));
        assert!(!f.desktop.join("Old tool.lnk").exists());
        assert!(f.desktop.join("Working tool.lnk").is_file());
        assert!(report.backup_dir.starts_with(data.shortcut_undo_dir()));

        // The manifest of S-08.
        let json: serde_json::Value = serde_json::from_slice(
            &std::fs::read(report.backup_dir.join(MANIFEST_FILE)).expect("read"),
        )
        .expect("json");
        assert_eq!(json["format"], "cleancraft-shortcut-backup");
        assert_eq!(json["version"], 1);
        assert_eq!(json["id"], report.backup_id.as_str());
        assert!(
            crate::engine::common::parse_utc(json["created_utc"].as_str().expect("time")).is_some()
        );
        let entries = json["entries"].as_array().expect("entries");
        assert_eq!(entries.len(), 2);
        for (index, entry) in entries.iter().enumerate() {
            let n = index + 1;
            assert_eq!(entry["n"], n as u64);
            assert_eq!(entry["stored_as"], format!("files/{n}.lnk"));
            assert_eq!(entry["result"], "moved");
            assert_eq!(entry["restored"], false);
            assert!(
                entry["target"]
                    .as_str()
                    .expect("target")
                    .to_lowercase()
                    .ends_with("gone.exe")
            );
            assert!(
                report
                    .backup_dir
                    .join("files")
                    .join(format!("{n}.lnk"))
                    .is_file()
            );
        }

        // S-09: back to the original place; a missing folder is created.
        std::fs::remove_dir_all(f.desktop.join("Sub")).expect("remove folder");
        let restored =
            with_control(|c| restore_shortcuts(&report.backup_dir, None, c)).expect("restore");
        assert_eq!(restored.restored, 2);
        assert!(restored.items.iter().all(|i| i.result == "restored"));
        assert_eq!(
            std::fs::read(f.desktop.join("Old tool.lnk")).expect("read"),
            original_bytes
        );
        assert!(f.desktop.join("Sub").join("Second.lnk").is_file());
        assert_eq!(names(&f.scan()), names(&scan));
        let Loaded::Present(manifest) = load_manifest(&report.backup_dir) else {
            panic!("manifest")
        };
        assert!(manifest.entries.iter().all(|e| e.restored));
        // Nothing left to restore.
        let again =
            with_control(|c| restore_shortcuts(&report.backup_dir, None, c)).expect("restore");
        assert!(again.items.is_empty());
    }

    #[test]
    fn s09_an_existing_file_is_not_overwritten() {
        let f = Fixture::new();
        let link = f.desktop.join("Old tool.lnk");
        f.link(&link, &f.gone);
        let scan = f.scan();
        let data = DataDir::new(f.tmp.path().join("data"));
        let report =
            with_control(|c| remove_shortcuts(&f.env(true), &scan.shortcuts, &data, Utc::now(), c))
                .expect("remove");
        // Something else takes the name before the restore.
        write_file(&link, b"a new file");
        let restored = with_control(|c| restore_shortcuts(&report.backup_dir, Some(&[1]), c))
            .expect("restore");
        assert_eq!(restored.restored, 1);
        assert_eq!(
            restored.items[0].result,
            "restored as Old tool (restored).lnk"
        );
        assert_eq!(std::fs::read(&link).expect("read"), b"a new file");
        assert!(f.desktop.join("Old tool (restored).lnk").is_file());
    }

    #[test]
    fn s08_all_users_shortcuts_need_elevation_and_changed_ones_are_skipped() {
        let f = Fixture::new();
        f.link(&f.public.join("Shared.lnk"), &f.gone);
        f.link(&f.desktop.join("Fixed meanwhile.lnk"), &f.gone);
        f.link(&f.desktop.join("Replaced.lnk"), &f.gone);
        let scan = f.scan();
        assert_eq!(scan.shortcuts.len(), 3);
        // The program is installed again; another shortcut is rewritten.
        write_file(&f.gone, b"MZ");
        std::fs::remove_file(f.desktop.join("Replaced.lnk")).expect("remove");
        f.link(
            &f.desktop.join("Replaced.lnk"),
            &f.tmp.path().join("somewhere").join("else.exe"),
        );
        // A path outside the searched folders is never moved.
        let outside = f.tmp.path().join("Outside").join("Stray.lnk");
        f.link(&outside, &f.tmp.path().join("nowhere.exe"));
        let mut items = scan.shortcuts.clone();
        items.push(BrokenShortcut {
            path: outside.clone(),
            name: "Stray".into(),
            folder: String::new(),
            target: String::new(),
            needs_elevation: false,
            size: 0,
            last_write: 0,
        });
        let data = DataDir::new(f.tmp.path().join("data"));
        let report =
            with_control(|c| remove_shortcuts(&f.env(false), &items, &data, Utc::now(), c))
                .expect("remove");
        assert_eq!(report.moved, 0);
        for result in &report.results {
            let expected = if result.path.contains("Public Desktop") {
                ItemOutcome::SkippedAccessDenied
            } else {
                ItemOutcome::SkippedChanged
            };
            assert_eq!(result.outcome, Some(expected), "{}", result.path);
        }
        assert!(f.public.join("Shared.lnk").is_file());
        assert!(outside.is_file());
        // Nothing to restore; the manifest records why.
        let Loaded::Present(manifest) = load_manifest(&report.backup_dir) else {
            panic!("manifest")
        };
        assert!(
            manifest
                .entries
                .iter()
                .all(|e| e.result.starts_with("skipped"))
        );
        assert!(
            with_control(|c| restore_shortcuts(&report.backup_dir, None, c))
                .expect("restore")
                .items
                .is_empty()
        );
        assert!(remove_shortcuts_is_refused_for_nothing(&f, &data));
    }

    fn remove_shortcuts_is_refused_for_nothing(f: &Fixture, data: &DataDir) -> bool {
        with_control(|c| remove_shortcuts(&f.env(true), &[], data, Utc::now(), c)).is_err()
    }

    #[test]
    fn restore_refuses_damaged_manifests() {
        let f = Fixture::new();
        let set = f.tmp.path().join("set");
        write_file(&set.join(MANIFEST_FILE), b"not json");
        assert!(matches!(
            with_control(|c| restore_shortcuts(&set, None, c)),
            Err(EngineError::Format(_))
        ));
        // An entry that points outside the store or to a non-shortcut.
        let stray = f.tmp.path().join("stray.txt");
        write_file(&stray, b"x");
        write_file(&set.join("files").join("1.lnk"), b"x");
        let manifest = format!(
            r#"{{ "format": "cleancraft-shortcut-backup", "version": 1, "id": "x", "created_utc": "2026-12-27T10:15:00Z",
               "entries": [
                 {{ "n": 1, "original_path": {target}, "target": "", "stored_as": "../../stray.txt", "result": "moved", "restored": false }},
                 {{ "n": 1, "original_path": {not_lnk}, "target": "", "stored_as": "files/1.lnk", "result": "moved", "restored": false }} ] }}"#,
            target =
                serde_json::to_string(&f.desktop.join("A.lnk").to_string_lossy()).expect("json"),
            not_lnk =
                serde_json::to_string(&f.desktop.join("A.exe").to_string_lossy()).expect("json"),
        );
        write_file(&set.join(MANIFEST_FILE), manifest.as_bytes());
        let report = with_control(|c| restore_shortcuts(&set, None, c)).expect("report");
        assert_eq!(report.restored, 0);
        assert_eq!(report.items.len(), 2);
        assert!(stray.is_file());
        assert!(!f.desktop.join("A.lnk").exists() && !f.desktop.join("A.exe").exists());
    }
}
