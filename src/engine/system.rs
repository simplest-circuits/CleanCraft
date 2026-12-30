//! Production wiring: the one place that names the real locations of the PC.
//!
//! Every other engine module takes its folders, registry roots and system
//! questions as parameters. This module fills them in from Windows: known
//! folders (G-10, S-01, S-02, M-30), the elevation state and the account
//! (G-03, G-04), the data folder (F-01), the registry hives (R-05) and the
//! Windows stores and services behind D-11, D-12 and D-20. It holds no
//! rules of its own.
//!
//! The production half is not exercised by the tests, which use fixtures
//! instead. Demo mode ([`System::demo`]) builds the same environments from a
//! [`DemoFixture`]: invented folders, a throw-away registry subtree and
//! in-memory stand-ins for the Windows stores, so that nothing of the real
//! PC is read or changed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use super::browser::BrowserEnv;
use super::common::EngineError;
use super::datafiles::DataDir;
use super::demo::{DEMO_ACCOUNT, DemoFixture, DemoSystem};
use super::disk::{DiskEnv, SystemOps};
use super::fsclean::RootGuard;
use super::programs::{Launcher, MsiSource, ProgramsEnv, RunningProcess};
use super::registry::RegistryEnv;
use super::registry::backup::{RemovalContext, RestorePoints};
use super::registry::roots::RegRoots;
use super::settings::Settings;
use super::shortcuts::{ShortcutEnv, ShortcutRoot};
use super::shredder::{ShredEnv, ShredSystem};
use super::target::{PathEnvironment, SystemPaths};
use super::update::UpdateEnv;
use super::win;
use super::win::msi::MsiProduct;
use super::win::sys::{KnownFolder, known_folder};
use super::worktrees::WorktreeEnv;

/// The roots (`C:\`) of the fixed drives of this PC.
fn fixed_drives() -> Vec<String> {
    let drives = win::fs::logical_drives();
    (0..26u8)
        .filter(|bit| drives & (1u32 << bit) != 0)
        .map(|bit| format!("{}:\\", char::from(b'A' + bit)))
        .filter(|root| win::fs::drive_type(root) == win::fs::DRIVE_FIXED)
        .collect()
}

/// The name of the data folder below `FOLDERID_LocalAppData` (F-01).
pub const DATA_FOLDER_NAME: &str = "CleanCraft";

/// The facts about this PC and this process, read once at start.
pub struct System {
    /// Whether the process token is elevated (G-03).
    pub elevated: bool,
    /// The account whose data is cleaned, for the window header (G-04).
    pub account: String,
    /// CleanCraft's data folder (F-01).
    pub data: DataDir,
    /// The real registry hives.
    pub reg: RegRoots,
    windows: PathBuf,
    system_dir: PathBuf,
    profile: PathBuf,
    program_data: PathBuf,
    local_app_data: PathBuf,
    roaming_app_data: PathBuf,
    program_folders: Vec<PathBuf>,
    program_dir: Option<PathBuf>,
    /// Set in demo mode: the stand-ins for everything outside the fixture.
    demo: Option<Box<DemoSystem>>,
}

fn folder(which: KnownFolder, what: &str) -> Result<PathBuf, EngineError> {
    known_folder(which)
        .map_err(|code| EngineError::windows(format!("finding the {what} folder"), code))
}

fn folders(which: &[KnownFolder]) -> Vec<PathBuf> {
    which.iter().filter_map(|f| known_folder(*f).ok()).collect()
}

impl System {
    /// Reads the facts from Windows. Fails only if one of the folders that
    /// rule G-10 must protect cannot be found; nothing is cleaned then.
    pub fn detect() -> Result<System, EngineError> {
        let local_app_data = folder(KnownFolder::LocalAppData, "local application data")?;
        Ok(System {
            // An unknown elevation state is treated as "not elevated".
            elevated: win::sys::is_elevated().unwrap_or(false),
            account: win::sys::account_name(),
            data: DataDir::new(local_app_data.join(DATA_FOLDER_NAME)),
            reg: RegRoots::system(),
            windows: folder(KnownFolder::Windows, "Windows")?,
            system_dir: folder(KnownFolder::System, "system")?,
            profile: folder(KnownFolder::Profile, "profile")?,
            program_data: folder(KnownFolder::ProgramData, "program data")?,
            roaming_app_data: folder(KnownFolder::RoamingAppData, "roaming application data")?,
            local_app_data,
            program_folders: folders(&[KnownFolder::ProgramFiles, KnownFolder::ProgramFilesX86]),
            program_dir: win::sys::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_path_buf)),
            demo: None,
        })
    }

    /// Demo mode: the same facts, taken from a [`DemoFixture`] instead of
    /// Windows. The account is invented, the process counts as not elevated,
    /// and every environment built from this value stays inside the fixture.
    pub fn demo(fixture: &DemoFixture) -> System {
        System {
            elevated: false,
            account: String::from(DEMO_ACCOUNT),
            data: DataDir::new(fixture.data_dir()),
            reg: fixture.roots(),
            windows: fixture.windows(),
            system_dir: fixture.system_dir(),
            profile: fixture.profile(),
            program_data: fixture.program_data(),
            local_app_data: fixture.local_app_data(),
            roaming_app_data: fixture.roaming_app_data(),
            program_folders: vec![fixture.program_files()],
            program_dir: None,
            demo: Some(Box::new(DemoSystem::new(fixture))),
        }
    }

    /// True in demo mode.
    pub fn is_demo(&self) -> bool {
        self.demo.is_some()
    }

    /// The fixture folder of demo mode.
    pub fn demo_root(&self) -> Option<&Path> {
        self.demo.as_deref().map(|demo| demo.root.as_path())
    }

    /// Demo mode: the invented files the shredder page offers instead of
    /// the file picker of Windows. Empty outside demo mode.
    pub fn demo_shredder_samples(&self) -> Vec<PathBuf> {
        self.demo
            .as_deref()
            .map(|demo| demo.shredder_samples.clone())
            .unwrap_or_default()
    }

    /// The Windows stores and services (D-11, D-12, D-20): the real ones, or
    /// the in-memory ones of demo mode.
    pub fn ops(&self) -> &dyn SystemOps {
        match &self.demo {
            Some(demo) => &demo.ops,
            None => &WindowsOps,
        }
    }

    /// System Restore (R-25).
    pub fn restore_points(&self) -> &dyn RestorePoints {
        match &self.demo {
            Some(demo) => &demo.restore_points,
            None => &WindowsRestorePoints,
        }
    }

    /// What starts uninstallers (P-05). In demo mode nothing is started.
    pub fn launcher(&self) -> &dyn Launcher {
        match &self.demo {
            Some(demo) => &demo.launcher,
            None => &WindowsLauncher,
        }
    }

    /// The file-system questions of the target test (T-01..T-05).
    pub fn paths(&self) -> &dyn PathEnvironment {
        match &self.demo {
            Some(demo) => &demo.paths,
            None => &SystemPaths,
        }
    }

    /// What tells Windows that file associations changed (R-14). Demo mode
    /// changes no real association and tells Windows nothing.
    pub fn association_notifier(&self) -> &'static (dyn Fn() + Sync) {
        if self.is_demo() {
            &nothing_to_notify
        } else {
            &notify_associations_changed
        }
    }

    /// Whether a file or folder the user picked may be used (shredder list,
    /// "Add a browser folder"). Always true in production, where the rules
    /// of each feature decide; in demo mode only paths inside the fixture.
    pub fn accepts_user_path(&self, path: &Path) -> bool {
        match &self.demo {
            Some(demo) => demo.contains(path),
            None => true,
        }
    }

    /// False while CleanCraft runs elevated: a program started by an
    /// elevated process is elevated too, and only `msiexec.exe` may be
    /// (rule 3 of ArtCraft's process rules). The interface then shows the
    /// folder's path instead of the "Open folder" button.
    pub fn can_open_folders(&self) -> bool {
        !self.elevated
    }

    /// The update of this copy (section 19). `None` in demo mode, which
    /// makes no connection.
    pub fn update_env(&self) -> Option<UpdateEnv> {
        if self.is_demo() {
            return None;
        }
        Some(UpdateEnv::new(
            win::sys::current_exe().ok()?,
            self.program_folders.first().map(PathBuf::as_path),
            self.data.root(),
            &self.system_dir,
            self.elevated,
        ))
    }

    /// "Open folder" in the undo centre (U-02): shows `dir` in Windows'
    /// file manager, started by its full path from `FOLDERID_Windows`.
    /// Demo mode starts nothing, and nothing is started while CleanCraft
    /// runs elevated.
    pub fn open_folder(&self, dir: &Path) -> Result<(), EngineError> {
        if self.is_demo() {
            return Err(EngineError::Refused(String::from(
                "Demo mode does not open folders.",
            )));
        }
        if !self.can_open_folders() {
            return Err(EngineError::Refused(String::from(OPEN_FOLDER_ELEVATED)));
        }
        let text = dir.to_string_lossy();
        if text.contains('"') || !dir.is_dir() {
            return Err(EngineError::Refused(String::from(
                "The folder does not exist.",
            )));
        }
        let explorer = self.windows.join("explorer.exe");
        let command_line = format!("\"{}\" \"{text}\"", explorer.to_string_lossy());
        win::process::spawn_command_line(&command_line)
            .map(|_| ())
            .map_err(|code| EngineError::windows("opening the folder", code))
    }

    /// `FOLDERID_System`.
    pub fn system_dir(&self) -> &Path {
        &self.system_dir
    }

    /// Rule G-10 with the real folders that can never be a category root.
    pub fn root_guard(&self) -> RootGuard {
        RootGuard::new([
            &self.windows,
            &self.profile,
            &self.program_data,
            &self.local_app_data,
            &self.roaming_app_data,
        ])
    }

    /// The environment of the disk clean-up (section 3).
    pub fn disk_env(&self, settings: &Settings, now: DateTime<Utc>) -> DiskEnv {
        let mut system_and_program_folders = vec![self.system_dir.clone()];
        system_and_program_folders.extend(self.program_folders.iter().cloned());
        if let Some(demo) = &self.demo {
            let temp = demo.temp.to_string_lossy().into_owned();
            return DiskEnv {
                guard: self.root_guard(),
                elevated: self.elevated,
                now,
                ages: settings.age_days,
                tmp_var: Some(temp.clone()),
                temp_var: Some(temp),
                windows: self.windows.clone(),
                program_data: self.program_data.clone(),
                local_app_data: self.local_app_data.clone(),
                roaming_app_data: self.roaming_app_data.clone(),
                profile: self.profile.clone(),
                system_and_program_folders,
                nuget_http_cache_var: None,
                nuget_scratch_var: None,
                nuget_plugins_cache_var: None,
                reg: self.reg.clone(),
                fixed_drives: vec![demo.drive_root.clone()],
                // No variable and no special folder of the real PC is used.
                expand: Box::new(|text| (!text.contains('%')).then(|| text.to_owned())),
                csidl: Box::new(|_| None),
            };
        }
        DiskEnv {
            guard: self.root_guard(),
            elevated: self.elevated,
            now,
            ages: settings.age_days,
            tmp_var: std::env::var("TMP").ok(),
            temp_var: std::env::var("TEMP").ok(),
            windows: self.windows.clone(),
            program_data: self.program_data.clone(),
            local_app_data: self.local_app_data.clone(),
            roaming_app_data: self.roaming_app_data.clone(),
            profile: self.profile.clone(),
            system_and_program_folders,
            nuget_http_cache_var: std::env::var("NUGET_HTTP_CACHE_PATH").ok(),
            nuget_scratch_var: std::env::var("NUGET_SCRATCH").ok(),
            nuget_plugins_cache_var: std::env::var("NUGET_PLUGINS_CACHE_PATH").ok(),
            reg: self.reg.clone(),
            fixed_drives: fixed_drives(),
            // A reference that Windows could not expand stays in the text
            // between percent signs; such a value is not used.
            expand: Box::new(|text| {
                win::sys::expand_env(text)
                    .ok()
                    .filter(|expanded| expanded.matches('%').count() < 2)
            }),
            csidl: Box::new(|id| win::sys::csidl_path(id).ok()),
        }
    }

    /// The environment of the browser clean-up (section 4).
    pub fn browser_env(&self, settings: &Settings, now: DateTime<Utc>) -> BrowserEnv {
        BrowserEnv {
            chromium_browsers: match &self.demo {
                Some(demo) => demo.browsers.clone(),
                None => super::browser::known_chromium_browsers(&self.local_app_data),
            },
            local_app_data: self.local_app_data.clone(),
            roaming_app_data: self.roaming_app_data.clone(),
            extra_folders: settings
                .extra_browser_folders
                .iter()
                .map(PathBuf::from)
                .collect(),
            keep_sites: settings.keep_sites.clone(),
            guard: self.root_guard(),
            now,
            processes_using: match &self.demo {
                Some(demo) => {
                    let running = demo.running_browser.clone();
                    Box::new(move |files| Ok(DemoSystem::processes_using_folder(&running, files)))
                }
                None => Box::new(win::rstmgr::processes_using),
            },
        }
    }

    /// The environment of the registry feature (section 5).
    pub fn registry_env(&self) -> RegistryEnv<'_> {
        RegistryEnv {
            roots: &self.reg,
            paths: self.paths(),
            elevated: self.elevated,
        }
    }

    /// What a registry removal needs besides the environment (R-08).
    pub fn removal_context(&self, now: DateTime<Utc>) -> RemovalContext<'_> {
        RemovalContext {
            data: &self.data,
            now,
            account: &self.account,
            // `reg.exe` is a program of Windows; demo mode runs the real one
            // on the demo subtree.
            system_dir: match &self.demo {
                Some(demo) => &demo.real_system_dir,
                None => &self.system_dir,
            },
            notify_associations_changed: self.association_notifier(),
        }
    }

    /// The environment of the shortcut feature (section 6): the folders of
    /// S-01 and the excluded sub-trees of S-02. A folder that Windows cannot
    /// resolve is left out.
    pub fn shortcut_env(&self) -> ShortcutEnv<'_> {
        if let Some(demo) = &self.demo {
            return ShortcutEnv {
                roots: demo.shortcut_roots.clone(),
                excluded: Vec::new(),
                paths: &demo.paths,
                elevated: self.elevated,
            };
        }
        let root = |which: KnownFolder, all_users: bool| {
            known_folder(which)
                .ok()
                .map(|path| ShortcutRoot { path, all_users })
        };
        ShortcutEnv {
            roots: [
                root(KnownFolder::Desktop, false),
                root(KnownFolder::PublicDesktop, true),
                root(KnownFolder::StartMenu, false),
                root(KnownFolder::CommonStartMenu, true),
                root(KnownFolder::QuickLaunch, false),
                root(KnownFolder::SendTo, false),
            ]
            .into_iter()
            .flatten()
            .collect(),
            excluded: folders(&[
                KnownFolder::UserPinned,
                KnownFolder::ImplicitAppShortcuts,
                KnownFolder::Recent,
            ]),
            paths: &SystemPaths,
            elevated: self.elevated,
        }
    }

    /// The environment of the worktree clean-up (section 18). The profile is
    /// searched first, then the fixed drives without the folders of Windows,
    /// of the installed programs and of other accounts.
    pub fn worktree_env(&self, settings: &Settings, now: DateTime<Utc>) -> WorktreeEnv {
        let mut excluded = vec![
            self.windows.clone(),
            self.program_data.clone(),
            self.local_app_data.clone(),
            self.roaming_app_data.clone(),
            self.profile.join("AppData"),
        ];
        excluded.extend(self.program_folders.iter().cloned());
        let mut env = WorktreeEnv {
            search_roots: vec![self.profile.clone()],
            excluded,
            codex_home: None,
            git_installation_configs: Vec::new(),
            git_system_config: None,
            user_git_config: false,
            age_days: settings.worktree_age_days,
            now,
        };
        // Demo mode uses no variable, no drive and no Git settings of the
        // real PC.
        if self.is_demo() {
            return env;
        }
        env.excluded.push(self.profile.clone());
        // The folder with the profiles of all accounts.
        env.excluded
            .extend(self.profile.parent().map(Path::to_path_buf));
        env.search_roots
            .extend(fixed_drives().into_iter().map(PathBuf::from));
        env.codex_home = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute());
        // Git for Windows installed for everyone, or for this account only.
        env.git_installation_configs = self
            .program_folders
            .iter()
            .cloned()
            .chain([self.local_app_data.join("Programs")])
            .map(|dir| dir.join(r"Git\etc\gitconfig"))
            .collect();
        env.git_system_config = Some(self.program_data.join(r"Git\config"));
        env.user_git_config = true;
        env
    }

    /// The environment of the program list (section 7).
    pub fn programs_env(&self) -> ProgramsEnv<'_> {
        ProgramsEnv {
            roots: &self.reg,
            paths: self.paths(),
            msi: match &self.demo {
                Some(demo) => &demo.msi,
                None => &WindowsMsi,
            },
            system_dir: &self.system_dir,
            elevated: self.elevated,
        }
    }

    /// The environment of the shredder (section 8) with the protected
    /// locations of M-30.
    pub fn shred_env(&self) -> ShredEnv<'_> {
        let mut protected_trees = vec![self.windows.clone(), self.data.root().to_path_buf()];
        protected_trees.extend(self.program_folders.iter().cloned());
        protected_trees.extend(self.program_dir.iter().cloned());
        let mut protected_roots = vec![
            self.profile.clone(),
            self.program_data.clone(),
            self.local_app_data.clone(),
            self.roaming_app_data.clone(),
        ];
        if let Some(demo) = &self.demo {
            return ShredEnv {
                system: &demo.shred,
                protected_trees,
                protected_roots,
                only_inside: Some(demo.root.clone()),
            };
        }
        protected_roots.extend(folders(&[
            KnownFolder::Desktop,
            KnownFolder::Documents,
            KnownFolder::Downloads,
            KnownFolder::Pictures,
            KnownFolder::Music,
            KnownFolder::Videos,
            KnownFolder::PublicDesktop,
            KnownFolder::StartMenu,
            KnownFolder::CommonStartMenu,
        ]));
        ShredEnv {
            system: &WindowsShredSystem,
            protected_trees,
            protected_roots,
            only_inside: None,
        }
    }
}

/// Lets the command line write to the console it was started from; the
/// program itself is built without a console window.
pub fn attach_parent_console() -> bool {
    win::sys::attach_parent_console()
}

/// `SHChangeNotify(SHCNE_ASSOCCHANGED)`, after a fix or restore in R-14.
pub fn notify_associations_changed() {
    win::shell::notify_association_changed();
}

fn nothing_to_notify() {}

/// Why "Open folder" does nothing while CleanCraft runs elevated.
pub const OPEN_FOLDER_ELEVATED: &str = "CleanCraft is running with administrator rights and then starts no other program. The path of the folder is shown so that you can copy it.";

/// The real Windows stores and services (D-11, D-12, D-20).
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsOps;

impl SystemOps for WindowsOps {
    fn recycle_bin_query(&self, drive_root: &str) -> Result<(u64, u64), u32> {
        win::shell::recycle_bin_query(drive_root)
    }

    fn recycle_bin_empty(&self, drive_root: &str) -> Result<(), u32> {
        win::shell::recycle_bin_empty(drive_root)
    }

    fn inet_cache_entries(&self) -> Result<Vec<(Vec<u16>, u64)>, u32> {
        Ok(win::wininet::UrlCache::load()?
            .entries()?
            .into_iter()
            .map(|entry| (entry.source_name, entry.size))
            .collect())
    }

    fn inet_cache_delete(&self, source_name: &[u16]) -> Result<(), u32> {
        win::wininet::UrlCache::load()?.delete(source_name)
    }

    fn service_running(&self, name: &str) -> Result<bool, u32> {
        match win::service::query_state(name) {
            Ok(state) => Ok(state != win::service::STATE_STOPPED),
            // A service that does not exist is not running.
            Err(win::ERROR_SERVICE_DOES_NOT_EXIST) => Ok(false),
            Err(code) => Err(code),
        }
    }

    fn service_stop(&self, name: &str, timeout: Duration) -> Result<(), u32> {
        match win::service::request_stop(name) {
            Ok(()) | Err(win::ERROR_SERVICE_NOT_ACTIVE) => {}
            Err(code) => return Err(code),
        }
        let deadline = Instant::now() + timeout;
        loop {
            if win::service::query_state(name)? == win::service::STATE_STOPPED {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(win::ERROR_TIMEOUT);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn service_start(&self, name: &str) -> Result<(), u32> {
        match win::service::request_start(name) {
            Ok(()) | Err(win::ERROR_SERVICE_ALREADY_RUNNING) => Ok(()),
            Err(code) => Err(code),
        }
    }
}

/// System Restore, loaded at call time (R-25).
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsRestorePoints;

impl RestorePoints for WindowsRestorePoints {
    fn begin(&self, description: &str) -> Result<i64, u32> {
        win::restore::begin_restore_point(description)
    }

    fn end(&self, sequence_number: i64) -> Result<(), u32> {
        win::restore::end_restore_point(sequence_number)
    }
}

/// Windows Installer (P-01, P-05).
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsMsi;

impl MsiSource for WindowsMsi {
    fn user_products(&self) -> Vec<MsiProduct> {
        win::msi::user_products().unwrap_or_default()
    }

    fn is_known_product(&self, product_code: &str) -> bool {
        win::msi::product_known(product_code)
    }
}

impl RunningProcess for win::process::Process {
    fn is_running(&self) -> bool {
        win::process::Process::is_running(self)
    }
}

/// Starts uninstallers (P-05). Only ever used from the "Uninstall…" button
/// after the user's confirmation. The process gets the rights CleanCraft
/// has; there is no elevated start.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsLauncher;

impl Launcher for WindowsLauncher {
    fn create_process(&self, command_line: &str) -> Result<Box<dyn RunningProcess>, u32> {
        let process = win::process::spawn_command_line(command_line)?;
        Ok(Box::new(process))
    }
}

/// The system generator and the drive questions of the shredder (M-13,
/// M-30, M-31).
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsShredSystem;

impl ShredSystem for WindowsShredSystem {
    fn fill_random(&self, buffer: &mut [u8]) -> Result<(), u32> {
        win::random::fill_random(buffer)
    }

    fn drive_type(&self, root: &str) -> u32 {
        win::fs::drive_type(root)
    }

    fn volume_flags(&self, root: &str) -> Result<u32, u32> {
        win::fs::volume_flags(root)
    }

    fn incurs_seek_penalty(&self, drive_letter: char) -> Result<bool, u32> {
        win::shredio::incurs_seek_penalty(drive_letter)
    }
}
