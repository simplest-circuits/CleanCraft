//! Demo mode: a synthetic PC inside one temporary folder.
//!
//! `cleancraft --demo` shows the whole interface without reading or changing
//! anything of the real PC. [`DemoFixture::create`] builds a folder tree with
//! invented files (temporary files, error reports, crash dumps, package
//! caches, two Chromium-style browser profiles with SQLite databases,
//! shortcuts, sample files for the shredder, a data folder with invented
//! statistics) and a throw-away registry subtree
//! `HKCU\Software\CleanCraftDemo\<random>` that stands in for
//! `HKEY_LOCAL_MACHINE`, `HKEY_CURRENT_USER` and `HKEY_CLASSES_ROOT`.
//! [`crate::engine::system::System::demo`] then builds the same environments
//! as production from these roots, with the Windows stores (recycle bin,
//! internet cache, services, Windows Installer, restore points, starting
//! uninstallers) replaced by the in-memory stand-ins of this module.
//!
//! Every name in the fixture is invented. Removing the fixture deletes the
//! folder (only a folder that carries the fixture's marker file) and the
//! registry subtree (only below `Software\CleanCraftDemo\`).
//!
//! A demo that was ended by force leaves its fixture behind. The next
//! `cleancraft --demo` removes such leftovers first ([`remove_stale`]): only
//! folders `cleancraft-demo-<16 hex digits>` with the marker file in the
//! temporary folder, and only keys `<16 hex digits>` below
//! `Software\CleanCraftDemo`. A fixture that is in use holds its lock file
//! open and is left alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use rusqlite::Connection;

use super::common::{EngineError, is_inside, normalize_path_text};
use super::datafiles::DataDir;
use super::disk::SystemOps;
use super::programs::{Launcher, MsiSource, RunningProcess};
use super::registry::backup::RestorePoints;
use super::registry::roots::{RegBase, RegRoots};
use super::settings::SettingsStore;
use super::shortcuts::ShortcutRoot;
use super::shredder::ShredSystem;
use super::stats::{CategoryNumbers, RunKind, RunRecord, StatsStore};
use super::target::PathEnvironment;
use super::win;
use super::win::msi::MsiProduct;
use super::win::registry::{Hive, Key, View};

/// The account name the header shows in demo mode (G-04).
pub const DEMO_ACCOUNT: &str = r"DEMO-PC\demo-user";

/// What the interface shows in place of the fixture folder, so that no
/// folder name of the real PC appears on screen.
pub const DEMO_ALIAS: &str = "Demo:";

const FOLDER_PREFIX: &str = "cleancraft-demo-";
const MARKER_FILE: &str = "cleancraft-demo-fixture.txt";
/// Held open, without sharing, for as long as the fixture is in use.
const LOCK_FILE: &str = "cleancraft-demo-in-use.lock";
const REGISTRY_PARENT: &str = r"Software\CleanCraftDemo";
/// The value of the fixture's registry key that names its folder.
const FOLDER_VALUE: &str = "FixtureFolder";
const ERROR_SHARING_VIOLATION: i32 = 32;

/// The names of the two browsers of the fixture.
pub const DEMO_BROWSERS: [&str; 2] = ["Example Browser", "Sample Browser"];

const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const SHARED_DLLS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const USER_CLASSES: &str = r"Software\Classes";

const DRIVE_FIXED: u32 = 3;
const DRIVE_NO_ROOT_DIR: u32 = 1;

fn io(context: &str, e: &std::io::Error) -> EngineError {
    EngineError::io(format!("building the demo data ({context})"), e)
}

fn windows(context: &str, code: u32) -> EngineError {
    EngineError::windows(format!("building the demo data ({context})"), code)
}

fn random_tag() -> Result<String, EngineError> {
    let mut bytes = [0u8; 8];
    win::random::fill_random(&mut bytes).map_err(|code| windows("random name", code))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// True for the random part of a fixture's name: 16 hexadecimal digits.
fn is_tag(name: &str) -> bool {
    name.len() == 16 && name.chars().all(|c| c.is_ascii_hexdigit())
}

/// `parent` as a plain drive-letter path. `canonicalize` answers with the
/// `\\?\` form; the engine works with plain paths.
fn plain_parent(parent: &Path) -> std::io::Result<PathBuf> {
    let parent = std::fs::canonicalize(parent)?;
    Ok(match parent.to_string_lossy().strip_prefix(r"\\?\") {
        Some(plain) => PathBuf::from(plain),
        None => parent,
    })
}

/// Opens the fixture's lock file without sharing. While the handle lives,
/// no second open succeeds, which is how a fixture in use is recognised.
fn take_lock(root: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join(LOCK_FILE))
}

/// True if another demo holds the lock file of the fixture folder `root`.
/// Creates nothing.
fn in_use(root: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new()
        .write(true)
        .share_mode(0)
        .open(root.join(LOCK_FILE))
    {
        Ok(_) => false,
        Err(error) => error.raw_os_error() == Some(ERROR_SHARING_VIOLATION),
    }
}

/// True if `root` is a fixture folder of this module: its name is the
/// prefix plus a tag, it is a real folder (no link), and it carries the
/// marker file.
fn is_fixture_folder(root: &Path) -> bool {
    let named_like_a_fixture = root.file_name().is_some_and(|name| {
        name.to_string_lossy()
            .strip_prefix(FOLDER_PREFIX)
            .is_some_and(is_tag)
    });
    named_like_a_fixture
        && std::fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir())
        && root.join(MARKER_FILE).is_file()
}

/// Deletes a fixture folder. Guard: only a folder that this module created
/// is ever deleted.
fn remove_fixture_folder(root: &Path) {
    if !is_fixture_folder(root) {
        return;
    }
    clear_read_only(root);
    // Keep the marker until the rest is gone, so that an interrupted
    // removal can be finished by hand without guessing.
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|n| n == MARKER_FILE) {
                continue;
            }
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            let _ = if is_dir {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
    let _ = std::fs::remove_file(root.join(MARKER_FILE));
    let _ = std::fs::remove_dir(root);
}

/// Deletes the registry subtree `<registry_parent>\<tag>` of a fixture, and
/// the parent key when no other fixture uses it. Guard: only a key named by
/// a tag is ever deleted.
fn remove_fixture_registry(registry_parent: &str, tag: &str) {
    if !is_tag(tag) {
        return;
    }
    let access =
        win::registry::ACCESS_SCAN | win::registry::ACCESS_SET_VALUE | win::registry::ACCESS_DELETE;
    if let Ok(key) = Key::open(
        Hive::CurrentUser,
        &format!(r"{registry_parent}\{tag}"),
        View::Bit64,
        access,
    ) {
        let _ = key.delete_contents();
    }
    if let Ok(parent) = Key::open(
        Hive::CurrentUser,
        registry_parent,
        View::Bit64,
        win::registry::ACCESS_SCAN,
    ) {
        let _ = parent.delete_subkey(tag, View::Bit64);
        // Remove the shared parent when no other demo is using it.
        if parent.subkey_names().is_ok_and(|names| names.is_empty())
            && let Some((above, name)) = registry_parent.rsplit_once('\\')
            && let Ok(above) = Key::open(
                Hive::CurrentUser,
                above,
                View::Bit64,
                win::registry::ACCESS_SCAN,
            )
        {
            let _ = above.delete_subkey(name, View::Bit64);
        }
    }
}

/// What [`remove_stale`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StaleSweep {
    /// Fixture folders of earlier runs that were removed.
    pub folders_removed: u32,
    /// Registry subtrees of earlier runs that were removed.
    pub registry_removed: u32,
    /// Fixtures left alone because a running demo holds their lock.
    pub in_use: u32,
}

/// Removes what earlier demo runs left behind when they were ended by
/// force: fixture folders directly inside `parent` (the folder a demo
/// builds its fixture in, normally the user's temporary folder) and the
/// fixtures' registry subtrees. Nothing else is touched: a folder must be
/// named `cleancraft-demo-<16 hex digits>` and carry the marker file, a key
/// must be named `<16 hex digits>` below `HKCU\Software\CleanCraftDemo`,
/// and a fixture whose lock file is held open belongs to a running demo and
/// stays.
pub fn remove_stale(parent: &Path) -> StaleSweep {
    remove_stale_in(parent, REGISTRY_PARENT)
}

fn remove_stale_in(parent: &Path, registry_parent: &str) -> StaleSweep {
    let mut sweep = StaleSweep::default();
    let mut live: BTreeSet<String> = BTreeSet::new();
    if let Ok(parent) = plain_parent(parent)
        && let Ok(entries) = std::fs::read_dir(&parent)
    {
        for entry in entries.flatten() {
            let root = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(tag) = name.strip_prefix(FOLDER_PREFIX) else {
                continue;
            };
            if !is_fixture_folder(&root) {
                continue;
            }
            if in_use(&root) {
                live.insert(tag.to_lowercase());
                sweep.in_use += 1;
                continue;
            }
            remove_fixture_folder(&root);
            if !root.exists() {
                sweep.folders_removed += 1;
            }
        }
    }
    let names = Key::open(
        Hive::CurrentUser,
        registry_parent,
        View::Bit64,
        win::registry::ACCESS_SCAN,
    )
    .and_then(|key| key.subkey_names())
    .unwrap_or_default();
    for tag in names {
        if !is_tag(&tag) || live.contains(&tag.to_lowercase()) {
            continue;
        }
        let path = format!(r"{registry_parent}\{tag}");
        // A fixture built in another folder says where; while that one is
        // in use its key stays. Its folder is not this sweep's to delete.
        let elsewhere = Key::open(
            Hive::CurrentUser,
            &path,
            View::Bit64,
            win::registry::ACCESS_SCAN,
        )
        .ok()
        .and_then(|key| key.value(FOLDER_VALUE).ok().flatten())
        .and_then(|value| value.as_string())
        .map(PathBuf::from);
        if elsewhere.is_some_and(|folder| is_fixture_folder(&folder) && in_use(&folder)) {
            sweep.in_use += 1;
            continue;
        }
        remove_fixture_registry(registry_parent, &tag);
        if win::registry::key_exists(Hive::CurrentUser, &path, View::Bit64) == Ok(false) {
            sweep.registry_removed += 1;
        }
    }
    sweep
}

/// The folder tree and registry subtree of demo mode. Removed by
/// [`DemoFixture::remove`] or, at the latest, when the value is dropped.
#[derive(Debug)]
pub struct DemoFixture {
    root: PathBuf,
    registry_base: String,
    removed: bool,
    /// The open lock file: marks the fixture as in use (see
    /// [`remove_stale`]).
    lock: Option<std::fs::File>,
}

impl DemoFixture {
    /// Builds the fixture in a new folder `cleancraft-demo-<random>` inside
    /// `parent` (normally the user's temporary folder). `now` is the moment
    /// the invented files are dated against.
    pub fn create(parent: &Path, now: DateTime<Utc>) -> Result<DemoFixture, EngineError> {
        let tag = random_tag()?;
        std::fs::create_dir_all(parent).map_err(|e| io("parent folder", &e))?;
        let parent = plain_parent(parent).map_err(|e| io("parent folder", &e))?;
        let root = parent.join(format!("{FOLDER_PREFIX}{tag}"));
        std::fs::create_dir(&root).map_err(|e| io("fixture folder", &e))?;
        // Marker and lock come first: from here on the folder is known as a
        // fixture in use.
        let prepared = write_file(
            &root.join(MARKER_FILE),
            b"Demo data of CleanCraft. This folder is created by `cleancraft --demo` and removed when the demo window closes.\r\n",
        )
        .and_then(|()| take_lock(&root).map_err(|e| io("lock file", &e)));
        let lock = match prepared {
            Ok(lock) => lock,
            Err(error) => {
                remove_fixture_folder(&root);
                return Err(error);
            }
        };
        let mut fixture = DemoFixture {
            root,
            registry_base: format!(r"{REGISTRY_PARENT}\{tag}"),
            removed: false,
            lock: Some(lock),
        };
        if let Err(error) = fixture.populate(now) {
            fixture.remove();
            return Err(error);
        }
        Ok(fixture)
    }

    /// The fixture folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The registry subtree, as a path below `HKEY_CURRENT_USER`.
    pub fn registry_base(&self) -> &str {
        &self.registry_base
    }

    /// The three logical hives, mapped into the subtree.
    pub fn roots(&self) -> RegRoots {
        let base = |name: &str| RegBase {
            hive: Hive::CurrentUser,
            prefix: format!(r"{}\{name}", self.registry_base),
        };
        RegRoots {
            hklm: base("HKLM"),
            hkcu: base("HKCU"),
            hkcr: base("HKCR"),
        }
    }

    /// The invented Windows folder.
    pub fn windows(&self) -> PathBuf {
        self.root.join("Windows")
    }

    /// The invented system folder.
    pub fn system_dir(&self) -> PathBuf {
        self.windows().join("System32")
    }

    /// The invented profile folder.
    pub fn profile(&self) -> PathBuf {
        self.root.join("Users").join("demo-user")
    }

    /// The invented `ProgramData`.
    pub fn program_data(&self) -> PathBuf {
        self.root.join("ProgramData")
    }

    /// The invented local application data folder.
    pub fn local_app_data(&self) -> PathBuf {
        self.profile().join("AppData").join("Local")
    }

    /// The invented roaming application data folder.
    pub fn roaming_app_data(&self) -> PathBuf {
        self.profile().join("AppData").join("Roaming")
    }

    /// The invented folder of installed programs.
    pub fn program_files(&self) -> PathBuf {
        self.root.join("Programs")
    }

    /// The invented temporary folder of the user.
    pub fn temp(&self) -> PathBuf {
        self.local_app_data().join("Temp")
    }

    /// CleanCraft's data folder inside the fixture.
    pub fn data_dir(&self) -> PathBuf {
        self.local_app_data().join("CleanCraft")
    }

    /// The two browser folders of the fixture: one that can be cleaned and
    /// one that demo mode treats as running.
    pub fn browser_folders(&self) -> [PathBuf; 2] {
        let browsers = self.root.join("Browsers");
        DEMO_BROWSERS.map(|name| browsers.join(name).join("User Data"))
    }

    /// The browsers demo mode looks for, in place of the built-in list of
    /// section 4.2: invented names with their user data folders.
    pub fn browsers(&self) -> Vec<(String, PathBuf)> {
        DEMO_BROWSERS
            .iter()
            .map(|name| (*name).to_owned())
            .zip(self.browser_folders())
            .collect()
    }

    /// The sample files the shredder page lists at start in demo mode.
    pub fn shredder_samples(&self) -> Vec<PathBuf> {
        let folder = self.profile().join("Documents").join("Shredder samples");
        vec![
            folder.join("old-notes.txt"),
            folder.join("draft-letter.txt"),
            folder.join("Old project"),
        ]
    }

    /// The shortcut folders of S-01 inside the fixture.
    pub fn shortcut_roots(&self) -> Vec<ShortcutRoot> {
        vec![
            ShortcutRoot {
                path: self.profile().join("Desktop"),
                all_users: false,
            },
            ShortcutRoot {
                path: self.root.join("Users").join("Public").join("Desktop"),
                all_users: true,
            },
            ShortcutRoot {
                path: self.roaming_app_data().join("Start Menu"),
                all_users: false,
            },
        ]
    }

    /// Removes the folder and the registry subtree. Safe to call twice.
    /// Returns true when both are gone afterwards.
    pub fn remove(&mut self) -> bool {
        self.removed = true;
        // Close the lock file first; an open file cannot be deleted.
        self.lock = None;
        self.remove_registry();
        remove_fixture_folder(&self.root);
        !self.root.exists() && !self.registry_exists()
    }

    /// True while the registry subtree exists.
    pub fn registry_exists(&self) -> bool {
        win::registry::key_exists(Hive::CurrentUser, &self.registry_base, View::Bit64)
            .unwrap_or(false)
    }

    fn remove_registry(&self) {
        // Guard: only ever delete below the demo's own key.
        let prefix = format!(r"{REGISTRY_PARENT}\");
        if let Some(tag) = self.registry_base.strip_prefix(&prefix) {
            remove_fixture_registry(REGISTRY_PARENT, tag);
        }
    }

    fn file(
        &self,
        path: &Path,
        size: usize,
        age_days: i64,
        now: DateTime<Utc>,
    ) -> Result<(), EngineError> {
        write_file(path, &filler(size))?;
        set_age(path, now, age_days)
    }

    fn populate(&self, now: DateTime<Utc>) -> Result<(), EngineError> {
        // The registry key names its folder, for `remove_stale`.
        let key = Key::create(
            Hive::CurrentUser,
            &self.registry_base,
            View::Bit64,
            win::registry::ACCESS_SCAN | win::registry::ACCESS_SET_VALUE,
        )
        .map(|(key, _)| key)
        .map_err(|code| windows("registry keys", code))?;
        key.set_value(
            FOLDER_VALUE,
            win::registry::REG_SZ,
            &win::registry::encode_sz(&self.root.to_string_lossy()),
        )
        .map_err(|code| windows("registry values", code))?;
        self.populate_disk(now)?;
        self.populate_browsers()?;
        self.populate_programs_and_registry()?;
        self.populate_shortcuts()?;
        self.populate_shredder(now)?;
        self.populate_worktrees(now)?;
        self.populate_data(now)
    }

    fn populate_disk(&self, now: DateTime<Utc>) -> Result<(), EngineError> {
        let kb = 1024usize;
        // D-01: temporary files of the user. Files newer than the age limit
        // stay out of the list, as on a real PC.
        let temp = self.temp();
        self.file(&temp.join("setup-example-0412.log"), 96 * kb, 44, now)?;
        self.file(&temp.join("example-notes-update.tmp"), 1800 * kb, 31, now)?;
        self.file(&temp.join("sample-viewer-cache.tmp"), 2300 * kb, 23, now)?;
        self.file(&temp.join("~demo-export-17.tmp"), 640 * kb, 19, now)?;
        self.file(
            &temp.join("unpacked-0031").join("readme.txt"),
            4 * kb,
            60,
            now,
        )?;
        self.file(
            &temp.join("unpacked-0031").join("part-01.bin"),
            1500 * kb,
            60,
            now,
        )?;
        self.file(
            &temp.join("unpacked-0031").join("part-02.bin"),
            1500 * kb,
            60,
            now,
        )?;
        self.file(
            &temp.join("thumbnail-work").join("preview-001.tmp"),
            210 * kb,
            12,
            now,
        )?;
        self.file(
            &temp.join("thumbnail-work").join("preview-002.tmp"),
            190 * kb,
            12,
            now,
        )?;
        self.file(&temp.join("todays-download.tmp"), 300 * kb, 0, now)?;
        // D-02: needs administrator rights.
        let system_temp = self.windows().join("SystemTemp");
        self.file(
            &system_temp.join("service-update-0007.tmp"),
            900 * kb,
            40,
            now,
        )?;
        self.file(&system_temp.join("driver-setup.log"), 120 * kb, 25, now)?;
        // D-03 and D-04: Windows error reports.
        let wer = self
            .program_data()
            .join("Microsoft")
            .join("Windows")
            .join("WER");
        for (folder, days) in [
            ("AppCrash_example-notes.exe_0a1b2c3d", 75),
            ("AppCrash_sample-viewer.exe_4e5f6a7b", 52),
            ("AppHang_demo-tool.exe_8c9d0e1f", 38),
        ] {
            let report = wer.join("ReportArchive").join(folder);
            self.file(&report.join("Report.wer"), 14 * kb, days, now)?;
            self.file(&report.join("memory.hdmp"), 420 * kb, days, now)?;
            set_age(&report, now, days)?;
        }
        let queued = wer
            .join("ReportQueue")
            .join("AppCrash_demo-tool.exe_11223344");
        self.file(&queued.join("Report.wer"), 12 * kb, 45, now)?;
        set_age(&queued, now, 45)?;
        // D-05: crash dumps of programs.
        let dumps = self.local_app_data().join("CrashDumps");
        self.file(
            &dumps.join("example-notes.exe.4812.dmp"),
            2600 * kb,
            28,
            now,
        )?;
        self.file(&dumps.join("sample-viewer.exe.9920.dmp"), 1900 * kb, 9, now)?;
        // D-06 and D-07: need administrator rights.
        self.file(
            &self.windows().join("Minidump").join("040126-0001-01.dmp"),
            700 * kb,
            90,
            now,
        )?;
        let logs = self.windows().join("Logs").join("CBS");
        self.file(&logs.join("CBS.log"), 300 * kb, 1, now)?;
        self.file(&logs.join("CbsPersist_20260301.cab"), 800 * kb, 120, now)?;
        // D-08: needs administrator rights.
        let download = self.windows().join("SoftwareDistribution").join("Download");
        self.file(
            &download.join("0a1b2c3d4e5f").join("update-package.cab"),
            3200 * kb,
            20,
            now,
        )?;
        // D-15 to D-17: package caches.
        let pip = self.local_app_data().join("pip").join("Cache");
        self.file(
            &pip.join("http").join("a").join("1").join("a1b2c3"),
            850 * kb,
            70,
            now,
        )?;
        self.file(
            &pip.join("wheels")
                .join("b2")
                .join("example_package-1.0-py3-none-any.whl"),
            600 * kb,
            70,
            now,
        )?;
        let npm = self.local_app_data().join("npm-cache").join("_cacache");
        self.file(
            &npm.join("content-v2")
                .join("sha512")
                .join("0a")
                .join("1b2c3d"),
            1100 * kb,
            33,
            now,
        )?;
        self.file(
            &npm.join("index-v5").join("4e").join("5f6a7b"),
            6 * kb,
            33,
            now,
        )?;
        let nuget = self.local_app_data().join("NuGet").join("v3-cache");
        self.file(
            &nuget
                .join("0123456789abcdef$example-feed")
                .join("list_example.package.dat"),
            240 * kb,
            15,
            now,
        )?;
        // The folders that rule G-10 protects must exist.
        for folder in [
            self.system_dir(),
            self.windows().join("SysWOW64"),
            self.roaming_app_data(),
        ] {
            std::fs::create_dir_all(&folder).map_err(|e| io("system folders", &e))?;
        }
        Ok(())
    }

    fn populate_browsers(&self) -> Result<(), EngineError> {
        let [example, sample] = self.browser_folders();
        browser_profile(&example, "Default", 3)?;
        browser_profile(&example, "Profile 1", 1)?;
        browser_profile(&sample, "Default", 2)?;
        // Chromium keeps a file `lockfile` open while it runs; demo mode
        // answers "running" for this folder through `DemoSystem`.
        write_file(&sample.join("lockfile"), b"")
    }

    fn populate_programs_and_registry(&self) -> Result<(), EngineError> {
        let roots = self.roots();
        let programs = self.program_files();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        // Installed programs that exist …
        let notes = programs.join("Example Notes");
        let viewer = programs.join("Sample Viewer");
        let tool = programs.join("Demo Tool");
        for (folder, exe) in [
            (&notes, "example-notes.exe"),
            (&viewer, "sample-viewer.exe"),
            (&tool, "demo-tool.exe"),
        ] {
            write_file(&folder.join(exe), b"This is demo data, not a program.\r\n")?;
            write_file(
                &folder.join("uninstall.exe"),
                b"This is demo data, not a program.\r\n",
            )?;
        }
        write_file(
            &self.system_dir().join("demo-shared.dll"),
            b"This is demo data, not a library.\r\n",
        )?;
        // … and ones whose files are gone.
        let gone_player = programs.join("Removed Player");
        let gone_tool = programs.join("Old Backup Tool");

        let program =
            |key: &str, values: &[(&str, &str)], size_kb: Option<u32>| -> Result<(), EngineError> {
                let path = format!(r"{UNINSTALL}\{key}");
                for (name, value) in values {
                    set_sz(&roots.hklm, &path, name, value)?;
                }
                if let Some(size) = size_kb {
                    set_dword(&roots.hklm, &path, "EstimatedSize", size)?;
                }
                Ok(())
            };
        program(
            "ExampleNotes",
            &[
                ("DisplayName", "Example Notes"),
                ("Publisher", "Example Works"),
                ("DisplayVersion", "3.2.1"),
                ("InstallDate", "20260114"),
                (
                    "UninstallString",
                    &format!("\"{}\"", text(notes.join("uninstall.exe"))),
                ),
            ],
            Some(48_200),
        )?;
        program(
            "SampleViewer",
            &[
                ("DisplayName", "Sample Viewer"),
                ("Publisher", "Sample Studio"),
                ("DisplayVersion", "11.0"),
                ("InstallDate", "20250903"),
                (
                    "UninstallString",
                    &format!("\"{}\" /remove", text(viewer.join("uninstall.exe"))),
                ),
            ],
            Some(212_000),
        )?;
        program(
            "DemoTool",
            &[
                ("DisplayName", "Demo Tool"),
                ("Publisher", "Demo Workshop"),
                ("DisplayVersion", "0.9"),
                ("UninstallString", &text(tool.join("uninstall.exe"))),
            ],
            None,
        )?;
        program(
            "RemovedPlayer",
            &[
                ("DisplayName", "Removed Player"),
                ("Publisher", "Sample Studio"),
                ("DisplayVersion", "2.4"),
                ("InstallDate", "20240520"),
                (
                    "UninstallString",
                    &format!("\"{}\"", text(gone_player.join("uninstall.exe"))),
                ),
            ],
            Some(95_000),
        )?;
        // An uninstall command that runs through a program loader: listed,
        // never started.
        program(
            "SampleArchiver",
            &[
                ("DisplayName", "Sample Archiver"),
                ("Publisher", "Example Works"),
                ("DisplayVersion", "7.1"),
                ("InstallDate", "20250318"),
                (
                    "UninstallString",
                    "rundll32.exe sample-archiver-setup.dll,Remove",
                ),
            ],
            Some(8_400),
        )?;
        program(
            "DemoRuntime",
            &[
                ("DisplayName", "Demo Runtime Library"),
                ("Publisher", "Demo Workshop"),
                ("DisplayVersion", "14.3"),
                ("InstallDate", "20251122"),
            ],
            Some(23_500),
        )?;
        set_dword(
            &roots.hklm,
            &format!(r"{UNINSTALL}\DemoRuntime"),
            "NoRemove",
            1,
        )?;
        // One Windows Installer product, so that the page has a row whose
        // uninstaller can be started while CleanCraft runs with
        // administrator rights (P-05). The demo launcher starts nothing.
        program(
            DEMO_PRODUCT_CODE,
            &[
                ("DisplayName", "Demo Planner"),
                ("Publisher", "Example Works"),
                ("DisplayVersion", "2.6"),
                ("InstallDate", "20260302"),
                (
                    "UninstallString",
                    &format!("MsiExec.exe /X{DEMO_PRODUCT_CODE}"),
                ),
            ],
            Some(31_000),
        )?;
        set_dword(
            &roots.hklm,
            &format!(r"{UNINSTALL}\{DEMO_PRODUCT_CODE}"),
            "WindowsInstaller",
            1,
        )?;

        // R-10: application paths.
        set_sz(
            &roots.hklm,
            &format!(r"{APP_PATHS}\example-notes.exe"),
            "",
            &text(notes.join("example-notes.exe")),
        )?;
        set_sz(
            &roots.hklm,
            &format!(r"{APP_PATHS}\removed-player.exe"),
            "",
            &text(gone_player.join("removed-player.exe")),
        )?;
        set_sz(
            &roots.hkcu,
            &format!(r"{APP_PATHS}\old-backup-tool.exe"),
            "",
            &text(gone_tool.join("old-backup-tool.exe")),
        )?;
        // R-11: programs started at sign-in.
        set_sz(
            &roots.hkcu,
            RUN,
            "Example Notes",
            &format!("\"{}\" --minimized", text(notes.join("example-notes.exe"))),
        )?;
        set_sz(
            &roots.hkcu,
            RUN,
            "Old Backup Tool",
            &format!("\"{}\" --tray", text(gone_tool.join("old-backup-tool.exe"))),
        )?;
        set_sz(
            &roots.hklm,
            RUN,
            "Removed Player Helper",
            &format!(
                "{} /background",
                text(gone_player.join("player-helper.exe"))
            ),
        )?;
        // R-12: shared file counters.
        set_dword(
            &roots.hklm,
            SHARED_DLLS,
            &text(self.system_dir().join("demo-shared.dll")),
            2,
        )?;
        set_dword(
            &roots.hklm,
            SHARED_DLLS,
            &text(gone_player.join("codec-pack.dll")),
            1,
        )?;
        // R-14: file associations of the current user.
        set_sz(
            &roots.hkcu,
            &format!(r"{USER_CLASSES}\.demoplay"),
            "",
            "RemovedPlayer.Media.1",
        )?;
        set_sz(
            &roots.hkcu,
            &format!(r"{USER_CLASSES}\.demonote"),
            "",
            "ExampleNotes.Document.1",
        )?;
        set_sz(
            &roots.hkcr,
            "ExampleNotes.Document.1",
            "",
            "Example Notes document",
        )?;
        set_sz(
            &roots.hkcu,
            &format!(r"{USER_CLASSES}\Applications\old-backup-tool.exe\shell\open\command"),
            "",
            &format!("\"{}\" \"%1\"", text(gone_tool.join("old-backup-tool.exe"))),
        )?;
        set_sz(
            &roots.hkcu,
            &format!(r"{USER_CLASSES}\Applications\example-notes.exe\shell\open\command"),
            "",
            &format!("\"{}\" \"%1\"", text(notes.join("example-notes.exe"))),
        )?;
        Ok(())
    }

    fn populate_shortcuts(&self) -> Result<(), EngineError> {
        let _com = win::shell::ComApartment::new();
        let programs = self.program_files();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let desktop = self.profile().join("Desktop");
        let public = self.root.join("Users").join("Public").join("Desktop");
        let start = self.roaming_app_data().join("Start Menu").join("Programs");
        let links = [
            (
                desktop.join("Example Notes.lnk"),
                programs.join("Example Notes").join("example-notes.exe"),
            ),
            (
                desktop.join("Removed Player.lnk"),
                programs.join("Removed Player").join("removed-player.exe"),
            ),
            (
                desktop.join("Old Backup Tool.lnk"),
                programs.join("Old Backup Tool").join("old-backup-tool.exe"),
            ),
            (
                public.join("Removed Player.lnk"),
                programs.join("Removed Player").join("removed-player.exe"),
            ),
            (
                start.join("Sample Viewer.lnk"),
                programs.join("Sample Viewer").join("sample-viewer.exe"),
            ),
            (
                start.join("Old Backup Tool").join("Old Backup Tool.lnk"),
                programs.join("Old Backup Tool").join("old-backup-tool.exe"),
            ),
            (
                start.join("Old Backup Tool").join("Restore Wizard.lnk"),
                programs.join("Old Backup Tool").join("restore-wizard.exe"),
            ),
        ];
        for (link, target) in links {
            if let Some(parent) = link.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io("shortcut folders", &e))?;
            }
            win::shell::create_shortcut(&link, &text(target))
                .map_err(|code| windows("shortcuts", code))?;
        }
        Ok(())
    }

    fn populate_shredder(&self, now: DateTime<Utc>) -> Result<(), EngineError> {
        let samples = self.shredder_samples();
        let [notes, letter, project] = samples.as_slice() else {
            return Ok(());
        };
        write_file(
            notes,
            &b"Invented notes for the shredder demo.\r\n".repeat(400),
        )?;
        set_age(notes, now, 200)?;
        write_file(
            letter,
            &b"An invented draft letter. Nothing here is real.\r\n".repeat(120),
        )?;
        set_age(letter, now, 90)?;
        self.file(&project.join("plan.txt"), 9 * 1024, 300, now)?;
        self.file(
            &project.join("figures").join("table-1.csv"),
            40 * 1024,
            300,
            now,
        )?;
        self.file(
            &project.join("figures").join("table-2.csv"),
            36 * 1024,
            300,
            now,
        )
    }

    /// Two invented repositories with the worktrees that sessions of AI
    /// coding tools left behind: some that can go, one with work in it, one
    /// that is in use.
    fn populate_worktrees(&self, now: DateTime<Utc>) -> Result<(), EngineError> {
        let shop = DemoRepository::create(&self.profile().join("Projects").join("example-shop"))?;
        let site = DemoRepository::create(&self.profile().join("Projects").join("sample-site"))?;

        let claude = shop.folder.join(".claude").join("worktrees");
        let old = claude.join("brave-lamp-1a2b3c");
        shop.add_worktree(&old, Some("claude/brave-lamp-1a2b3c"))?;
        write_file(&old.join(".env"), b"EXAMPLE_KEY=invented\n")?;
        write_file(
            &old.join("node_modules").join("example").join("index.js"),
            &filler(6 * 1024 * 1024),
        )?;
        set_tree_age(&old, now, 41)?;

        let recent = claude.join("quiet-river-4d5e6f");
        shop.add_worktree(&recent, Some("claude/quiet-river-4d5e6f"))?;
        write_file(
            &recent.join("node_modules").join("example").join("index.js"),
            &filler(5 * 1024 * 1024),
        )?;

        let empty = claude.join("old-lantern-7a8b9c");
        std::fs::create_dir_all(&empty).map_err(|e| io("folders", &e))?;
        set_age(&empty, now, 60)?;

        let cursor = self.profile().join(r".cursor\worktrees\sample-site\x7k2p");
        site.add_worktree(&cursor, Some("feature/new-header"))?;
        write_file(
            &cursor.join("notes.md"),
            b"An invented note that was never committed.\n",
        )?;
        write_file(
            &cursor.join("dist").join("site.js"),
            &filler(3 * 1024 * 1024),
        )?;
        set_tree_age(&cursor, now, 75)?;

        let codex = self.profile().join(r".codex\worktrees\9f3c\sample-site");
        site.add_worktree(&codex, None)?;
        write_file(
            &codex.join("dist").join("site.js"),
            &filler(4 * 1024 * 1024),
        )?;
        set_tree_age(&codex, now, 28)
    }

    fn populate_data(&self, now: DateTime<Utc>) -> Result<(), EngineError> {
        let data = DataDir::new(self.data_dir());
        let mut settings = SettingsStore::load(&data);
        settings.settings.keep_sites = vec![String::from("example.com")];
        settings.save(&data)?;

        // Invented statistics, so that the statistics page shows its chart.
        let mut stats = StatsStore::load(&data);
        let mb = 1024 * 1024u64;
        let runs: [(i64, RunKind, &str, u64, u64, u64); 15] = [
            (340, RunKind::Disk, "D-01", 310 * mb, 420, 3),
            (300, RunKind::Quick, "D-01", 120 * mb, 180, 0),
            (262, RunKind::Browser, "B-10", 540 * mb, 2600, 12),
            (230, RunKind::Disk, "D-11", 890 * mb, 64, 0),
            (201, RunKind::Automatic, "D-01", 75 * mb, 96, 1),
            (170, RunKind::Quick, "D-01", 210 * mb, 240, 2),
            (141, RunKind::Registry, "R-11", 0, 6, 0),
            (118, RunKind::Disk, "D-05", 1240 * mb, 9, 0),
            (92, RunKind::Browser, "B-10", 410 * mb, 1900, 7),
            (64, RunKind::Shortcuts, "S-08", 0, 4, 0),
            (52, RunKind::Worktrees, "W-10", 730 * mb, 3, 1),
            (45, RunKind::Quick, "D-01", 180 * mb, 205, 0),
            (27, RunKind::Shredder, "M-1", 12 * mb, 5, 0),
            (12, RunKind::Automatic, "D-01", 96 * mb, 130, 0),
            (3, RunKind::Quick, "D-01", 260 * mb, 310, 4),
        ];
        for (days_ago, kind, category, bytes, removed, skipped) in runs {
            let Some(time) = now.checked_sub_signed(chrono::Duration::days(days_ago)) else {
                continue;
            };
            let mut categories = BTreeMap::new();
            categories.insert(
                category.to_owned(),
                CategoryNumbers {
                    bytes,
                    removed,
                    skipped,
                },
            );
            stats.record(RunRecord::new(time, kind, categories));
        }
        stats.save(&data)
    }
}

impl Drop for DemoFixture {
    fn drop(&mut self) {
        if !self.removed {
            self.remove();
        }
    }
}

fn git(e: gix::Error) -> EngineError {
    EngineError::Format(format!("building the demo data (repositories): {e}"))
}

/// The files of the invented repositories, sorted by name as Git needs it.
const DEMO_PROJECT: [(&str, &str); 4] = [
    (".gitignore", "node_modules/\ndist/\n.env\n"),
    ("README.md", "# An invented project\n"),
    ("index.js", "console.log('An invented project');\n"),
    ("package.json", "{ \"name\": \"invented-project\" }\n"),
];

/// An invented Git repository with one commit. It is built with `gix`, with
/// none of the Git settings of the real PC.
struct DemoRepository {
    folder: PathBuf,
    repo: gix::Repository,
    commit: gix::ObjectId,
    tree: gix::ObjectId,
}

impl DemoRepository {
    fn create(folder: &Path) -> Result<DemoRepository, EngineError> {
        let repo: gix::Repository = gix::ThreadSafeRepository::init_opts(
            folder,
            gix::create::Kind::WithWorktree,
            gix::create::Options::default(),
            gix::open::Options::isolated(),
        )
        .map_err(git)?
        .into();
        let mut tree = gix::objs::Tree::empty();
        for (name, text) in DEMO_PROJECT {
            write_file(&folder.join(name), text.as_bytes())?;
            tree.entries.push(gix::objs::tree::Entry {
                mode: gix::objs::tree::EntryKind::Blob.into(),
                filename: name.into(),
                oid: repo.write_blob(text).map_err(git)?.detach(),
            });
        }
        let tree = repo.write_object(&tree).map_err(git)?.detach();
        let author = gix::actor::SignatureRef {
            name: "Demo User".into(),
            email: "demo@example.com".into(),
            time: "1700000000 +0000",
        };
        let commit = repo
            .commit_as(
                author,
                author,
                "refs/heads/main",
                "An invented commit",
                tree,
                gix::commit::NO_PARENT_IDS,
            )
            .map_err(git)?
            .detach();
        Ok(DemoRepository {
            folder: folder.to_path_buf(),
            repo,
            commit,
            tree,
        })
    }

    /// Adds a linked worktree on a new branch, or with a detached `HEAD`.
    fn add_worktree(&self, path: &Path, branch: Option<&str>) -> Result<(), EngineError> {
        for (name, text) in DEMO_PROJECT {
            write_file(&path.join(name), text.as_bytes())?;
        }
        let id = path
            .strip_prefix(&self.folder)
            .ok()
            .and_then(Path::file_name)
            .map_or_else(
                || format!("demo-{}", branch.map_or("detached", |_| "branch")),
                |name| name.to_string_lossy().into_owned(),
            );
        let git_dir = self.repo.git_dir().join("worktrees").join(id);
        let slashes = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let head = match branch {
            Some(branch) => {
                let target = format!("{}\n", self.commit);
                write_file(
                    &self.repo.git_dir().join("refs/heads").join(branch),
                    target.as_bytes(),
                )?;
                format!("ref: refs/heads/{branch}\n")
            }
            None => format!("{}\n", self.commit),
        };
        write_file(&git_dir.join("HEAD"), head.as_bytes())?;
        write_file(&git_dir.join("commondir"), b"../..\n")?;
        write_file(
            &git_dir.join("gitdir"),
            format!("{}\n", slashes(&path.join(".git"))).as_bytes(),
        )?;
        write_file(
            &path.join(".git"),
            format!("gitdir: {}\n", slashes(&git_dir)).as_bytes(),
        )?;
        let state = gix::index::State::from(self.repo.index_from_tree(&self.tree).map_err(git)?);
        gix::index::File::from_state(state, git_dir.join("index"))
            .write(gix::index::write::Options::default(), Default::default())
            .map_err(git)
    }
}

/// [`set_age`] for a worktree: every file and folder in it and its `HEAD`.
fn set_tree_age(worktree: &Path, now: DateTime<Utc>, days: i64) -> Result<(), EngineError> {
    let link = std::fs::read_to_string(worktree.join(".git")).map_err(|e| io("files", &e))?;
    if let Some(git_dir) = link.strip_prefix("gitdir: ") {
        set_age(&Path::new(git_dir.trim()).join("HEAD"), now, days)?;
    }
    let mut stack = vec![worktree.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in win::fs::read_dir(&dir).map_err(|code| windows("folders", code))? {
            let path = dir.join(&entry.name);
            if entry.is_dir() {
                stack.push(path);
            } else {
                set_age(&path, now, days)?;
            }
        }
        set_age(&dir, now, days)?;
    }
    Ok(())
}

fn filler(size: usize) -> Vec<u8> {
    const LINE: &[u8] =
        b"CleanCraft demo data. This file is invented and holds nothing of value.\r\n";
    LINE.iter().copied().cycle().take(size).collect()
}

fn write_file(path: &Path, contents: &[u8]) -> Result<(), EngineError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io("folders", &e))?;
    }
    std::fs::write(path, contents).map_err(|e| io("files", &e))
}

/// Makes a file or folder look `days` days old (creation and last write).
fn set_age(path: &Path, now: DateTime<Utc>, days: i64) -> Result<(), EngineError> {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    let Some(time) = now.checked_sub_signed(chrono::Duration::days(days)) else {
        return Ok(());
    };
    // FILE_FLAG_BACKUP_SEMANTICS lets the same call open a folder.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(0x0200_0000)
        .open(path)
        .map_err(|e| io("file times", &e))?;
    let times = std::fs::FileTimes::new()
        .set_created(time.into())
        .set_modified(time.into());
    file.set_times(times).map_err(|e| io("file times", &e))
}

fn clear_read_only(root: &Path) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let mut permissions = meta.permissions();
            if permissions.readonly() {
                // The program is Windows-only: this clears the read-only
                // attribute of an invented file inside the fixture.
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                let _ = std::fs::set_permissions(entry.path(), permissions);
            }
            // A link is removed as a link and never followed.
            if meta.is_dir() && !meta.file_type().is_symlink() {
                stack.push(entry.path());
            }
        }
    }
}

fn open_for_writing(base: &RegBase, path: &str) -> Result<Key, EngineError> {
    let access = win::registry::ACCESS_SCAN
        | win::registry::ACCESS_SET_VALUE
        | win::registry::ACCESS_CREATE_SUB_KEY;
    Key::create(base.hive, &base.full_path(path), View::Bit64, access)
        .map(|(key, _)| key)
        .map_err(|code| windows("registry keys", code))
}

fn set_sz(base: &RegBase, path: &str, name: &str, text: &str) -> Result<(), EngineError> {
    open_for_writing(base, path)?
        .set_value(name, win::registry::REG_SZ, &win::registry::encode_sz(text))
        .map_err(|code| windows("registry values", code))
}

fn set_dword(base: &RegBase, path: &str, name: &str, value: u32) -> Result<(), EngineError> {
    open_for_writing(base, path)?
        .set_value(name, win::registry::REG_DWORD, &value.to_le_bytes())
        .map_err(|code| windows("registry values", code))
}

fn database(path: &Path, sql: &str) -> Result<(), EngineError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io("browser folders", &e))?;
    }
    let failed = |e: rusqlite::Error| {
        EngineError::Format(format!("building the demo data (browser database): {e}"))
    };
    let connection = Connection::open(path).map_err(failed)?;
    connection.execute_batch(sql).map_err(failed)
}

/// A Chromium-style profile with invented contents: cache files, a cookie
/// database and a history database in the table layout the browser rules
/// name (B-12, B-13).
fn browser_profile(user_data: &Path, name: &str, scale: usize) -> Result<(), EngineError> {
    let profile = user_data.join(name);
    write_file(&user_data.join("Local State"), b"{}")?;
    write_file(&profile.join("Preferences"), b"{}")?;
    write_file(&profile.join("Bookmarks"), b"{}")?;
    let cache = profile.join("Cache").join("Cache_Data");
    write_file(&cache.join("index"), &filler(24 * 1024))?;
    for n in 0..(6 * scale) {
        write_file(
            &cache.join(format!("f_{n:06x}")),
            &filler((90 + 37 * n) * 1024),
        )?;
    }
    database(
        &profile.join("Network").join("Cookies"),
        "CREATE TABLE meta(key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
         INSERT INTO meta VALUES ('version', '24');
         CREATE TABLE cookies(creation_utc INTEGER NOT NULL, host_key TEXT NOT NULL,
             name TEXT NOT NULL, encrypted_value BLOB NOT NULL);
         INSERT INTO cookies VALUES (1, '.example.com', 'session', x'00');
         INSERT INTO cookies VALUES (2, 'www.example.com', 'language', x'00');
         INSERT INTO cookies VALUES (3, '.shop.example.org', 'basket', x'00');
         INSERT INTO cookies VALUES (4, '.shop.example.org', 'visitor', x'00');
         INSERT INTO cookies VALUES (5, 'news.example.net', 'consent', x'00');
         INSERT INTO cookies VALUES (6, '.tracker.test', 'id', x'00');
         INSERT INTO cookies VALUES (7, '.tracker.test', 'seen', x'00');
         INSERT INTO cookies VALUES (8, 'forum.invalid', 'login', x'00');",
    )?;
    database(
        &profile.join("History"),
        "CREATE TABLE meta(key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
         INSERT INTO meta VALUES ('version', '70');
         INSERT INTO meta VALUES ('last_compatible_version', '16');
         CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT, url LONGVARCHAR, title LONGVARCHAR);
         CREATE TABLE visits(id INTEGER PRIMARY KEY AUTOINCREMENT, url INTEGER NOT NULL, visit_time INTEGER NOT NULL);
         CREATE TABLE keyword_search_terms(keyword_id INTEGER NOT NULL, url_id INTEGER NOT NULL, term LONGVARCHAR NOT NULL);
         CREATE TABLE downloads(id INTEGER PRIMARY KEY, target_path LONGVARCHAR NOT NULL);
         CREATE TABLE downloads_url_chains(id INTEGER NOT NULL, chain_index INTEGER NOT NULL, url LONGVARCHAR NOT NULL);
         CREATE TABLE downloads_slices(download_id INTEGER NOT NULL, offset INTEGER NOT NULL);
         INSERT INTO urls(url, title) VALUES ('https://example.com/', 'Example page');
         INSERT INTO urls(url, title) VALUES ('https://shop.example.org/', 'Example shop');
         INSERT INTO urls(url, title) VALUES ('https://news.example.net/', 'Example news');
         INSERT INTO visits(url, visit_time) VALUES (1, 100), (1, 200), (2, 300), (3, 400), (3, 500);
         INSERT INTO keyword_search_terms VALUES (1, 1, 'example');
         INSERT INTO downloads VALUES (1, 'demo-file-1.zip');
         INSERT INTO downloads VALUES (2, 'demo-file-2.zip');
         INSERT INTO downloads_url_chains VALUES (1, 0, 'https://example.com/demo-file-1.zip');
         INSERT INTO downloads_url_chains VALUES (2, 0, 'https://example.com/demo-file-2.zip');
         INSERT INTO downloads_slices VALUES (1, 0);",
    )
}

/// The Windows stores and services of demo mode: all in memory (D-11, D-12,
/// D-20). Nothing of the real PC is asked or changed.
#[derive(Debug)]
pub struct DemoOps {
    recycle_bin: Mutex<BTreeMap<String, (u64, u64)>>,
    internet_cache: Mutex<Vec<(Vec<u16>, u64)>>,
}

impl DemoOps {
    fn new(drive_root: &str) -> DemoOps {
        let mut recycle_bin = BTreeMap::new();
        recycle_bin.insert(drive_root.to_uppercase(), (148 * 1024 * 1024, 37));
        let internet_cache = (1..=24u64)
            .map(|n| {
                let name: Vec<u16> = format!("https://example.com/demo/item-{n:02}")
                    .encode_utf16()
                    .collect();
                (name, 20_000 + n * 3_500)
            })
            .collect();
        DemoOps {
            recycle_bin: Mutex::new(recycle_bin),
            internet_cache: Mutex::new(internet_cache),
        }
    }
}

impl SystemOps for DemoOps {
    fn recycle_bin_query(&self, drive_root: &str) -> Result<(u64, u64), u32> {
        let bins = self.recycle_bin.lock().unwrap_or_else(|e| e.into_inner());
        Ok(bins
            .get(&drive_root.to_uppercase())
            .copied()
            .unwrap_or((0, 0)))
    }

    fn recycle_bin_empty(&self, drive_root: &str) -> Result<(), u32> {
        let mut bins = self.recycle_bin.lock().unwrap_or_else(|e| e.into_inner());
        bins.insert(drive_root.to_uppercase(), (0, 0));
        Ok(())
    }

    fn inet_cache_entries(&self) -> Result<Vec<(Vec<u16>, u64)>, u32> {
        Ok(self
            .internet_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn inet_cache_delete(&self, source_name: &[u16]) -> Result<(), u32> {
        let mut entries = self
            .internet_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let before = entries.len();
        entries.retain(|(name, _)| name != source_name);
        if entries.len() == before {
            Err(win::ERROR_FILE_NOT_FOUND)
        } else {
            Ok(())
        }
    }

    fn service_running(&self, _name: &str) -> Result<bool, u32> {
        Ok(false)
    }

    fn service_stop(&self, _name: &str, _timeout: Duration) -> Result<(), u32> {
        Ok(())
    }

    fn service_start(&self, _name: &str) -> Result<(), u32> {
        Ok(())
    }
}

/// The file-system questions of the target test (T-01..T-05), answered from
/// the fixture only: a path outside the fixture is never looked at and
/// counts as unknown.
#[derive(Debug)]
pub struct DemoPaths {
    root: String,
    drive: char,
    system32: String,
    wow64: String,
}

impl PathEnvironment for DemoPaths {
    fn expand(&self, text: &str) -> Option<String> {
        // No variable of the real PC is expanded; a reference stays as it is
        // and makes the target unknown (T-01).
        Some(text.to_owned())
    }

    fn is_network_path(&self, _path: &str) -> bool {
        false
    }

    fn logical_drives(&self) -> u32 {
        let bit = (self.drive as u32).wrapping_sub('A' as u32);
        if bit < 26 { 1 << bit } else { 0 }
    }

    fn drive_type(&self, root: &str) -> u32 {
        let same = root
            .chars()
            .next()
            .is_some_and(|letter| letter.to_ascii_uppercase() == self.drive);
        if same { DRIVE_FIXED } else { DRIVE_NO_ROOT_DIR }
    }

    fn attributes(&self, path: &str) -> Result<u32, u32> {
        let normalized = normalize_path_text(path);
        if normalized == self.root || is_inside(&normalized, &self.root) {
            win::fs::attributes_plain(path)
        } else {
            Err(win::ERROR_ACCESS_DENIED)
        }
    }

    fn system32_dir(&self) -> Option<String> {
        Some(self.system32.clone())
    }

    fn system_wow64_dir(&self) -> Option<String> {
        Some(self.wow64.clone())
    }
}

/// The drive questions of the shredder in demo mode. The answers describe
/// an ordinary local flash drive, so the page shows the warning of M-31.
#[derive(Debug, Clone, Copy, Default)]
pub struct DemoShredSystem;

impl ShredSystem for DemoShredSystem {
    fn fill_random(&self, buffer: &mut [u8]) -> Result<(), u32> {
        win::random::fill_random(buffer)
    }

    fn drive_type(&self, _root: &str) -> u32 {
        DRIVE_FIXED
    }

    fn volume_flags(&self, _root: &str) -> Result<u32, u32> {
        Ok(0)
    }

    fn incurs_seek_penalty(&self, _drive_letter: char) -> Result<bool, u32> {
        Ok(false)
    }
}

/// The product code of the one invented Windows Installer product of the
/// fixture ("Demo Planner"). It exists only in the fixture's own registry
/// subtree and in [`DemoMsi`]; Windows Installer itself is never asked.
pub const DEMO_PRODUCT_CODE: &str = "{C1EA0C0D-DE30-4000-8000-0000000D3A00}";

/// Windows Installer in demo mode: knows the fixture's one invented
/// product and nothing of the PC.
#[derive(Debug, Clone, Copy, Default)]
pub struct DemoMsi;

impl MsiSource for DemoMsi {
    fn user_products(&self) -> Vec<MsiProduct> {
        Vec::new()
    }

    fn is_known_product(&self, product_code: &str) -> bool {
        product_code.eq_ignore_ascii_case(DEMO_PRODUCT_CODE)
    }
}

/// System Restore in demo mode: never asked, never creates anything.
#[derive(Debug, Clone, Copy, Default)]
pub struct DemoRestorePoints;

impl RestorePoints for DemoRestorePoints {
    fn begin(&self, _description: &str) -> Result<i64, u32> {
        Err(win::ERROR_ACCESS_DENIED)
    }

    fn end(&self, _sequence_number: i64) -> Result<(), u32> {
        Ok(())
    }
}

/// How long the pretended uninstaller of demo mode "runs".
pub const DEMO_UNINSTALLER_RUNS: Duration = Duration::from_secs(4);

struct DemoProcess {
    until: Instant,
}

impl RunningProcess for DemoProcess {
    fn is_running(&self) -> bool {
        Instant::now() < self.until
    }
}

/// "Uninstall…" in demo mode: starts nothing and pretends that an
/// uninstaller runs for a few seconds, so the page can show its state.
#[derive(Debug, Clone, Copy, Default)]
pub struct DemoLauncher;

impl Launcher for DemoLauncher {
    fn create_process(&self, _command_line: &str) -> Result<Box<dyn RunningProcess>, u32> {
        Ok(Box::new(DemoProcess {
            until: Instant::now() + DEMO_UNINSTALLER_RUNS,
        }))
    }
}

/// What [`crate::engine::system::System`] keeps for demo mode.
#[derive(Debug)]
pub struct DemoSystem {
    /// The fixture folder.
    pub root: PathBuf,
    /// The in-memory Windows stores.
    pub ops: DemoOps,
    /// The target test, limited to the fixture.
    pub paths: DemoPaths,
    /// The shredder's drive questions.
    pub shred: DemoShredSystem,
    /// Windows Installer stand-in.
    pub msi: DemoMsi,
    /// System Restore stand-in.
    pub restore_points: DemoRestorePoints,
    /// The launcher that starts nothing.
    pub launcher: DemoLauncher,
    /// The shortcut folders of the fixture.
    pub shortcut_roots: Vec<ShortcutRoot>,
    /// The browsers of the fixture: name and user data folder.
    pub browsers: Vec<(String, PathBuf)>,
    /// The browser folder that counts as running.
    pub running_browser: PathBuf,
    /// The fixture's drive as a root like `C:\`.
    pub drive_root: String,
    /// The user's temporary folder inside the fixture.
    pub temp: PathBuf,
    /// The sample files offered on the shredder page.
    pub shredder_samples: Vec<PathBuf>,
    /// The real system folder: `reg.exe` writes the `.reg` files of a
    /// registry backup (R-22) and is a program of Windows itself.
    pub real_system_dir: PathBuf,
}

impl DemoSystem {
    /// Collects the stand-ins for a fixture.
    pub fn new(fixture: &DemoFixture) -> DemoSystem {
        let root_text = normalize_path_text(&fixture.root().to_string_lossy());
        let drive = root_text
            .chars()
            .next()
            .map_or('C', |c| c.to_ascii_uppercase());
        let drive_root = format!("{drive}:\\");
        let [_, running_browser] = fixture.browser_folders();
        DemoSystem {
            root: fixture.root().to_path_buf(),
            ops: DemoOps::new(&drive_root),
            paths: DemoPaths {
                root: root_text,
                drive,
                system32: fixture.system_dir().to_string_lossy().into_owned(),
                wow64: fixture
                    .windows()
                    .join("SysWOW64")
                    .to_string_lossy()
                    .into_owned(),
            },
            shred: DemoShredSystem,
            msi: DemoMsi,
            restore_points: DemoRestorePoints,
            launcher: DemoLauncher,
            shortcut_roots: fixture.shortcut_roots(),
            browsers: fixture.browsers(),
            running_browser,
            drive_root,
            temp: fixture.temp(),
            shredder_samples: fixture.shredder_samples(),
            real_system_dir: win::sys::system_directory().unwrap_or_else(|_| fixture.system_dir()),
        }
    }

    /// True if `path` is the fixture folder or lies inside it.
    pub fn contains(&self, path: &Path) -> bool {
        let Ok(full) = win::fs::full_path(path) else {
            return false;
        };
        let text = normalize_path_text(&full.to_string_lossy());
        text == self.paths.root || is_inside(&text, &self.paths.root)
    }

    /// The Restart Manager answer of demo mode (B-04): files of the browser
    /// folder that counts as running are "in use" by an invented program.
    pub fn processes_using_folder(running_browser: &Path, files: &[PathBuf]) -> Vec<String> {
        let running = normalize_path_text(&running_browser.to_string_lossy());
        let used = files
            .iter()
            .any(|file| is_inside(&normalize_path_text(&file.to_string_lossy()), &running));
        if used {
            vec![String::from("sample-browser.exe")]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::system::System;
    use crate::engine::testutil::{TempDir, TestRegistry, with_control};

    fn fixture(tmp: &TempDir) -> DemoFixture {
        DemoFixture::create(tmp.path(), Utc::now()).expect("demo fixture")
    }

    #[test]
    fn the_fixture_is_created_inside_its_parent_and_removed_completely() {
        let tmp = TempDir::new("demo");
        let mut f = fixture(&tmp);
        let root = f.root().to_path_buf();
        assert!(root.starts_with(tmp.path()));
        assert!(root.join(MARKER_FILE).is_file());
        assert!(f.temp().join("setup-example-0412.log").is_file());
        assert!(f.registry_exists());
        assert!(f.registry_base().starts_with(r"Software\CleanCraftDemo\"));

        assert!(f.remove());
        assert!(!root.exists());
        assert!(!f.registry_exists());
        // A second call is harmless.
        assert!(f.remove());
    }

    #[test]
    fn dropping_the_fixture_removes_it() {
        let tmp = TempDir::new("demo");
        let (root, base) = {
            let f = fixture(&tmp);
            (f.root().to_path_buf(), f.registry_base().to_owned())
        };
        assert!(!root.exists());
        assert_eq!(
            win::registry::key_exists(Hive::CurrentUser, &base, View::Bit64),
            Ok(false)
        );
    }

    /// A private registry parent for the sweep tests, inside the subtree of
    /// a [`TestRegistry`], so that fixtures of other tests that run at the
    /// same time are never looked at. Gone when the value is dropped.
    struct SweepParent {
        _registry: TestRegistry,
        path: String,
    }

    impl SweepParent {
        fn new() -> SweepParent {
            let registry = TestRegistry::new();
            let path = registry.roots().hkcu.full_path("DemoSweep");
            SweepParent {
                _registry: registry,
                path,
            }
        }

        fn key(&self, name: &str, folder: Option<&Path>) {
            let access = win::registry::ACCESS_SCAN | win::registry::ACCESS_SET_VALUE;
            let (key, _) = Key::create(
                Hive::CurrentUser,
                &format!(r"{}\{name}\HKLM\SOFTWARE\Example", self.path),
                View::Bit64,
                access,
            )
            .expect("key");
            key.set_value(
                "Invented",
                win::registry::REG_SZ,
                &win::registry::encode_sz("demo"),
            )
            .expect("value");
            if let Some(folder) = folder {
                let (top, _) = Key::create(
                    Hive::CurrentUser,
                    &format!(r"{}\{name}", self.path),
                    View::Bit64,
                    access,
                )
                .expect("key");
                top.set_value(
                    FOLDER_VALUE,
                    win::registry::REG_SZ,
                    &win::registry::encode_sz(&folder.to_string_lossy()),
                )
                .expect("value");
            }
        }

        fn has(&self, name: &str) -> bool {
            win::registry::key_exists(
                Hive::CurrentUser,
                &format!(r"{}\{name}", self.path),
                View::Bit64,
            )
            .expect("key_exists")
        }
    }

    /// A folder that looks like what a demo ended by force leaves behind.
    fn leftover(parent: &Path, tag: &str) -> PathBuf {
        let root = parent.join(format!("{FOLDER_PREFIX}{tag}"));
        write_file(&root.join(MARKER_FILE), b"demo").expect("marker");
        write_file(&root.join(LOCK_FILE), b"").expect("lock");
        write_file(
            &root.join("Users").join("demo-user").join("notes.txt"),
            b"invented",
        )
        .expect("file");
        root
    }

    #[test]
    fn stale_fixtures_are_removed_and_nothing_else() {
        let tmp = TempDir::new("demo-sweep");
        let parent = plain_parent(tmp.path()).expect("parent");
        let registry = SweepParent::new();
        let (stale_a, stale_b, live, keyless, elsewhere) = (
            "00000000000000a1",
            "00000000000000b2",
            "00000000000000c3",
            "00000000000000d4",
            "00000000000000e5",
        );
        // Two leftovers with their keys, one of an older build whose key
        // names no folder.
        let root_a = leftover(&parent, stale_a);
        registry.key(stale_a, Some(&root_a));
        let root_b = leftover(&parent, stale_b);
        registry.key(stale_b, None);
        // A fixture in use: its lock file is held open.
        let root_live = leftover(&parent, live);
        registry.key(live, Some(&root_live));
        let held = take_lock(&root_live).expect("lock");
        // A key whose folder is gone already.
        registry.key(keyless, None);
        // A fixture in use that was built in another folder.
        let other = TempDir::new("demo-sweep-other");
        let other_parent = plain_parent(other.path()).expect("parent");
        let root_elsewhere = leftover(&other_parent, elsewhere);
        registry.key(elsewhere, Some(&root_elsewhere));
        let held_elsewhere = take_lock(&root_elsewhere).expect("lock");

        // Things that are not fixtures of this program.
        let no_marker = parent.join(format!("{FOLDER_PREFIX}00000000000000f6"));
        write_file(&no_marker.join("keep.txt"), b"keep").expect("file");
        let wrong_tag = parent.join(format!("{FOLDER_PREFIX}notes"));
        write_file(&wrong_tag.join(MARKER_FILE), b"keep").expect("file");
        let long_tag = parent.join(format!("{FOLDER_PREFIX}00000000000000a1-copy"));
        write_file(&long_tag.join(MARKER_FILE), b"keep").expect("file");
        let other_folder = parent.join("something-else");
        write_file(&other_folder.join(MARKER_FILE), b"keep").expect("file");
        let plain_file = parent.join(format!("{FOLDER_PREFIX}00000000000000a7"));
        write_file(&plain_file, b"a file, not a folder").expect("file");
        let nested = other_folder.join(format!("{FOLDER_PREFIX}00000000000000a8"));
        write_file(&nested.join(MARKER_FILE), b"keep").expect("file");
        registry.key("settings", None);
        registry.key("00000000000000a1-copy", None);

        let sweep = remove_stale_in(&parent, &registry.path);
        assert_eq!(
            sweep,
            StaleSweep {
                folders_removed: 2,
                registry_removed: 3,
                in_use: 2,
            }
        );
        assert!(!root_a.exists() && !root_b.exists());
        assert!(!registry.has(stale_a) && !registry.has(stale_b) && !registry.has(keyless));
        // In use: folder and key stay, here and elsewhere.
        assert!(
            root_live
                .join("Users")
                .join("demo-user")
                .join("notes.txt")
                .is_file()
        );
        assert!(registry.has(live));
        assert!(root_elsewhere.is_dir() && registry.has(elsewhere));
        // Everything that is not a fixture is untouched.
        assert!(no_marker.join("keep.txt").is_file());
        assert!(wrong_tag.join(MARKER_FILE).is_file());
        assert!(long_tag.join(MARKER_FILE).is_file());
        assert!(other_folder.join(MARKER_FILE).is_file());
        assert!(plain_file.is_file());
        assert!(nested.join(MARKER_FILE).is_file());
        assert!(registry.has("settings") && registry.has("00000000000000a1-copy"));

        // Once the demos have ended, the next sweep takes the rest. The
        // folder in the other parent is not this sweep's to delete; its key
        // is.
        drop(held);
        drop(held_elsewhere);
        let sweep = remove_stale_in(&parent, &registry.path);
        assert_eq!(
            sweep,
            StaleSweep {
                folders_removed: 1,
                registry_removed: 2,
                in_use: 0,
            }
        );
        assert!(!root_live.exists() && !registry.has(live) && !registry.has(elsewhere));
        assert!(root_elsewhere.is_dir());
        assert!(registry.has("settings"));
        // Nothing left to do.
        assert_eq!(
            remove_stale_in(&parent, &registry.path),
            StaleSweep::default()
        );
    }

    #[test]
    fn a_fixture_holds_its_lock_until_it_is_removed() {
        let tmp = TempDir::new("demo");
        let registry = SweepParent::new();
        let mut f = fixture(&tmp);
        let root = f.root().to_path_buf();
        assert!(is_fixture_folder(&root));
        assert!(in_use(&root));
        // A sweep of its parent folder leaves a fixture in use alone.
        let parent = plain_parent(tmp.path()).expect("parent");
        let sweep = remove_stale_in(&parent, &registry.path);
        assert_eq!(sweep.folders_removed, 0);
        assert_eq!(sweep.in_use, 1);
        assert!(f.temp().join("setup-example-0412.log").is_file());
        assert!(f.registry_exists());
        // Its key names its folder.
        let named = Key::open(
            Hive::CurrentUser,
            f.registry_base(),
            View::Bit64,
            win::registry::ACCESS_SCAN,
        )
        .expect("key")
        .value(FOLDER_VALUE)
        .expect("value")
        .and_then(|value| value.as_string());
        assert_eq!(named.as_deref(), Some(root.to_string_lossy().as_ref()));
        assert!(f.remove());
        assert!(!root.exists());
    }

    #[test]
    fn a_folder_without_the_marker_is_never_deleted() {
        let tmp = TempDir::new("demo");
        let mut f = fixture(&tmp);
        std::fs::remove_file(f.root().join(MARKER_FILE)).expect("remove marker");
        assert!(!f.remove());
        assert!(f.root().is_dir());
        // Put the marker back so the folder can go.
        std::fs::write(f.root().join(MARKER_FILE), b"x").expect("marker");
        assert!(f.remove());
    }

    #[test]
    fn the_demo_system_finds_invented_data_in_every_feature() {
        let tmp = TempDir::new("demo");
        let f = fixture(&tmp);
        let system = System::demo(&f);
        assert!(system.is_demo());
        assert!(!system.elevated);
        assert_eq!(system.account, DEMO_ACCOUNT);
        let settings = SettingsStore::load(&system.data);
        let now = Utc::now();

        let disk = with_control(|c| {
            crate::engine::disk::scan_disk(
                &system.disk_env(&settings.settings, now),
                system.ops(),
                c,
            )
        });
        let temp = disk
            .categories
            .iter()
            .find(|c| c.id == "D-01")
            .expect("D-01");
        assert!(temp.size > 0);
        // The file written "today" is younger than the age limit.
        assert_eq!(temp.items, 9);
        let bin = disk
            .categories
            .iter()
            .find(|c| c.id == "D-11")
            .expect("D-11");
        assert_eq!(bin.size, 148 * 1024 * 1024);

        let browsers = with_control(|c| {
            crate::engine::browser::scan_browsers(&system.browser_env(&settings.settings, now), c)
        });
        assert_eq!(browsers.browsers.len(), 2);
        // The invented browsers carry their plain names, and no folder was
        // added by hand.
        let names: Vec<&str> = browsers.browsers.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, DEMO_BROWSERS);
        assert!(settings.settings.extra_browser_folders.is_empty());
        assert_eq!(
            browsers
                .browsers
                .iter()
                .filter(|b| b.running.is_some())
                .count(),
            1
        );

        let registry =
            with_control(|c| crate::engine::registry::scan_registry(&system.registry_env(), c));
        assert!(registry.entries.len() >= 6, "{:?}", registry.entries);
        assert!(registry.entries.iter().any(|e| e.needs_elevation));

        let shortcuts =
            with_control(|c| crate::engine::shortcuts::scan_shortcuts(&system.shortcut_env(), c));
        assert_eq!(shortcuts.examined, 7);
        assert_eq!(shortcuts.shortcuts.len(), 5);

        let worktree_env = system.worktree_env(&settings.settings, now);
        assert_eq!(worktree_env.search_roots, [f.profile()]);
        assert!(!worktree_env.user_git_config && worktree_env.git_installation_configs.is_empty());
        let found =
            with_control(|c| crate::engine::worktrees::scan_worktrees(&worktree_env, c)).worktrees;
        let free: Vec<String> = found
            .iter()
            .filter(|w| w.removable())
            .map(|w| w.name())
            .collect();
        assert_eq!(
            free,
            ["brave-lamp-1a2b3c", "sample-site", "old-lantern-7a8b9c"],
            "{found:?}"
        );
        assert_eq!(found.len(), 5);
        let removable: Vec<_> = found.iter().filter(|w| w.removable()).cloned().collect();
        let report = with_control(|c| {
            crate::engine::worktrees::remove_worktrees(&worktree_env, &removable, c)
        });
        assert_eq!((report.removed, report.skipped), (3, 0), "{report:?}");

        let programs_env = system.programs_env();
        let programs = crate::engine::programs::list_programs(&programs_env);
        assert_eq!(programs.len(), 7);
        // One is a Windows Installer product: the only uninstaller that
        // may be started while CleanCraft runs with administrator rights.
        let planner = programs
            .iter()
            .find(|p| p.name == "Demo Planner")
            .expect("Demo Planner");
        assert_eq!(
            planner.uninstall,
            crate::engine::programs::UninstallMethod::WindowsInstaller {
                product_code: String::from(DEMO_PRODUCT_CODE)
            }
        );
        // One uninstall command runs through a program loader: its row is
        // disabled with the reason.
        let archiver = programs
            .iter()
            .find(|p| p.name == "Sample Archiver")
            .expect("Sample Archiver");
        assert_eq!(
            crate::engine::programs::plan_uninstall(&programs_env, archiver),
            Err(crate::engine::programs::UninstallError::ScriptHost(
                String::from("rundll32.exe")
            ))
        );

        let shred_env = system.shred_env();
        let items = crate::engine::shredder::inspect(&shred_env, &f.shredder_samples());
        assert!(items.iter().all(|i| i.refusal.is_none()), "{items:?}");

        let stats = StatsStore::load(&system.data).summary(now);
        assert_eq!(stats.all_time.runs, 15);
    }

    #[test]
    fn the_demo_shredder_refuses_everything_outside_the_fixture() {
        let tmp = TempDir::new("demo");
        let f = fixture(&tmp);
        let system = System::demo(&f);
        let outside = tmp.path().join("outside.txt");
        std::fs::write(&outside, b"must survive").expect("write");
        let env = system.shred_env();
        let items = crate::engine::shredder::inspect(&env, std::slice::from_ref(&outside));
        assert_eq!(
            items.first().and_then(|i| i.refusal),
            Some(crate::engine::shredder::Refusal::Protected)
        );
        let report = with_control(|c| {
            crate::engine::shredder::shred(
                &env,
                std::slice::from_ref(&outside),
                crate::engine::shredder::Method::OnePassZeros,
                true,
                c,
            )
        });
        assert_eq!(report.shredded, 0);
        assert_eq!(std::fs::read(&outside).expect("read"), b"must survive");
        assert!(!system.accepts_user_path(&outside));
        assert!(system.accepts_user_path(&f.shredder_samples()[0]));
    }

    #[test]
    fn the_demo_stand_ins_never_touch_windows() {
        let tmp = TempDir::new("demo");
        let f = fixture(&tmp);
        let system = System::demo(&f);
        let ops = system.ops();
        let drive = &system
            .disk_env(&SettingsStore::load(&system.data).settings, Utc::now())
            .fixed_drives[0]
            .clone();
        assert_eq!(ops.recycle_bin_query(drive), Ok((148 * 1024 * 1024, 37)));
        assert_eq!(ops.recycle_bin_empty(drive), Ok(()));
        assert_eq!(ops.recycle_bin_query(drive), Ok((0, 0)));
        assert_eq!(ops.service_running("wuauserv"), Ok(false));
        // The launcher starts nothing and reports a process that ends.
        let process = system
            .launcher()
            .create_process("anything")
            .expect("pretend process");
        assert!(process.is_running());
        // The target test looks at nothing outside the fixture.
        assert_eq!(
            system.paths().attributes(r"C:\Windows"),
            Err(win::ERROR_ACCESS_DENIED)
        );
    }
}
