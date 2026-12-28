//! Disk clean-up (section 3).
//!
//! Implements the category table D-01..D-08, D-11..D-13, D-15..D-18 and the
//! procedures D-13, D-20, D-22 and D-23, on top of the shared file rules
//! G-10..G-22 in [`crate::engine::fsclean`]. D-09 (Delivery Optimization) is
//! not part of version 0.2.0: the engine never starts PowerShell.
//!
//! Nothing in this module names a real location by itself: every folder,
//! environment value and registry root comes in through [`DiskEnv`], and
//! every call that reaches a Windows store (recycle bin, WinINet cache,
//! services) goes through [`SystemOps`]. The production values are built in
//! [`crate::engine::system`].
//!
//! Never touched (D-30..D-33): no rule here names the component store, a
//! previous Windows installation, event logs, the paging or hibernation
//! file, the installer or driver folders, Prefetch or a user document
//! folder, and every rule starts from a named folder.

pub mod volume_caches;
pub mod windows_update;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::common::{Control, ItemOutcome, Progress, Stage, is_inside, normalize_path_text};
use super::fsclean::{
    AgeRule, CleanReport, FileRule, RootGuard, RootRejection, RuleScan, any_file_in_use,
    clean_rule, scan_rule,
};
use super::registry::roots::RegRoots;
use super::settings::AgeDays;
use super::win;
use super::win::registry::View;

/// The two ratings of rule G-06.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Rating {
    /// Pre-selected, part of quick clean.
    Safe,
    /// Listed with size, never pre-selected.
    ReviewFirst,
}

impl Rating {
    /// The badge text.
    pub fn label(self) -> &'static str {
        match self {
            Rating::Safe => "safe",
            Rating::ReviewFirst => "review first",
        }
    }
}

/// The three groups of the disk clean-up page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Group {
    /// "Windows"
    Windows,
    /// "Programs"
    Programs,
    /// "Recycle bin"
    RecycleBin,
}

/// Whether a category can be cleaned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CategoryStatus {
    /// Scanned; may be cleaned.
    Ready,
    /// Needs elevation and the program is not elevated (G-07). Shown greyed
    /// out with the note "needs administrator rights"; not counted in totals.
    NeedsAdministrator,
    /// Every root of the category failed rule G-10.
    LocationNotUsable,
    /// The folder does not exist or the setting is absent; the row is not
    /// shown.
    NotPresent,
    /// Windows did not answer the question (recycle bin, internet cache).
    NotAvailable,
}

impl CategoryStatus {
    /// The note shown in the row, if any.
    pub fn note(self) -> Option<&'static str> {
        match self {
            CategoryStatus::Ready | CategoryStatus::NotPresent => None,
            CategoryStatus::NeedsAdministrator => Some("needs administrator rights"),
            CategoryStatus::LocationNotUsable => Some("location not usable"),
            CategoryStatus::NotAvailable => Some("not available"),
        }
    }
}

/// How a category is cleaned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CategoryKind {
    /// File rules only.
    Files,
    /// File rule wrapped in procedure D-20.
    WindowsUpdate,
    /// File rules, skipped as a whole when a file is in use (D-18).
    Teams,
    /// Procedure D-22.
    RecycleBin,
    /// Procedure D-23.
    InternetCache,
}

/// One rule of a category together with what its scan found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RulePart {
    /// The rule.
    pub rule: FileRule,
    /// True for D-13: the root must also not be the system or a program
    /// folder (OC-34).
    pub strict_guard: bool,
    /// The scan result. The interface may remove items the user unticked.
    pub scan: RuleScan,
}

/// The recycle bin of one fixed drive (D-22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecycleDrive {
    /// Drive root, for example `C:\`.
    pub root: String,
    /// `i64Size`.
    pub size: u64,
    /// `i64NumItems`.
    pub items: u64,
}

/// One row of the disk clean-up page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryScan {
    /// Rule id, for example `D-01`. Used in statistics (ST-01).
    pub id: String,
    /// D-13 only: the handler's registry key name, to tell rows apart. Never
    /// written to statistics.
    pub instance: Option<String>,
    /// Category name for display.
    pub name: String,
    /// Tooltip (D-13 `Description`).
    pub description: Option<String>,
    /// Group heading.
    pub group: Group,
    /// Rating (G-06).
    pub rating: Rating,
    /// "E" in the category table.
    pub needs_elevation: bool,
    /// How it is cleaned.
    pub kind: CategoryKind,
    /// Whether it can be cleaned.
    pub status: CategoryStatus,
    /// Number of items.
    pub items: u64,
    /// Size in bytes (G-22).
    pub size: u64,
    /// The extra sentence for the confirmation dialog, if the table has one.
    pub confirm_note: Option<String>,
    /// File rules and their items.
    pub parts: Vec<RulePart>,
    /// D-11: the drives that have something in their bin. The interface
    /// removes the drives the user unticked before cleaning.
    pub drives: Vec<RecycleDrive>,
}

impl CategoryScan {
    /// True if the row starts ticked: rated safe and ready (section 3).
    pub fn preselected(&self) -> bool {
        self.rating == Rating::Safe && self.status == CategoryStatus::Ready
    }

    fn recount(&mut self) {
        if self.kind == CategoryKind::RecycleBin {
            self.items = self.drives.iter().map(|d| d.items).sum();
            self.size = self.drives.iter().map(|d| d.size).sum();
        } else if self.kind != CategoryKind::InternetCache {
            self.items = self.parts.iter().map(|p| p.scan.items.len() as u64).sum();
            self.size = self.parts.iter().map(|p| p.scan.size).sum();
        }
    }
}

/// The result of scanning for disk clean-up.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct DiskScan {
    /// All rows, in table order. Rows with status `NotPresent` are not meant
    /// to be shown.
    pub categories: Vec<CategoryScan>,
}

impl DiskScan {
    /// Total size of the rows that can be cleaned (G-07: rows that need
    /// administrator rights are not counted).
    pub fn total_size(&self) -> u64 {
        self.categories
            .iter()
            .filter(|c| c.status == CategoryStatus::Ready)
            .map(|c| c.size)
            .sum()
    }
}

/// The Windows stores and services that are not plain folders. The real
/// implementation is [`crate::engine::system::WindowsOps`]; tests use a fake.
pub trait SystemOps {
    /// `SHQueryRecycleBinW`: size and item count of one drive's bin.
    fn recycle_bin_query(&self, drive_root: &str) -> Result<(u64, u64), u32>;
    /// `SHEmptyRecycleBinW` without confirmation, progress or sound.
    fn recycle_bin_empty(&self, drive_root: &str) -> Result<(), u32>;
    /// Content entries of the WinINet cache: source name and size.
    fn inet_cache_entries(&self) -> Result<Vec<(Vec<u16>, u64)>, u32>;
    /// `DeleteUrlCacheEntryW`.
    fn inet_cache_delete(&self, source_name: &[u16]) -> Result<(), u32>;
    /// True if the service is not stopped.
    fn service_running(&self, name: &str) -> Result<bool, u32>;
    /// Stops the service and waits until it is stopped or `timeout` passed.
    fn service_stop(&self, name: &str, timeout: Duration) -> Result<(), u32>;
    /// Starts the service.
    fn service_start(&self, name: &str) -> Result<(), u32>;
}

/// Expands environment references in a text (`ExpandEnvironmentStringsW`).
pub type ExpandFn = dyn Fn(&str) -> Option<String> + Send + Sync;

/// Resolves a `CSIDL` number to a folder.
pub type CsidlFn = dyn Fn(u32) -> Option<PathBuf> + Send + Sync;

/// Everything the disk clean-up needs to know about the PC. Built from the
/// real system in [`crate::engine::system`], from fixtures in tests.
pub struct DiskEnv {
    /// Rule G-10 with the folders that can never be a root.
    pub guard: RootGuard,
    /// Whether the process is elevated (G-03).
    pub elevated: bool,
    /// The current time; the age rule G-14 is evaluated against it.
    pub now: DateTime<Utc>,
    /// Age limits from the settings.
    pub ages: AgeDays,
    /// Value of the environment variable `TMP`, if set (D-01).
    pub tmp_var: Option<String>,
    /// Value of the environment variable `TEMP`, if set (D-01, D-17).
    pub temp_var: Option<String>,
    /// `FOLDERID_Windows`.
    pub windows: PathBuf,
    /// `FOLDERID_ProgramData`.
    pub program_data: PathBuf,
    /// `FOLDERID_LocalAppData`.
    pub local_app_data: PathBuf,
    /// `FOLDERID_RoamingAppData`.
    pub roaming_app_data: PathBuf,
    /// `FOLDERID_Profile`.
    pub profile: PathBuf,
    /// `FOLDERID_System`, `FOLDERID_ProgramFiles`, `FOLDERID_ProgramFilesX86`:
    /// never a D-13 root (OC-34).
    pub system_and_program_folders: Vec<PathBuf>,
    /// `NUGET_HTTP_CACHE_PATH`, if set (D-17).
    pub nuget_http_cache_var: Option<String>,
    /// `NUGET_SCRATCH`, if set (D-17).
    pub nuget_scratch_var: Option<String>,
    /// `NUGET_PLUGINS_CACHE_PATH`, if set (D-17).
    pub nuget_plugins_cache_var: Option<String>,
    /// Registry roots.
    pub reg: RegRoots,
    /// Roots of the fixed drives, for example `C:\` (D-11, D-13).
    pub fixed_drives: Vec<String>,
    /// Expands environment references; `None` if a reference stays
    /// unexpanded.
    pub expand: Box<ExpandFn>,
    /// Resolves a `CSIDL` number to a folder (D-13).
    pub csidl: Box<CsidlFn>,
}

impl DiskEnv {
    fn guard_for(&self, part: &RulePart) -> RootGuard {
        if part.strict_guard {
            self.guard.with_extra(&self.system_and_program_folders)
        } else {
            self.guard.clone()
        }
    }

    /// True for a folder that can hold the user's own files: the profile
    /// folder itself, a folder that contains it, or a folder inside it that
    /// is not below the application-data folders. D-13 never offers a
    /// handler that names such a folder. `folder` must be a full path.
    fn is_personal_location(&self, folder: &Path) -> bool {
        let norm = |p: &Path| normalize_path_text(&p.to_string_lossy());
        let folder = norm(folder);
        let profile = norm(&self.profile);
        let within = |base: &Path| {
            let base = norm(base);
            folder == base || is_inside(&folder, &base)
        };
        is_inside(&profile, &folder)
            || (within(&self.profile)
                && !within(&self.local_app_data)
                && !within(&self.roaming_app_data))
    }

    /// D-01: `TMP`, then `TEMP`; the first that is set.
    fn user_temp(&self) -> Option<PathBuf> {
        [&self.tmp_var, &self.temp_var]
            .into_iter()
            .flatten()
            .find(|v| !v.trim().is_empty())
            .map(PathBuf::from)
    }
}

struct Definition {
    id: &'static str,
    name: &'static str,
    group: Group,
    rating: Rating,
    needs_elevation: bool,
    kind: CategoryKind,
    confirm_note: Option<&'static str>,
}

const DEFINITIONS: [Definition; 15] = [
    Definition {
        id: "D-01",
        name: "Temporary files of the current user",
        group: Group::Windows,
        rating: Rating::Safe,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-02",
        name: "Temporary files of Windows and services",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: true,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-03",
        name: "Archived Windows error reports",
        group: Group::Windows,
        rating: Rating::Safe,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-04",
        name: "Queued Windows error reports",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: true,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-05",
        name: "Crash dumps of programs",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-06",
        name: "Memory dumps of Windows",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: true,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-07",
        name: "Old Windows servicing and update logs",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: true,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-08",
        name: "Windows Update download cache",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: true,
        kind: CategoryKind::WindowsUpdate,
        confirm_note: Some("Windows Update downloads these files again if it still needs them."),
    },
    Definition {
        id: "D-11",
        name: "Recycle bin",
        group: Group::RecycleBin,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::RecycleBin,
        confirm_note: Some(
            "Everything in the recycle bin of the selected drives is deleted for good.",
        ),
    },
    Definition {
        id: "D-12",
        name: "Legacy Windows internet cache",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::InternetCache,
        confirm_note: None,
    },
    // D-13 rows are created per registered handler; see `volume_caches`.
    Definition {
        id: "D-15",
        name: "Cache of pip (Python packages)",
        group: Group::Programs,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-16",
        name: "Cache of npm (Node.js packages)",
        group: Group::Programs,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-17",
        name: "Caches of NuGet (.NET packages)",
        group: Group::Programs,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
    Definition {
        id: "D-18",
        name: "Cache of Microsoft Teams",
        group: Group::Programs,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::Teams,
        confirm_note: Some(
            "Teams starts more slowly next time and its diagnostic logs are deleted.",
        ),
    },
    Definition {
        id: "D-13",
        name: "Clean-up locations registered with Windows",
        group: Group::Windows,
        rating: Rating::ReviewFirst,
        needs_elevation: false,
        kind: CategoryKind::Files,
        confirm_note: None,
    },
];

/// The ids of all categories this version knows, in table order.
pub fn category_ids() -> Vec<&'static str> {
    DEFINITIONS.iter().map(|d| d.id).collect()
}

/// The display name of the category with rule id `id`, for progress lines
/// and result lists that only carry the id.
pub fn category_name(id: &str) -> Option<&'static str> {
    DEFINITIONS.iter().find(|d| d.id == id).map(|d| d.name)
}

/// Every fixed display text of the category table: the names and the notes
/// shown in the confirmation. The interface uses the list to check that
/// each text has a translation.
pub fn category_texts() -> Vec<&'static str> {
    DEFINITIONS
        .iter()
        .flat_map(|d| std::iter::once(d.name).chain(d.confirm_note))
        .collect()
}

const WER_KEY: &str = r"SOFTWARE\Microsoft\Windows\Windows Error Reporting";
const CRASH_CONTROL_KEY: &str = r"System\CurrentControlSet\Control\CrashControl";
const SYSTEM_ENVIRONMENT_KEY: &str =
    r"System\CurrentControlSet\Control\Session Manager\Environment";

fn push_unique(rules: &mut Vec<FileRule>, rule: FileRule) {
    let key = normalize_path_text(&rule.root.to_string_lossy());
    if !rules
        .iter()
        .any(|r| normalize_path_text(&r.root.to_string_lossy()) == key && r.masks == rule.masks)
    {
        rules.push(rule);
    }
}

/// Builds the file rules of one category from the environment (the
/// "location and mask" and "conditions" columns of the table).
fn rules_for(id: &str, env: &DiskEnv) -> Vec<FileRule> {
    let temp_age = AgeRule::OlderThanDays(env.ages.temp);
    let report_age = AgeRule::OlderThanDays(env.ages.reports_logs);
    let dump_age = AgeRule::OlderThanDays(env.ages.dumps);
    let wer = env
        .program_data
        .join("Microsoft")
        .join("Windows")
        .join("WER");
    let mut rules = Vec::new();
    match id {
        "D-01" => {
            if let Some(temp) = env.user_temp() {
                rules.push(FileRule::all_files_recursive(temp, temp_age));
            }
        }
        "D-02" => {
            for name in ["TEMP", "TMP"] {
                if let Some(folder) = env
                    .reg
                    .hklm
                    .read_text(SYSTEM_ENVIRONMENT_KEY, name, View::Bit64)
                    .and_then(|raw| (env.expand)(&raw))
                {
                    push_unique(&mut rules, FileRule::all_files_recursive(folder, temp_age));
                }
            }
            push_unique(
                &mut rules,
                FileRule::all_files_recursive(env.windows.join("SystemTemp"), temp_age),
            );
        }
        "D-03" => {
            rules.push(FileRule::whole_subfolders(
                wer.join("ReportArchive"),
                false,
                report_age,
            ));
        }
        "D-04" => {
            rules.push(FileRule::whole_subfolders(
                wer.join("ReportQueue"),
                true,
                report_age,
            ));
            rules.push(FileRule::all_files_recursive(wer.join("Temp"), report_age));
        }
        "D-05" => {
            let local_dumps = format!(r"{WER_KEY}\LocalDumps");
            let global = env
                .reg
                .hklm
                .read_text(&local_dumps, "DumpFolder", View::Bit64);
            match &global {
                Some(raw) => {
                    if let Some(folder) = (env.expand)(raw) {
                        push_unique(
                            &mut rules,
                            FileRule::masked(folder, &["*.dmp"], false, dump_age),
                        );
                    }
                }
                None => push_unique(
                    &mut rules,
                    FileRule::masked(
                        env.local_app_data.join("CrashDumps"),
                        &["*.dmp"],
                        false,
                        dump_age,
                    ),
                ),
            }
            if let Ok(key) = env.reg.hklm.open_read(&local_dumps, View::Bit64) {
                for app in key.subkey_names().unwrap_or_default() {
                    if let Some(folder) = env
                        .reg
                        .hklm
                        .read_text(&format!(r"{local_dumps}\{app}"), "DumpFolder", View::Bit64)
                        .and_then(|raw| (env.expand)(&raw))
                    {
                        push_unique(
                            &mut rules,
                            FileRule::masked(folder, &["*.dmp"], false, dump_age),
                        );
                    }
                }
            }
        }
        "D-06" => {
            // (a) the file named by DumpFile
            let dump_file = match env
                .reg
                .hklm
                .read_text(CRASH_CONTROL_KEY, "DumpFile", View::Bit64)
            {
                Some(raw) => (env.expand)(&raw).map(PathBuf::from),
                None => Some(env.windows.join("Memory.dmp")),
            };
            if let Some(file) = dump_file {
                rules.push(FileRule::single_file(file, &["*.dmp"], dump_age));
            }
            // (b) the folder named by MinidumpDir
            let minidump =
                match env
                    .reg
                    .hklm
                    .read_text(CRASH_CONTROL_KEY, "MinidumpDir", View::Bit64)
                {
                    Some(raw) => (env.expand)(&raw).map(PathBuf::from),
                    None => Some(env.windows.join("Minidump")),
                };
            if let Some(folder) = minidump {
                rules.push(FileRule::masked(folder, &["*.dmp"], false, dump_age));
            }
            // (c) live kernel reports, only at the default location
            let redirected = [
                format!(r"{CRASH_CONTROL_KEY}\LiveKernelReports"),
                format!(r"{WER_KEY}\LiveKernelReports"),
            ]
            .iter()
            .any(|key| {
                env.reg
                    .hklm
                    .read_value(key, "LiveKernelReportsPath", View::Bit64)
                    .is_some()
            });
            if !redirected {
                rules.push(FileRule::masked(
                    env.windows.join("LiveKernelReports"),
                    &["*.dmp"],
                    true,
                    dump_age,
                ));
            }
        }
        "D-07" => {
            let logs = env.windows.join("Logs");
            let mut cbs = FileRule::masked(logs.join("CBS"), &[], false, report_age);
            cbs.exclude_names = vec![String::from("CBS.log")];
            rules.push(cbs);
            rules.push(FileRule::masked(
                logs.join("WindowsUpdate"),
                &["*.etl"],
                false,
                report_age,
            ));
            rules.push(FileRule::masked(
                env.program_data.join("USOShared").join("Logs"),
                &["*.etl"],
                false,
                report_age,
            ));
        }
        "D-08" => {
            rules.push(FileRule::all_files_recursive(
                env.windows.join("SoftwareDistribution").join("Download"),
                AgeRule::None,
            ));
        }
        "D-15" => {
            rules.push(FileRule::all_files_recursive(
                env.local_app_data.join("pip").join("Cache"),
                AgeRule::None,
            ));
        }
        "D-16" => {
            rules.push(FileRule::all_files_recursive(
                env.local_app_data.join("npm-cache").join("_cacache"),
                AgeRule::None,
            ));
        }
        "D-17" => {
            let nuget = env.local_app_data.join("NuGet");
            let set = |v: &Option<String>| v.as_ref().filter(|s| !s.trim().is_empty()).cloned();
            let http = set(&env.nuget_http_cache_var)
                .map(PathBuf::from)
                .unwrap_or_else(|| nuget.join("v3-cache"));
            push_unique(
                &mut rules,
                FileRule::all_files_recursive(http, AgeRule::None),
            );
            let scratch = set(&env.nuget_scratch_var)
                .map(PathBuf::from)
                .or_else(|| set(&env.temp_var).map(|t| PathBuf::from(t).join("NuGetScratch")));
            if let Some(scratch) = scratch {
                push_unique(
                    &mut rules,
                    FileRule::all_files_recursive(scratch, AgeRule::None),
                );
            }
            let plugins = set(&env.nuget_plugins_cache_var)
                .map(PathBuf::from)
                .unwrap_or_else(|| nuget.join("plugins-cache"));
            push_unique(
                &mut rules,
                FileRule::all_files_recursive(plugins, AgeRule::None),
            );
        }
        "D-18" => {
            rules.push(FileRule::all_files_recursive(
                env.profile
                    .join("appdata")
                    .join("local")
                    .join("Packages")
                    .join("MSTeams_8wekyb3d8bbwe")
                    .join("LocalCache")
                    .join("Microsoft")
                    .join("MSTeams"),
                AgeRule::None,
            ));
            rules.push(FileRule::all_files_recursive(
                env.roaming_app_data.join("Microsoft").join("Teams"),
                AgeRule::None,
            ));
        }
        _ => {}
    }
    rules
}

fn empty_row(def: &Definition, status: CategoryStatus) -> CategoryScan {
    CategoryScan {
        id: def.id.to_owned(),
        instance: None,
        name: def.name.to_owned(),
        description: None,
        group: def.group,
        rating: def.rating,
        needs_elevation: def.needs_elevation,
        kind: def.kind,
        status,
        items: 0,
        size: 0,
        confirm_note: def.confirm_note.map(str::to_owned),
        parts: Vec::new(),
        drives: Vec::new(),
    }
}

/// Scans a list of file rules into a row and derives the row's status.
fn scan_rules(
    mut row: CategoryScan,
    rules: Vec<FileRule>,
    strict_guard: bool,
    env: &DiskEnv,
    control: &mut Control<'_>,
) -> CategoryScan {
    let guard = if strict_guard {
        env.guard.with_extra(&env.system_and_program_folders)
    } else {
        env.guard.clone()
    };
    let mut denied = false;
    let mut unusable = false;
    for rule in rules {
        if control.cancelled() {
            break;
        }
        match scan_rule(&rule, &guard, env.now, &row.id, control) {
            Ok(scan) => row.parts.push(RulePart {
                rule,
                strict_guard,
                scan,
            }),
            Err(RootRejection::Missing) => {}
            Err(RootRejection::Unreadable(win::ERROR_ACCESS_DENIED)) if !env.elevated => {
                denied = true;
            }
            Err(_) => unusable = true,
        }
    }
    row.status = if !row.parts.is_empty() {
        CategoryStatus::Ready
    } else if denied {
        CategoryStatus::NeedsAdministrator
    } else if unusable {
        CategoryStatus::LocationNotUsable
    } else {
        CategoryStatus::NotPresent
    };
    row.recount();
    row
}

fn scan_definition(
    def: &Definition,
    env: &DiskEnv,
    ops: &dyn SystemOps,
    control: &mut Control<'_>,
) -> Vec<CategoryScan> {
    control.report(&Progress::items(Stage::Scanning, def.id, 0, None));
    // G-07: a category that needs elevation is not scanned without it.
    if def.needs_elevation && !env.elevated {
        return vec![empty_row(def, CategoryStatus::NeedsAdministrator)];
    }
    match (def.id, def.kind) {
        ("D-13", _) => volume_caches::read_handlers(env)
            .into_iter()
            .map(|handler| {
                let mut row = empty_row(def, CategoryStatus::NotPresent);
                row.instance = Some(handler.key_name);
                row.name = handler.title;
                row.description = handler.description;
                scan_rules(row, handler.rules, true, env, control)
            })
            .filter(|row| row.status != CategoryStatus::NotPresent)
            .collect(),
        (_, CategoryKind::RecycleBin) => {
            let mut row = empty_row(def, CategoryStatus::Ready);
            let mut failed = false;
            for root in &env.fixed_drives {
                match ops.recycle_bin_query(root) {
                    // Drives with zero items are not listed (D-22).
                    Ok((size, items)) if items > 0 => row.drives.push(RecycleDrive {
                        root: root.clone(),
                        size,
                        items,
                    }),
                    Ok(_) => {}
                    Err(_) => failed = true,
                }
            }
            if row.drives.is_empty() && failed {
                row.status = CategoryStatus::NotAvailable;
            }
            row.recount();
            vec![row]
        }
        (_, CategoryKind::InternetCache) => {
            let mut row = empty_row(def, CategoryStatus::Ready);
            match ops.inet_cache_entries() {
                Ok(entries) => {
                    row.items = entries.len() as u64;
                    row.size = entries.iter().map(|(_, size)| *size).sum();
                }
                Err(_) => row.status = CategoryStatus::NotAvailable,
            }
            vec![row]
        }
        _ => {
            let rules = rules_for(def.id, env);
            vec![scan_rules(
                empty_row(def, CategoryStatus::NotPresent),
                rules,
                false,
                env,
                control,
            )]
        }
    }
}

/// D-13: "files already counted by another category in the same scan are not
/// counted twice (compare by full path)".
fn drop_duplicates_from_registered(categories: &mut [CategoryScan]) {
    let mut seen: HashSet<String> = categories
        .iter()
        .filter(|c| c.id != "D-13")
        .flat_map(|c| c.parts.iter())
        .flat_map(|p| p.scan.items.iter())
        .map(|i| normalize_path_text(&i.path.to_string_lossy()))
        .collect();
    for cat in categories.iter_mut().filter(|c| c.id == "D-13") {
        for part in &mut cat.parts {
            part.scan
                .items
                .retain(|i| seen.insert(normalize_path_text(&i.path.to_string_lossy())));
            part.scan.size = part.scan.items.iter().map(|i| i.size).sum();
            part.scan.files = part.scan.items.iter().map(|i| i.files).sum();
        }
        cat.recount();
    }
}

/// Scans the categories with the given ids (G-02: reads only). Ids that this
/// version does not know are ignored.
pub fn scan_categories(
    ids: &[&str],
    env: &DiskEnv,
    ops: &dyn SystemOps,
    control: &mut Control<'_>,
) -> DiskScan {
    let mut categories = Vec::new();
    for def in DEFINITIONS.iter().filter(|d| ids.contains(&d.id)) {
        if control.cancelled() {
            break;
        }
        categories.extend(scan_definition(def, env, ops, control));
    }
    drop_duplicates_from_registered(&mut categories);
    DiskScan { categories }
}

/// Scans every disk clean-up category.
pub fn scan_disk(env: &DiskEnv, ops: &dyn SystemOps, control: &mut Control<'_>) -> DiskScan {
    scan_categories(&category_ids(), env, ops, control)
}

/// The result of cleaning one row (G-20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryClean {
    /// Rule id, for statistics.
    pub id: String,
    /// D-13: the handler key name.
    pub instance: Option<String>,
    /// Category name for display.
    pub name: String,
    /// Per-item results and totals.
    pub report: CleanReport,
    /// Why the whole category was skipped or cut short, for display.
    pub note: Option<String>,
}

fn skip_all(row: &CategoryScan, outcome: ItemOutcome) -> CleanReport {
    let mut report = CleanReport::default();
    for part in &row.parts {
        for item in &part.scan.items {
            report.push(item.path.to_string_lossy().into_owned(), item.size, outcome);
        }
    }
    report
}

fn clean_parts(row: &CategoryScan, env: &DiskEnv, control: &mut Control<'_>) -> CleanReport {
    let mut report = CleanReport::default();
    for part in &row.parts {
        if control.cancelled() {
            report.cancelled = true;
            break;
        }
        report.merge(clean_rule(
            &part.rule,
            &env.guard_for(part),
            &part.scan.items,
            env.now,
            &row.id,
            control,
        ));
    }
    report
}

/// Removes what a scanned row holds (the user started this step, G-02).
/// Every item gets one result; a failure never stops the run (G-20).
pub fn clean_category(
    row: &CategoryScan,
    env: &DiskEnv,
    ops: &dyn SystemOps,
    control: &mut Control<'_>,
) -> CategoryClean {
    let mut out = CategoryClean {
        id: row.id.clone(),
        instance: row.instance.clone(),
        name: row.name.clone(),
        report: CleanReport::default(),
        note: None,
    };
    if row.status != CategoryStatus::Ready {
        out.note = row.status.note().map(str::to_owned);
        return out;
    }
    if row.needs_elevation && !env.elevated {
        out.note = CategoryStatus::NeedsAdministrator.note().map(str::to_owned);
        return out;
    }
    control.report(&Progress::items(
        Stage::Cleaning,
        &row.id,
        0,
        Some(row.items),
    ));
    match row.kind {
        CategoryKind::Files => out.report = clean_parts(row, env, control),
        CategoryKind::Teams => {
            // D-18: the vendor requires Teams to be quit first.
            if row.parts.iter().any(|p| any_file_in_use(&p.rule.root)) {
                out.report = skip_all(row, ItemOutcome::SkippedInUse);
                out.note = Some(String::from(
                    "Skipped: Microsoft Teams is running. Quit Teams and scan again.",
                ));
            } else {
                out.report = clean_parts(row, env, control);
            }
        }
        CategoryKind::WindowsUpdate => {
            let (report, note) =
                windows_update::run(ops, control, |control| clean_parts(row, env, control));
            out.report = report.unwrap_or_else(|| skip_all(row, ItemOutcome::SkippedInUse));
            out.note = note;
        }
        CategoryKind::RecycleBin => {
            for drive in &row.drives {
                if control.cancelled() {
                    out.report.cancelled = true;
                    break;
                }
                let outcome = match ops.recycle_bin_empty(&drive.root) {
                    Ok(()) => ItemOutcome::Removed,
                    Err(code) => ItemOutcome::Failed(code),
                };
                out.report.push(drive.root.clone(), drive.size, outcome);
            }
        }
        CategoryKind::InternetCache => match ops.inet_cache_entries() {
            Ok(entries) => {
                for (name, size) in entries {
                    if control.cancelled() {
                        out.report.cancelled = true;
                        break;
                    }
                    let outcome = match ops.inet_cache_delete(&name) {
                        Ok(()) => ItemOutcome::Removed,
                        // D-23: access denied means the entry is in use.
                        Err(win::ERROR_ACCESS_DENIED) => ItemOutcome::SkippedInUse,
                        Err(win::ERROR_FILE_NOT_FOUND) => ItemOutcome::SkippedChanged,
                        Err(code) => ItemOutcome::Failed(code),
                    };
                    out.report
                        .push(String::from_utf16_lossy(&name), size, outcome);
                }
            }
            Err(code) => {
                out.note = Some(format!(
                    "The internet cache could not be read (Windows error {code})."
                ));
            }
        },
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::testutil::{TempDir, TestRegistry, age, with_control, write_file};
    use std::cell::RefCell;

    /// Records what the engine asks of the Windows stores.
    #[derive(Default)]
    pub struct FakeOps {
        pub bins: Vec<(String, u64, u64)>,
        pub bin_fail: Option<u32>,
        pub cache: RefCell<Vec<(Vec<u16>, u64)>>,
        pub cache_in_use: Vec<Vec<u16>>,
        pub running: RefCell<Vec<String>>,
        pub stop_fails: Vec<(String, u32)>,
        pub calls: RefCell<Vec<String>>,
    }

    impl SystemOps for FakeOps {
        fn recycle_bin_query(&self, root: &str) -> Result<(u64, u64), u32> {
            Ok(self
                .bins
                .iter()
                .find(|b| b.0 == root)
                .map(|b| (b.1, b.2))
                .unwrap_or((0, 0)))
        }
        fn recycle_bin_empty(&self, root: &str) -> Result<(), u32> {
            self.calls.borrow_mut().push(format!("empty {root}"));
            match self.bin_fail {
                Some(code) => Err(code),
                None => Ok(()),
            }
        }
        fn inet_cache_entries(&self) -> Result<Vec<(Vec<u16>, u64)>, u32> {
            Ok(self.cache.borrow().clone())
        }
        fn inet_cache_delete(&self, name: &[u16]) -> Result<(), u32> {
            if self.cache_in_use.iter().any(|n| n == name) {
                return Err(5);
            }
            self.cache.borrow_mut().retain(|(n, _)| n != name);
            Ok(())
        }
        fn service_running(&self, name: &str) -> Result<bool, u32> {
            Ok(self.running.borrow().iter().any(|n| n == name))
        }
        fn service_stop(&self, name: &str, _timeout: Duration) -> Result<(), u32> {
            self.calls.borrow_mut().push(format!("stop {name}"));
            if let Some((_, code)) = self.stop_fails.iter().find(|(n, _)| n == name) {
                return Err(*code);
            }
            self.running.borrow_mut().retain(|n| n != name);
            Ok(())
        }
        fn service_start(&self, name: &str) -> Result<(), u32> {
            self.calls.borrow_mut().push(format!("start {name}"));
            self.running.borrow_mut().push(name.to_owned());
            Ok(())
        }
    }

    /// A complete fake PC below a temporary folder.
    pub struct Fixture {
        pub tmp: TempDir,
        pub registry: TestRegistry,
        pub env: DiskEnv,
    }

    pub fn fixture() -> Fixture {
        let tmp = TempDir::new("disk");
        let registry = TestRegistry::new();
        let root = tmp.path().to_path_buf();
        let windows = root.join("Windows");
        let program_data = root.join("ProgramData");
        let profile = root.join("Users").join("tester");
        let local = profile.join("AppData").join("Local");
        let roaming = profile.join("AppData").join("Roaming");
        for d in [&windows, &program_data, &local, &roaming] {
            std::fs::create_dir_all(d).expect("dirs");
        }
        let system = windows.join("System32");
        let program_files = root.join("Program Files");
        std::fs::create_dir_all(&system).expect("dirs");
        std::fs::create_dir_all(&program_files).expect("dirs");
        let vars = vec![
            (
                String::from("%SystemRoot%"),
                windows.to_string_lossy().into_owned(),
            ),
            (
                String::from("%LOCALAPPDATA%"),
                local.to_string_lossy().into_owned(),
            ),
        ];
        let env = DiskEnv {
            guard: RootGuard::new([&windows, &profile, &program_data, &local, &roaming]),
            elevated: true,
            now: Utc::now(),
            ages: AgeDays::default(),
            tmp_var: Some(local.join("Temp").to_string_lossy().into_owned()),
            temp_var: Some(local.join("Temp2").to_string_lossy().into_owned()),
            windows,
            program_data,
            local_app_data: local,
            roaming_app_data: roaming,
            profile,
            system_and_program_folders: vec![system, program_files],
            nuget_http_cache_var: None,
            nuget_scratch_var: None,
            nuget_plugins_cache_var: None,
            reg: registry.roots(),
            fixed_drives: vec![String::from("C:\\"), String::from("D:\\")],
            expand: Box::new(move |text| {
                let mut out = text.to_owned();
                for (k, v) in &vars {
                    out = out.replace(k, v);
                }
                (!out.contains('%')).then_some(out)
            }),
            csidl: Box::new(|_| None),
        };
        Fixture { tmp, registry, env }
    }

    fn row<'a>(scan: &'a DiskScan, id: &str) -> &'a CategoryScan {
        scan.categories
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("row {id}"))
    }

    fn scan_ids(f: &Fixture, ops: &FakeOps, ids: &[&str]) -> DiskScan {
        with_control(|c| scan_categories(ids, &f.env, ops, c))
    }

    #[test]
    fn d01_uses_tmp_before_temp_and_the_age_setting() {
        let mut f = fixture();
        let tmp_dir = f.env.local_app_data.join("Temp");
        let temp_dir = f.env.local_app_data.join("Temp2");
        let now = f.env.now;
        for dir in [&tmp_dir, &temp_dir] {
            write_file(&dir.join("old.tmp"), b"12345");
            write_file(&dir.join("new.tmp"), b"1");
            age(&dir.join("old.tmp"), now, 10);
        }
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-01"]);
        let d01 = row(&scan, "D-01");
        assert_eq!(d01.status, CategoryStatus::Ready);
        assert_eq!(d01.rating, Rating::Safe);
        assert!(d01.preselected());
        assert_eq!(d01.items, 1);
        assert_eq!(d01.size, 5);
        assert_eq!(d01.parts[0].rule.root, tmp_dir);

        // A longer age limit from the settings finds nothing.
        f.env.ages.temp = 30;
        assert_eq!(row(&scan_ids(&f, &ops, &["D-01"]), "D-01").items, 0);
        f.env.ages.temp = 7;

        // TMP not set: TEMP is used.
        f.env.tmp_var = None;
        let scan = scan_ids(&f, &ops, &["D-01"]);
        assert_eq!(row(&scan, "D-01").parts[0].rule.root, temp_dir);

        // Neither set: not offered.
        f.env.temp_var = None;
        assert_eq!(
            row(&scan_ids(&f, &ops, &["D-01"]), "D-01").status,
            CategoryStatus::NotPresent
        );

        // A variable that points at the profile is "location not usable".
        f.env.tmp_var = Some(f.env.profile.to_string_lossy().into_owned());
        assert_eq!(
            row(&scan_ids(&f, &ops, &["D-01"]), "D-01").status,
            CategoryStatus::LocationNotUsable
        );
    }

    #[test]
    fn g07_categories_that_need_elevation_are_not_scanned_without_it() {
        let mut f = fixture();
        let now = f.env.now;
        let file = f.env.windows.join("SystemTemp").join("old.tmp");
        write_file(&file, b"123");
        age(&file, now, 20);
        let ops = FakeOps::default();
        f.env.elevated = false;
        let scan = scan_ids(&f, &ops, &["D-02"]);
        let d02 = row(&scan, "D-02");
        assert_eq!(d02.status, CategoryStatus::NeedsAdministrator);
        assert_eq!(d02.status.note(), Some("needs administrator rights"));
        assert_eq!((d02.items, d02.size), (0, 0));
        assert_eq!(scan.total_size(), 0);
        let cleaned = with_control(|c| clean_category(d02, &f.env, &ops, c));
        assert_eq!(cleaned.report.removed, 0);
        assert!(file.exists());

        f.env.elevated = true;
        let scan = scan_ids(&f, &ops, &["D-02"]);
        let d02 = row(&scan, "D-02");
        assert_eq!(d02.status, CategoryStatus::Ready);
        assert_eq!(d02.items, 1);
        assert!(!d02.preselected(), "review first is never pre-selected");
        // A ready row scanned while elevated is refused when no longer elevated.
        f.env.elevated = false;
        let cleaned = with_control(|c| clean_category(d02, &f.env, &ops, c));
        assert_eq!(cleaned.report.removed, 0);
        assert!(file.exists());
    }

    #[test]
    fn d02_reads_the_system_environment_key() {
        let f = fixture();
        let now = f.env.now;
        let service_temp = f.tmp.path().join("ServiceTemp");
        write_file(&service_temp.join("svc.tmp"), b"1234");
        age(&service_temp.join("svc.tmp"), now, 20);
        f.registry.set_sz(
            &f.env.reg.hklm,
            SYSTEM_ENVIRONMENT_KEY,
            "TEMP",
            &service_temp.to_string_lossy(),
        );
        // TMP names the same folder: scanned once.
        f.registry.set_sz(
            &f.env.reg.hklm,
            SYSTEM_ENVIRONMENT_KEY,
            "TMP",
            &service_temp.to_string_lossy().to_uppercase(),
        );
        let scan = scan_ids(&f, &FakeOps::default(), &["D-02"]);
        let d02 = row(&scan, "D-02");
        assert_eq!(d02.parts.len(), 1);
        assert_eq!(d02.size, 4);
    }

    #[test]
    fn d03_and_d04_error_reports() {
        let f = fixture();
        let now = f.env.now;
        let wer = f
            .env
            .program_data
            .join("Microsoft")
            .join("Windows")
            .join("WER");
        for (store, days) in [("ReportArchive", 40), ("ReportQueue", 40)] {
            let report = wer.join(store).join("AppCrash_1");
            write_file(&report.join("Report.wer"), b"0123456789");
            age(&report.join("Report.wer"), now, days);
            age(&report, now, days);
            let recent = wer.join(store).join("AppCrash_2");
            write_file(&recent.join("Report.wer"), b"0123456789");
        }
        write_file(&wer.join("Temp").join("old.tmp"), b"123");
        age(&wer.join("Temp").join("old.tmp"), now, 40);
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-03", "D-04"]);
        let d03 = row(&scan, "D-03");
        assert_eq!((d03.items, d03.size), (1, 10));
        assert_eq!(d03.rating, Rating::Safe);
        let d04 = row(&scan, "D-04");
        assert_eq!((d04.items, d04.size), (2, 13));
        assert!(d04.needs_elevation);
        let cleaned = with_control(|c| clean_category(d03, &f.env, &ops, c));
        assert_eq!(cleaned.report.bytes_freed, 10);
        assert!(!wer.join("ReportArchive").join("AppCrash_1").exists());
        assert!(wer.join("ReportArchive").join("AppCrash_2").exists());
        assert!(wer.join("ReportQueue").join("AppCrash_1").exists());
    }

    #[test]
    fn d05_dump_folders_from_the_registry_or_the_default() {
        let f = fixture();
        let now = f.env.now;
        let default_dir = f.env.local_app_data.join("CrashDumps");
        let app_dir = f.tmp.path().join("AppDumps");
        for dir in [&default_dir, &app_dir] {
            write_file(&dir.join("app.exe.1.dmp"), b"12345678");
            write_file(&dir.join("notes.txt"), b"1");
            write_file(&dir.join("sub").join("deep.dmp"), b"1");
            for name in ["app.exe.1.dmp", "notes.txt"] {
                age(&dir.join(name), now, 10);
            }
            age(&dir.join("sub").join("deep.dmp"), now, 10);
        }
        let local_dumps = format!(r"{WER_KEY}\LocalDumps");
        f.registry.set_sz(
            &f.env.reg.hklm,
            &format!(r"{local_dumps}\app.exe"),
            "DumpFolder",
            &app_dir.to_string_lossy(),
        );
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-05"]);
        let d05 = row(&scan, "D-05");
        // Default folder (no global value) plus the per-application folder;
        // only *.dmp, not recursive.
        assert_eq!(d05.parts.len(), 2);
        assert_eq!((d05.items, d05.size), (2, 16));

        // A global value replaces the default folder.
        f.registry.set_sz(
            &f.env.reg.hklm,
            &local_dumps,
            "DumpFolder",
            r"%SystemRoot%\GlobalDumps",
        );
        let scan = scan_ids(&f, &ops, &["D-05"]);
        let roots: Vec<_> = row(&scan, "D-05")
            .parts
            .iter()
            .map(|p| p.rule.root.clone())
            .collect();
        assert_eq!(roots, vec![app_dir]);

        // An unexpandable value is ignored.
        f.registry
            .set_sz(&f.env.reg.hklm, &local_dumps, "DumpFolder", r"%NOPE%\Dumps");
        assert_eq!(row(&scan_ids(&f, &ops, &["D-05"]), "D-05").parts.len(), 1);
    }

    #[test]
    fn d06_memory_dumps_and_the_live_report_redirect() {
        let f = fixture();
        let now = f.env.now;
        let memory = f.env.windows.join("Memory.dmp");
        let mini = f.env.windows.join("Minidump").join("010126-1.dmp");
        let live = f
            .env
            .windows
            .join("LiveKernelReports")
            .join("WATCHDOG")
            .join("w.dmp");
        let live_other = f.env.windows.join("LiveKernelReports").join("readme.txt");
        for file in [&memory, &mini, &live, &live_other] {
            write_file(file, b"1234");
            age(file, now, 30);
        }
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-06"]);
        let d06 = row(&scan, "D-06");
        assert_eq!((d06.items, d06.size), (3, 12));
        // The Windows folder itself is never enumerated for the single file.
        assert!(d06.parts.iter().all(|p| p.rule.root != f.env.windows));

        // A redirect value switches rule (c) off.
        f.registry.set_sz(
            &f.env.reg.hklm,
            &format!(r"{CRASH_CONTROL_KEY}\LiveKernelReports"),
            "LiveKernelReportsPath",
            r"\??\D:\Live",
        );
        // DumpFile pointing at something that is not a dump gives nothing.
        let not_a_dump = f.env.windows.join("System32").join("kernel.exe");
        write_file(&not_a_dump, b"12");
        age(&not_a_dump, now, 30);
        f.registry.set_sz(
            &f.env.reg.hklm,
            CRASH_CONTROL_KEY,
            "DumpFile",
            r"%SystemRoot%\System32\kernel.exe",
        );
        let scan = scan_ids(&f, &ops, &["D-06"]);
        let d06 = row(&scan, "D-06");
        assert_eq!(d06.items, 1);
        let cleaned = with_control(|c| clean_category(d06, &f.env, &ops, c));
        assert_eq!(cleaned.report.removed, 1);
        assert!(!mini.exists());
        assert!(memory.exists() && live.exists() && not_a_dump.exists());
    }

    #[test]
    fn d07_logs_keep_the_active_cbs_log() {
        let f = fixture();
        let now = f.env.now;
        let cbs = f.env.windows.join("Logs").join("CBS");
        let wu = f.env.windows.join("Logs").join("WindowsUpdate");
        let uso = f.env.program_data.join("USOShared").join("Logs");
        let files = [
            cbs.join("CBS.log"),
            cbs.join("CbsPersist_20260101.cab"),
            wu.join("WindowsUpdate.1.etl"),
            wu.join("keep.txt"),
            uso.join("UpdateSessionOrchestration.1.etl"),
        ];
        for file in &files {
            write_file(file, b"12");
            age(file, now, 45);
        }
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-07"]);
        let d07 = row(&scan, "D-07");
        assert_eq!(d07.items, 3);
        with_control(|c| clean_category(d07, &f.env, &ops, c));
        assert!(files[0].exists(), "the active CBS.log is never touched");
        assert!(files[3].exists());
        assert!(!files[1].exists() && !files[2].exists() && !files[4].exists());
    }

    #[test]
    fn d11_recycle_bin_lists_only_drives_with_items() {
        let f = fixture();
        let ops = FakeOps {
            bins: vec![("C:\\".into(), 500, 3), ("D:\\".into(), 0, 0)],
            ..FakeOps::default()
        };
        let scan = scan_ids(&f, &ops, &["D-11"]);
        let d11 = row(&scan, "D-11");
        assert_eq!(d11.drives.len(), 1);
        assert_eq!((d11.items, d11.size), (3, 500));
        assert_eq!(d11.rating, Rating::ReviewFirst);
        assert!(d11.confirm_note.is_some());
        let cleaned = with_control(|c| clean_category(d11, &f.env, &ops, c));
        assert_eq!(*ops.calls.borrow(), vec![String::from("empty C:\\")]);
        assert_eq!(cleaned.report.bytes_freed, 500);

        // A failure HRESULT is reported per drive.
        let failing = FakeOps {
            bins: vec![("C:\\".into(), 500, 3)],
            bin_fail: Some(0x8000_FFFF),
            ..FakeOps::default()
        };
        let cleaned = with_control(|c| clean_category(d11, &f.env, &failing, c));
        assert_eq!(
            cleaned.report.results[0].outcome,
            ItemOutcome::Failed(0x8000_FFFF)
        );
        assert_eq!(cleaned.report.bytes_freed, 0);
    }

    #[test]
    fn d12_internet_cache_entries_in_use_are_skipped() {
        let f = fixture();
        let name = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let ops = FakeOps {
            cache: RefCell::new(vec![(name("a"), 100), (name("b"), 50)]),
            cache_in_use: vec![name("b")],
            ..FakeOps::default()
        };
        let scan = scan_ids(&f, &ops, &["D-12"]);
        let d12 = row(&scan, "D-12");
        assert_eq!((d12.items, d12.size), (2, 150));
        let cleaned = with_control(|c| clean_category(d12, &f.env, &ops, c));
        assert_eq!(cleaned.report.bytes_freed, 100);
        assert_eq!(cleaned.report.results[1].outcome, ItemOutcome::SkippedInUse);
        assert_eq!(ops.cache.borrow().len(), 1);
    }

    #[test]
    fn d15_to_d17_program_caches() {
        let mut f = fixture();
        let local = f.env.local_app_data.clone();
        write_file(
            &local.join("pip").join("Cache").join("http").join("a"),
            b"12345",
        );
        write_file(
            &local
                .join("npm-cache")
                .join("_cacache")
                .join("index")
                .join("b"),
            b"123",
        );
        write_file(&local.join("npm-cache").join("_logs").join("log.txt"), b"1");
        write_file(&local.join("NuGet").join("v3-cache").join("c.dat"), b"12");
        write_file(
            &local.join("Temp2").join("NuGetScratch").join("d.tmp"),
            b"1",
        );
        let global_packages = f.tmp.path().join("nuget-packages");
        write_file(&global_packages.join("pkg").join("lib.dll"), b"1234");
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-15", "D-16", "D-17"]);
        assert_eq!(row(&scan, "D-15").size, 5);
        assert_eq!(row(&scan, "D-16").size, 3);
        assert_eq!(row(&scan, "D-17").size, 3);
        assert!(
            scan.categories
                .iter()
                .all(|c| c.rating == Rating::ReviewFirst)
        );
        for cat in &scan.categories {
            with_control(|c| clean_category(cat, &f.env, &ops, c));
        }
        assert!(
            local
                .join("npm-cache")
                .join("_logs")
                .join("log.txt")
                .exists()
        );
        assert!(
            local.join("pip").join("Cache").exists(),
            "the root folder stays"
        );
        assert!(!local.join("pip").join("Cache").join("http").exists());
        assert!(global_packages.join("pkg").join("lib.dll").exists());

        // The override variable is followed; a missing folder is "not present".
        let custom = f.tmp.path().join("custom-http-cache");
        write_file(&custom.join("x"), b"1234567");
        f.env.nuget_http_cache_var = Some(custom.to_string_lossy().into_owned());
        let scan = scan_ids(&f, &ops, &["D-15", "D-17"]);
        assert_eq!(row(&scan, "D-17").size, 7);
        std::fs::remove_dir_all(local.join("pip")).expect("remove");
        let scan = scan_ids(&f, &ops, &["D-15"]);
        assert_eq!(row(&scan, "D-15").status, CategoryStatus::NotPresent);
    }

    #[test]
    fn d18_teams_is_skipped_as_a_whole_when_a_file_is_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = fixture();
        let classic = f.env.roaming_app_data.join("Microsoft").join("Teams");
        write_file(&classic.join("Cache").join("data_1"), b"1234");
        write_file(&classic.join("logs.txt"), b"12");
        let ops = FakeOps::default();
        let scan = scan_ids(&f, &ops, &["D-18"]);
        let d18 = row(&scan, "D-18");
        assert_eq!((d18.items, d18.size), (2, 6));
        assert!(d18.confirm_note.is_some());

        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x7)
            .open(classic.join("logs.txt"))
            .expect("open");
        let cleaned = with_control(|c| clean_category(d18, &f.env, &ops, c));
        assert_eq!(cleaned.report.removed, 0);
        assert!(
            cleaned
                .report
                .results
                .iter()
                .all(|r| r.outcome == ItemOutcome::SkippedInUse)
        );
        assert!(cleaned.note.is_some());
        assert!(classic.join("Cache").join("data_1").exists());
        drop(held);

        let cleaned = with_control(|c| clean_category(d18, &f.env, &ops, c));
        assert_eq!(cleaned.report.removed, 2);
        assert!(classic.exists());
        assert!(!classic.join("Cache").exists());
    }

    #[test]
    fn d09_is_not_part_of_this_version() {
        assert!(!category_ids().contains(&"D-09"));
        // D-10 is left out as well: its search root is a folder G-10 forbids.
        assert!(!category_ids().contains(&"D-10"));
        let f = fixture();
        let scan = scan_ids(&f, &FakeOps::default(), &["D-09"]);
        assert!(scan.categories.is_empty());
    }
}
