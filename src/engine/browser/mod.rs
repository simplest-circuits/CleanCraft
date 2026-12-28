//! Browser clean-up (section 4).
//!
//! Implements B-01..B-11 (what is never touched, running checks, detection
//! of Chromium-family browsers), B-20..B-24 (Chromium cache, cookies,
//! browsing and download history), B-30..B-32 and B-40..B-41 (Firefox
//! profiles, cache and cookies), B-45 (results) and B-50..B-52 (sites to
//! keep). The database work itself is in [`db`], the keep rule in [`keep`].
//!
//! Scope of version 0.2.0: Firefox browsing and download history (B-42,
//! B-43) are not implemented, and the Chromium `Code Cache` folder is not
//! cleaned.
//!
//! B-01: the only files this module ever opens for writing are a Chromium
//! profile's `Network\Cookies` (or `Cookies`) and `History`, and a Firefox
//! profile's `cookies.sqlite`; the only folders it empties are `Cache`,
//! `Media Cache` and `cache2`.
//!
//! Every folder comes in through [`BrowserEnv`]; the real folders are passed
//! only by [`crate::engine::system`].

pub mod db;
pub mod keep;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Serialize;

use self::db::{CookieStore, DbCount, DbOutcome};
use super::common::{Control, Progress, Stage, normalize_path_text};
use super::disk::Rating;
use super::fsclean::{AgeRule, CleanReport, FileRule, RootGuard, RuleScan, clean_rule, scan_rule};
use super::win;

/// The help text of rule B-02, shown on the page.
pub const LIMITS: [&str; 4] = [
    "Only cookies are removed; other data that sites store stays.",
    "Page icons of visited sites stay, because the icon store is shared with bookmarks.",
    "Data stored in a sync account is not removed and may come back.",
    "Removed rows are overwritten and the database is compacted, but copies may remain elsewhere on the disk.",
];

/// Added to the confirmation dialog when a cookie row is ticked.
pub const COOKIE_WARNING: &str =
    "You will be signed out of websites that are not on your keep list.";

/// The browser families this version knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BrowserFamily {
    /// Chromium layout (section 4.2).
    Chromium,
    /// Firefox layout (section 4.3).
    Firefox,
}

/// The rows of a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum RowKind {
    /// B-20, B-40
    Cache,
    /// B-21, B-41
    Cookies,
    /// B-22
    History,
    /// B-23
    Downloads,
}

impl RowKind {
    /// The row title.
    pub fn label(self) -> &'static str {
        match self {
            RowKind::Cache => "Cache",
            RowKind::Cookies => "Cookies",
            RowKind::History => "Browsing history",
            RowKind::Downloads => "Download history",
        }
    }

    /// Cache is rated safe; the other rows are review first (OC-40).
    pub fn rating(self) -> Rating {
        match self {
            RowKind::Cache => Rating::Safe,
            _ => Rating::ReviewFirst,
        }
    }
}

/// Whether a row can be cleaned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RowStatus {
    /// Scanned; may be cleaned.
    Ready,
    /// The browser is running (B-04); the row is disabled.
    BrowserRunning,
    /// The database was busy when it was counted (B-07); the row shows
    /// "in use".
    InUse,
}

/// One cache folder of a row with what its scan found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CachePart {
    /// The rule: all files below the cache folder, the folder itself stays.
    pub rule: FileRule,
    /// The scan result.
    pub scan: RuleScan,
}

/// One row of a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserRow {
    /// Which row.
    pub kind: RowKind,
    /// Rule id, used in statistics: `B-20`, `B-21`, `B-22`, `B-23`, `B-40`
    /// or `B-41`.
    pub rule: String,
    /// Rating (G-06).
    pub rating: Rating,
    /// Whether the row can be cleaned.
    pub status: RowStatus,
    /// Cache rows: size in bytes. Database rows: 0.
    pub size: u64,
    /// Cache rows: number of files. Database rows: number of table rows that
    /// would be removed.
    pub count: u64,
    /// Cache rows: the folders and their items.
    pub cache: Vec<CachePart>,
    /// Database rows: the database file.
    pub database: Option<PathBuf>,
}

impl BrowserRow {
    /// True if the row starts ticked: cache rows that are ready.
    pub fn preselected(&self) -> bool {
        self.rating == Rating::Safe && self.status == RowStatus::Ready
    }
}

/// One profile of a browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileScan {
    /// The profile folder's name, for display.
    pub name: String,
    /// The profile folder.
    pub path: PathBuf,
    /// Firefox: the profile's local folder (B-32).
    pub local_path: Option<PathBuf>,
    /// The rows that are offered.
    pub rows: Vec<BrowserRow>,
}

/// One detected browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserInfo {
    /// The browser's name, for display.
    pub name: String,
    /// The layout its profiles follow.
    pub family: BrowserFamily,
    /// Chromium: the user data folder. Firefox: the folder that holds
    /// `profiles.ini`.
    pub folder: PathBuf,
    /// `Some(name)` when the browser is running (B-04); `name` is what the
    /// check reported.
    pub running: Option<String>,
    /// The profiles.
    pub profiles: Vec<ProfileScan>,
}

impl BrowserInfo {
    /// The line shown instead of enabled rows when the browser is running.
    pub fn running_note(&self) -> Option<String> {
        self.running
            .as_ref()
            .map(|_| format!("{} is running — close it and scan again", self.name))
    }
}

/// The result of a browser scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BrowserScan {
    /// The detected browsers.
    pub browsers: Vec<BrowserInfo>,
}

/// The result of cleaning one row (B-45).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowResult {
    /// Which row.
    pub kind: RowKind,
    /// Rule id, for statistics.
    pub rule: String,
    /// The result; its `Display` text is the text of rule B-45.
    pub outcome: DbOutcome,
    /// Bytes freed: removed cache files, or how much smaller the database
    /// file became.
    pub bytes_freed: u64,
    /// Cache files or table rows removed.
    pub removed: u64,
    /// Cache files that were skipped or failed.
    pub skipped: u64,
    /// Cache rows: the per-file results (G-20).
    pub details: Option<CleanReport>,
    /// Database rows: the schema version the database states, for the log.
    pub schema_version: Option<String>,
}

/// Restart Manager question of B-04: which programs use these files?
pub type ProcessesUsing = dyn Fn(&[PathBuf]) -> Result<Vec<String>, u32> + Send + Sync;

/// Everything the browser clean-up needs to know about the PC.
pub struct BrowserEnv {
    /// `FOLDERID_LocalAppData`.
    pub local_app_data: PathBuf,
    /// `FOLDERID_RoamingAppData`.
    pub roaming_app_data: PathBuf,
    /// The Chromium-family browsers looked for: name and user data folder.
    /// On a real PC this is [`known_chromium_browsers`], the built-in list
    /// of section 4.2; demo mode names its invented browsers here.
    pub chromium_browsers: Vec<(String, PathBuf)>,
    /// User data folders added by hand (B-08), from the settings.
    pub extra_folders: Vec<PathBuf>,
    /// The keep list (B-50), from the settings.
    pub keep_sites: Vec<String>,
    /// Rule G-10.
    pub guard: RootGuard,
    /// The current time.
    pub now: DateTime<Utc>,
    /// The Restart Manager check (B-04 check 2).
    pub processes_using: Box<ProcessesUsing>,
}

/// The built-in list of section 4.2: name and user data folder below
/// `%LOCALAPPDATA%`.
const CHROMIUM_BROWSERS: [(&str, &[&str]); 7] = [
    ("Google Chrome", &["Google", "Chrome", "User Data"]),
    (
        "Google Chrome Beta",
        &["Google", "Chrome Beta", "User Data"],
    ),
    ("Google Chrome Dev", &["Google", "Chrome Dev", "User Data"]),
    (
        "Google Chrome Canary",
        &["Google", "Chrome SxS", "User Data"],
    ),
    ("Chromium", &["Chromium", "User Data"]),
    ("Microsoft Edge", &["Microsoft", "Edge", "User Data"]),
    ("Vivaldi", &["Vivaldi", "User Data"]),
];

/// The built-in list of section 4.2 for a PC whose `%LOCALAPPDATA%` is
/// `local_app_data`: every browser's name with its user data folder.
pub fn known_chromium_browsers(local_app_data: &Path) -> Vec<(String, PathBuf)> {
    CHROMIUM_BROWSERS
        .iter()
        .map(|(name, parts)| {
            let mut folder = local_app_data.to_path_buf();
            for part in *parts {
                folder.push(part);
            }
            ((*name).to_owned(), folder)
        })
        .collect()
}

const FIREFOX_NAME: &str = "Mozilla Firefox";

fn is_plain_dir(path: &Path) -> bool {
    win::fs::file_info(path).is_ok_and(|info| {
        info.attributes & win::fs::ATTR_DIRECTORY != 0
            && info.attributes & win::fs::ATTR_REPARSE_POINT == 0
    })
}

fn is_plain_file(path: &Path) -> bool {
    win::fs::file_info(path).is_ok_and(|info| {
        info.attributes & (win::fs::ATTR_DIRECTORY | win::fs::ATTR_REPARSE_POINT) == 0
    })
}

/// B-09: the profile folders of a Chromium user data folder.
fn chromium_profiles(user_data: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = win::fs::read_dir(user_data) else {
        return Vec::new();
    };
    let mut profiles: Vec<(String, PathBuf)> = entries
        .into_iter()
        .filter(|e| e.is_dir() && !e.is_reparse())
        .filter_map(|e| {
            let name = e.name.to_string_lossy().into_owned();
            // `Guest Profile` and `System Profile` do not match either form.
            let is_profile = name == "Default" || name.starts_with("Profile ");
            let path = user_data.join(&e.name);
            (is_profile && is_plain_file(&path.join("Preferences"))).then_some((name, path))
        })
        .collect();
    profiles.sort();
    profiles
}

/// B-08: whether a folder picked by hand is accepted as a Chromium user
/// data folder: it holds a file `Local State` and at least one profile
/// folder (B-09).
pub fn is_chromium_user_data_folder(folder: &Path) -> bool {
    is_plain_dir(folder)
        && is_plain_file(&folder.join("Local State"))
        && !chromium_profiles(folder).is_empty()
}

/// B-21: `Network\Cookies`, or `Cookies` in the profile root if that does
/// not exist.
fn chromium_cookie_file(profile: &Path) -> Option<PathBuf> {
    let network = profile.join("Network").join("Cookies");
    if is_plain_file(&network) {
        return Some(network);
    }
    let root = profile.join("Cookies");
    is_plain_file(&root).then_some(root)
}

fn chromium_history_file(profile: &Path) -> Option<PathBuf> {
    let file = profile.join("History");
    is_plain_file(&file).then_some(file)
}

/// The database files of a profile that exist (B-04 checks 2 and 3).
fn database_files(family: BrowserFamily, profile: &Path) -> Vec<PathBuf> {
    match family {
        BrowserFamily::Chromium => [
            chromium_cookie_file(profile),
            chromium_history_file(profile),
        ]
        .into_iter()
        .flatten()
        .collect(),
        BrowserFamily::Firefox => ["cookies.sqlite", "places.sqlite"]
            .into_iter()
            .map(|name| profile.join(name))
            .filter(|file| is_plain_file(file))
            .collect(),
    }
}

/// One `[Profile<number>]` section of `profiles.ini` (B-31).
#[derive(Debug, Clone, PartialEq, Eq)]
struct IniProfile {
    name: Option<String>,
    is_relative: bool,
    path: String,
}

/// Reads the `Profile<number>` sections of a `profiles.ini` text (B-31).
fn parse_profiles_ini(text: &str) -> Vec<IniProfile> {
    let mut profiles = Vec::new();
    let mut current: Option<BTreeMap<String, String>> = None;
    let mut finish = |section: Option<BTreeMap<String, String>>| {
        if let Some(keys) = section
            && let Some(path) = keys.get("path").filter(|p| !p.is_empty())
        {
            profiles.push(IniProfile {
                name: keys.get("name").cloned(),
                // Only the documented value 1 means relative.
                is_relative: keys.get("isrelative").is_some_and(|v| v == "1"),
                path: path.clone(),
            });
        }
    };
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            finish(current.take());
            let number = section.strip_prefix("Profile").unwrap_or("x");
            if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
                current = Some(BTreeMap::new());
            }
        } else if let (Some(keys), Some((key, value))) = (current.as_mut(), line.split_once('=')) {
            keys.insert(key.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    finish(current.take());
    profiles
}

/// Splits a relative profile path into its parts, accepting `/` and `\`.
/// `None` for paths that are not plainly relative.
fn relative_parts(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let plain =
        |part: &&str| !part.is_empty() && *part != "." && *part != ".." && !part.contains(':');
    (!parts.is_empty() && parts.iter().all(plain)).then_some(parts)
}

struct FirefoxProfile {
    name: String,
    path: PathBuf,
    local: PathBuf,
}

/// B-31 and B-32: the Firefox profiles of the current user.
fn firefox_profiles(env: &BrowserEnv) -> Vec<FirefoxProfile> {
    let roaming = env.roaming_app_data.join("Mozilla").join("Firefox");
    let local = env.local_app_data.join("Mozilla").join("Firefox");
    let mut found: Vec<FirefoxProfile> = Vec::new();
    let relative = |parts: &[&str], name: Option<String>| {
        let mut path = roaming.clone();
        let mut local_path = local.clone();
        for part in parts {
            path.push(part);
            local_path.push(part);
        }
        FirefoxProfile {
            name: name
                .or_else(|| parts.last().map(|p| (*p).to_owned()))
                .unwrap_or_default(),
            path,
            local: local_path,
        }
    };
    match std::fs::read(roaming.join("profiles.ini")) {
        Ok(bytes) => {
            for ini in parse_profiles_ini(&String::from_utf8_lossy(&bytes)) {
                if ini.is_relative {
                    if let Some(parts) = relative_parts(&ini.path) {
                        found.push(relative(&parts, None));
                    }
                } else {
                    // An absolute-path profile keeps its local data in the
                    // profile folder itself.
                    let path = PathBuf::from(ini.path.replace('/', "\\"));
                    found.push(FirefoxProfile {
                        name: path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        local: path.clone(),
                        path,
                    });
                }
            }
        }
        Err(_) => {
            // OC-48: every sub-folder of Profiles that holds one of the two
            // databases.
            let profiles_dir = roaming.join("Profiles");
            for entry in win::fs::read_dir(&profiles_dir).unwrap_or_default() {
                if !entry.is_dir() || entry.is_reparse() {
                    continue;
                }
                let name = entry.name.to_string_lossy().into_owned();
                let dir = profiles_dir.join(&entry.name);
                if is_plain_file(&dir.join("places.sqlite"))
                    || is_plain_file(&dir.join("cookies.sqlite"))
                {
                    found.push(relative(&["Profiles", &name], None));
                }
            }
        }
    }
    // A profile folder is used only if it exists and passes G-10.
    let mut seen = Vec::new();
    found.retain(|profile| {
        let key = normalize_path_text(&profile.path.to_string_lossy());
        let usable = env.guard.check(&profile.path).is_ok() && !seen.contains(&key);
        seen.push(key);
        usable
    });
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// B-40: the folders that count as the Firefox cache of a profile.
fn firefox_cache_folders(profile: &Path, local: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for base in [local, profile] {
        let cache = base.join("cache2");
        let is_cache = is_plain_dir(&cache)
            && (is_plain_dir(&cache.join("entries")) || is_plain_file(&cache.join("index")));
        let key = normalize_path_text(&cache.to_string_lossy());
        if is_cache
            && !folders
                .iter()
                .any(|f| normalize_path_text(&f.to_string_lossy()) == key)
        {
            folders.push(cache);
        }
    }
    folders
}

struct Detected {
    name: String,
    family: BrowserFamily,
    folder: PathBuf,
    /// (name, profile folder, local folder)
    profiles: Vec<(String, PathBuf, Option<PathBuf>)>,
}

fn detect(env: &BrowserEnv) -> Vec<Detected> {
    let mut browsers = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut add_chromium = |name: String, folder: PathBuf| {
        let key = normalize_path_text(&folder.to_string_lossy());
        if seen.contains(&key) || !is_plain_dir(&folder) {
            return;
        }
        let profiles = chromium_profiles(&folder);
        if profiles.is_empty() {
            return;
        }
        seen.push(key);
        browsers.push(Detected {
            name,
            family: BrowserFamily::Chromium,
            folder,
            profiles: profiles
                .into_iter()
                .map(|(name, path)| (name, path, None))
                .collect(),
        });
    };
    for (name, folder) in &env.chromium_browsers {
        add_chromium(name.clone(), folder.clone());
    }
    for folder in &env.extra_folders {
        if is_chromium_user_data_folder(folder) {
            add_chromium(format!("Browser in {}", folder.display()), folder.clone());
        }
    }
    let firefox = firefox_profiles(env);
    if !firefox.is_empty() {
        browsers.push(Detected {
            name: FIREFOX_NAME.to_owned(),
            family: BrowserFamily::Firefox,
            folder: env.roaming_app_data.join("Mozilla").join("Firefox"),
            profiles: firefox
                .into_iter()
                .map(|p| (p.name, p.path, Some(p.local)))
                .collect(),
        });
    }
    browsers
}

/// B-04 checks 1 and 2 for a whole browser. `Some(name)` means running.
fn running_name(
    env: &BrowserEnv,
    name: &str,
    family: BrowserFamily,
    folder: &Path,
    profiles: &[PathBuf],
) -> Option<String> {
    // Check 1: the browser's own lock file.
    let locked = match family {
        // B-10
        BrowserFamily::Chromium => {
            let lock = folder.join("lockfile");
            win::fs::probe_open(&lock, win::fs::GENERIC_WRITE, win::fs::SHARE_ALL)
                == Err(win::ERROR_SHARING_VIOLATION)
        }
        // B-30
        BrowserFamily::Firefox => profiles.iter().any(|profile| {
            win::fs::probe_open(
                &profile.join("parent.lock"),
                win::fs::GENERIC_READ,
                win::fs::SHARE_ALL,
            ) == Err(win::ERROR_SHARING_VIOLATION)
        }),
    };
    if locked {
        return Some(name.to_owned());
    }
    // Check 2: Restart Manager on the existing database files.
    let files: Vec<PathBuf> = profiles
        .iter()
        .flat_map(|profile| database_files(family, profile))
        .collect();
    if files.is_empty() {
        return None;
    }
    match (env.processes_using)(&files) {
        Ok(apps) => apps.into_iter().next(),
        // The check could not be made; checks 1 and 3 still apply.
        Err(_) => None,
    }
}

fn rule_id(family: BrowserFamily, kind: RowKind) -> &'static str {
    match (family, kind) {
        (BrowserFamily::Chromium, RowKind::Cache) => "B-20",
        (BrowserFamily::Chromium, RowKind::Cookies) => "B-21",
        (BrowserFamily::Chromium, RowKind::History) => "B-22",
        (BrowserFamily::Chromium, RowKind::Downloads) => "B-23",
        (BrowserFamily::Firefox, RowKind::Cache) => "B-40",
        (BrowserFamily::Firefox, RowKind::Cookies) => "B-41",
        // Not offered in this version.
        (BrowserFamily::Firefox, RowKind::History) => "B-42",
        (BrowserFamily::Firefox, RowKind::Downloads) => "B-43",
    }
}

fn cache_folders(family: BrowserFamily, profile: &Path, local: Option<&Path>) -> Vec<PathBuf> {
    match family {
        // B-20 without `Code Cache` (scope of 0.2.0).
        BrowserFamily::Chromium => ["Cache", "Media Cache"]
            .into_iter()
            .map(|name| profile.join(name))
            .filter(|folder| is_plain_dir(folder))
            .collect(),
        BrowserFamily::Firefox => firefox_cache_folders(profile, local.unwrap_or(profile)),
    }
}

fn empty_row(family: BrowserFamily, kind: RowKind, status: RowStatus) -> BrowserRow {
    BrowserRow {
        kind,
        rule: rule_id(family, kind).to_owned(),
        rating: kind.rating(),
        status,
        size: 0,
        count: 0,
        cache: Vec::new(),
        database: None,
    }
}

fn database_row(
    family: BrowserFamily,
    kind: RowKind,
    file: Option<PathBuf>,
    running: bool,
    count: impl FnOnce(&Path) -> DbCount,
) -> Option<BrowserRow> {
    let file = file?;
    let mut row = empty_row(family, kind, RowStatus::BrowserRunning);
    if !running {
        match count(&file) {
            DbCount::Rows(rows) => {
                row.status = RowStatus::Ready;
                row.count = rows;
            }
            DbCount::InUse => row.status = RowStatus::InUse,
            // B-11: a different file means the row is not offered.
            DbCount::NotOffered => return None,
        }
    }
    row.database = Some(file);
    Some(row)
}

fn scan_profile(
    env: &BrowserEnv,
    family: BrowserFamily,
    profile: &Path,
    local: Option<&Path>,
    running: bool,
    kinds: &[RowKind],
    control: &mut Control<'_>,
) -> Vec<BrowserRow> {
    let mut rows = Vec::new();
    // Cache
    let folders = if kinds.contains(&RowKind::Cache) {
        cache_folders(family, profile, local)
    } else {
        Vec::new()
    };
    if !folders.is_empty() {
        let mut row = empty_row(family, RowKind::Cache, RowStatus::BrowserRunning);
        if !running {
            row.status = RowStatus::Ready;
            for folder in folders {
                let rule = FileRule::all_files_recursive(folder, AgeRule::None);
                if let Ok(scan) = scan_rule(&rule, &env.guard, env.now, &row.rule, control) {
                    row.cache.push(CachePart { rule, scan });
                }
            }
            row.size = row.cache.iter().map(|p| p.scan.size).sum();
            row.count = row.cache.iter().map(|p| p.scan.files).sum();
        }
        if running || !row.cache.is_empty() {
            rows.push(row);
        }
    }
    let keep = &env.keep_sites;
    // A database is opened only for a row that was asked for.
    let wanted = |kind: RowKind, file: Option<PathBuf>| file.filter(|_| kinds.contains(&kind));
    match family {
        BrowserFamily::Chromium => {
            rows.extend(database_row(
                family,
                RowKind::Cookies,
                wanted(RowKind::Cookies, chromium_cookie_file(profile)),
                running,
                |file| db::count_chromium_cookies(file, keep),
            ));
            rows.extend(database_row(
                family,
                RowKind::History,
                wanted(RowKind::History, chromium_history_file(profile)),
                running,
                |file| db::count_chromium_history(file, true, false),
            ));
            rows.extend(database_row(
                family,
                RowKind::Downloads,
                wanted(RowKind::Downloads, chromium_history_file(profile)),
                running,
                |file| db::count_chromium_history(file, false, true),
            ));
        }
        BrowserFamily::Firefox => {
            let cookies = profile.join("cookies.sqlite");
            rows.extend(database_row(
                family,
                RowKind::Cookies,
                wanted(RowKind::Cookies, is_plain_file(&cookies).then_some(cookies)),
                running,
                |file| db::count_firefox_cookies(file, keep),
            ));
        }
    }
    rows
}

/// Detects browsers and profiles and scans their rows (G-02: reads only).
/// The databases and caches of a running browser are not looked at.
pub fn scan_browsers(env: &BrowserEnv, control: &mut Control<'_>) -> BrowserScan {
    scan_browser_rows(
        env,
        &[
            RowKind::Cache,
            RowKind::Cookies,
            RowKind::History,
            RowKind::Downloads,
        ],
        control,
    )
}

/// Like [`scan_browsers`], limited to the given kinds of rows. Quick clean
/// asks for the cache rows only (Q-01), so no database is opened for it.
pub fn scan_browser_rows(
    env: &BrowserEnv,
    kinds: &[RowKind],
    control: &mut Control<'_>,
) -> BrowserScan {
    let mut scan = BrowserScan::default();
    for browser in detect(env) {
        if control.cancelled() {
            break;
        }
        control.report(&Progress::items(Stage::Scanning, &browser.name, 0, None));
        let folders: Vec<PathBuf> = browser.profiles.iter().map(|p| p.1.clone()).collect();
        let running = running_name(
            env,
            &browser.name,
            browser.family,
            &browser.folder,
            &folders,
        );
        let mut profiles = Vec::new();
        for (name, path, local) in browser.profiles {
            if control.cancelled() {
                break;
            }
            let rows = scan_profile(
                env,
                browser.family,
                &path,
                local.as_deref(),
                running.is_some(),
                kinds,
                control,
            );
            profiles.push(ProfileScan {
                name,
                path,
                local_path: local,
                rows,
            });
        }
        scan.browsers.push(BrowserInfo {
            name: browser.name,
            family: browser.family,
            folder: browser.folder,
            running,
            profiles,
        });
    }
    scan
}

fn skipped(row: &BrowserRow) -> RowResult {
    RowResult {
        kind: row.kind,
        rule: row.rule.clone(),
        outcome: DbOutcome::SkippedInUse,
        bytes_freed: 0,
        removed: 0,
        skipped: row.cache.iter().map(|p| p.scan.items.len() as u64).sum(),
        details: None,
        schema_version: None,
    }
}

fn file_size(path: &Path) -> u64 {
    win::fs::file_info(path).map(|info| info.size).unwrap_or(0)
}

/// B-04 check 3: true if another handle is open on one of the files.
fn any_open_elsewhere(files: &[PathBuf]) -> bool {
    files.iter().any(|file| {
        win::fs::probe_open(file, win::fs::GENERIC_READ, win::fs::SHARE_NONE)
            == Err(win::ERROR_SHARING_VIOLATION)
    })
}

fn database_result(
    row: &BrowserRow,
    file: &Path,
    size_before: u64,
    run: db::DbRun,
    rows: u64,
) -> RowResult {
    let cleaned = run.outcome.is_cleaned();
    RowResult {
        kind: row.kind,
        rule: row.rule.clone(),
        bytes_freed: if cleaned {
            size_before.saturating_sub(file_size(file))
        } else {
            0
        },
        removed: if cleaned { rows } else { 0 },
        skipped: 0,
        details: None,
        schema_version: run.schema_version,
        outcome: run.outcome,
    }
}

/// Cleans the rows of one profile whose kinds are listed in `kinds` (the
/// rows the user ticked). The user started this step (G-02).
///
/// The running checks of B-04 are made again first; a running browser gives
/// "skipped: in use" for every row (B-03). Browsing and download history of
/// one profile run in one transaction (B-24).
pub fn clean_profile(
    env: &BrowserEnv,
    browser: &BrowserInfo,
    profile: &ProfileScan,
    kinds: &[RowKind],
    control: &mut Control<'_>,
) -> Vec<RowResult> {
    let rows: Vec<&BrowserRow> = profile
        .rows
        .iter()
        .filter(|row| kinds.contains(&row.kind))
        .collect();
    let folders: Vec<PathBuf> = browser.profiles.iter().map(|p| p.path.clone()).collect();
    let running = running_name(
        env,
        &browser.name,
        browser.family,
        &browser.folder,
        &folders,
    );
    if running.is_some() {
        return rows.into_iter().map(skipped).collect();
    }
    let databases = database_files(browser.family, &profile.path);
    let mut results = Vec::new();
    let mut history_done = false;
    for row in &rows {
        if control.cancelled() {
            break;
        }
        control.report(&Progress::items(
            Stage::Cleaning,
            &row.rule,
            0,
            Some(row.count),
        ));
        if row.status != RowStatus::Ready {
            results.push(skipped(row));
            continue;
        }
        match (row.kind, row.database.as_deref()) {
            (RowKind::Cache, _) => {
                // Check 3, immediately before the cache operation.
                if any_open_elsewhere(&databases) {
                    results.push(skipped(row));
                    continue;
                }
                let mut report = CleanReport::default();
                for part in &row.cache {
                    report.merge(clean_rule(
                        &part.rule,
                        &env.guard,
                        &part.scan.items,
                        env.now,
                        &row.rule,
                        control,
                    ));
                }
                results.push(RowResult {
                    kind: row.kind,
                    rule: row.rule.clone(),
                    outcome: DbOutcome::Cleaned,
                    bytes_freed: report.bytes_freed,
                    removed: report.removed,
                    skipped: report.skipped,
                    details: Some(report),
                    schema_version: None,
                });
            }
            (RowKind::Cookies, Some(file)) => {
                if any_open_elsewhere(&[file.to_path_buf()]) {
                    results.push(skipped(row));
                    continue;
                }
                let before = file_size(file);
                let run = match browser.family {
                    BrowserFamily::Chromium => db::clean_chromium_cookies(file, &env.keep_sites),
                    BrowserFamily::Firefox => db::clean_firefox_cookies(file, &env.keep_sites),
                };
                let removed = run.rows_removed;
                results.push(database_result(row, file, before, run, removed));
            }
            (RowKind::History | RowKind::Downloads, Some(file))
                if browser.family == BrowserFamily::Chromium =>
            {
                if history_done {
                    continue;
                }
                history_done = true;
                // B-24: both rows of the one file in one transaction.
                let on_file: Vec<&BrowserRow> = rows
                    .iter()
                    .copied()
                    .filter(|r| {
                        matches!(r.kind, RowKind::History | RowKind::Downloads)
                            && r.status == RowStatus::Ready
                    })
                    .collect();
                if any_open_elsewhere(&[file.to_path_buf()]) {
                    results.extend(on_file.into_iter().map(skipped));
                    continue;
                }
                let history = on_file.iter().any(|r| r.kind == RowKind::History);
                let downloads = on_file.iter().any(|r| r.kind == RowKind::Downloads);
                let before = file_size(file);
                let run = db::clean_chromium_history(file, history, downloads);
                for (position, r) in on_file.into_iter().enumerate() {
                    let rows_removed = match r.kind {
                        RowKind::History => run.history_rows,
                        _ => run.download_rows,
                    };
                    // The file shrinks once; count it on the first row only.
                    let size_before = if position == 0 { before } else { 0 };
                    results.push(database_result(
                        r,
                        file,
                        size_before,
                        run.run.clone(),
                        rows_removed,
                    ));
                }
            }
            // A row without its database, or a kind this version does not
            // clean for this family: nothing is done.
            _ => {}
        }
    }
    results
}

/// One host of the "Sites with cookies" pane (B-51).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CookieSite {
    /// The host without a leading dot, in lower case: the form a keep-list
    /// entry has.
    pub host: String,
    /// Number of cookies in all profiles.
    pub cookies: u64,
    /// True if the keep list keeps this host (B-50).
    pub kept: bool,
}

/// The "Sites with cookies" pane (B-51).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CookieSites {
    /// The hosts, sorted by name.
    pub sites: Vec<CookieSite>,
    /// Browsers that were left out because they are running.
    pub running_browsers: Vec<String>,
}

/// Lists the hosts that have cookies in the detected profiles (B-51), read
/// under B-07. The cookie databases of a running browser are not opened.
pub fn cookie_sites(env: &BrowserEnv) -> CookieSites {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut out = CookieSites::default();
    for browser in detect(env) {
        let folders: Vec<PathBuf> = browser.profiles.iter().map(|p| p.1.clone()).collect();
        if running_name(
            env,
            &browser.name,
            browser.family,
            &browser.folder,
            &folders,
        )
        .is_some()
        {
            out.running_browsers.push(browser.name);
            continue;
        }
        for (_, profile, _) in &browser.profiles {
            let (file, store) = match browser.family {
                BrowserFamily::Chromium => (chromium_cookie_file(profile), CookieStore::Chromium),
                BrowserFamily::Firefox => {
                    let file = profile.join("cookies.sqlite");
                    (is_plain_file(&file).then_some(file), CookieStore::Firefox)
                }
            };
            let Some(hosts) = file.and_then(|file| db::cookie_hosts(&file, store)) else {
                continue;
            };
            for (host, cookies) in hosts {
                let host = host.strip_prefix('.').unwrap_or(&host).to_lowercase();
                if !host.is_empty() {
                    *counts.entry(host).or_default() += cookies;
                }
            }
        }
    }
    out.sites = counts
        .into_iter()
        .map(|(host, cookies)| CookieSite {
            kept: keep::host_is_kept(&host, &env.keep_sites),
            host,
            cookies,
        })
        .collect();
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::db::tests::{CHROMIUM_COOKIES, CHROMIUM_HISTORY, FIREFOX_COOKIES, create};
    use super::*;
    use crate::engine::testutil::{TempDir, with_control, write_file};
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::{Arc, Mutex};

    pub struct Fixture {
        pub tmp: TempDir,
        pub env: BrowserEnv,
        pub rm_answer: Arc<Mutex<Vec<String>>>,
    }

    pub fn fixture() -> Fixture {
        let tmp = TempDir::new("browser");
        let local = tmp.path().join("Local");
        let roaming = tmp.path().join("Roaming");
        std::fs::create_dir_all(&local).expect("dir");
        std::fs::create_dir_all(&roaming).expect("dir");
        let rm_answer = Arc::new(Mutex::new(Vec::new()));
        let answer = Arc::clone(&rm_answer);
        let env = BrowserEnv {
            guard: RootGuard::new([&local, &roaming]),
            chromium_browsers: known_chromium_browsers(&local),
            local_app_data: local,
            roaming_app_data: roaming,
            extra_folders: Vec::new(),
            keep_sites: vec![String::from("example.com")],
            now: Utc::now(),
            processes_using: Box::new(move |_| Ok(answer.lock().expect("lock").clone())),
        };
        Fixture {
            tmp,
            env,
            rm_answer,
        }
    }

    /// Builds a Chromium profile with every file the rules name, plus the
    /// files of B-01 that must never change.
    pub fn chromium_profile(user_data: &Path, name: &str) -> PathBuf {
        let profile = user_data.join(name);
        write_file(&user_data.join("Local State"), b"{}");
        write_file(&profile.join("Preferences"), b"{}");
        for untouched in [
            "Bookmarks",
            "Login Data",
            "Web Data",
            "Secure Preferences",
            "Favicons",
            "Extension Cookies",
        ] {
            write_file(&profile.join(untouched), b"keep me");
        }
        write_file(
            &profile.join("Cache").join("Cache_Data").join("data_0"),
            &[1u8; 1000],
        );
        write_file(
            &profile.join("Cache").join("Cache_Data").join("f_000001"),
            &[1u8; 500],
        );
        write_file(
            &profile.join("Code Cache").join("js").join("index"),
            &[1u8; 300],
        );
        write_file(&profile.join("GPUCache").join("data_1"), &[1u8; 200]);
        create(&profile.join("Network").join("Cookies"), CHROMIUM_COOKIES);
        create(&profile.join("History"), CHROMIUM_HISTORY);
        profile
    }

    pub fn firefox_profile(f: &Fixture, folder: &str) -> (PathBuf, PathBuf) {
        let roaming = f.env.roaming_app_data.join("Mozilla").join("Firefox");
        let local = f.env.local_app_data.join("Mozilla").join("Firefox");
        let profile = roaming.join("Profiles").join(folder);
        let local_profile = local.join("Profiles").join(folder);
        create(&profile.join("cookies.sqlite"), FIREFOX_COOKIES);
        write_file(&profile.join("places.sqlite"), b"bookmarks live here");
        write_file(&profile.join("logins.json"), b"keep me");
        write_file(
            &local_profile.join("cache2").join("entries").join("ABCDEF"),
            &[1u8; 700],
        );
        write_file(&local_profile.join("cache2").join("index"), &[1u8; 50]);
        write_file(
            &local_profile.join("startupCache").join("startup.bin"),
            &[1u8; 90],
        );
        (profile, local_profile)
    }

    fn chrome_dir(f: &Fixture) -> PathBuf {
        f.env
            .local_app_data
            .join("Google")
            .join("Chrome")
            .join("User Data")
    }

    fn scan(f: &Fixture) -> BrowserScan {
        with_control(|c| scan_browsers(&f.env, c))
    }

    fn row(profile: &ProfileScan, kind: RowKind) -> &BrowserRow {
        profile
            .rows
            .iter()
            .find(|r| r.kind == kind)
            .unwrap_or_else(|| panic!("{kind:?} row"))
    }

    fn clean(
        f: &Fixture,
        browser: &BrowserInfo,
        profile: &ProfileScan,
        kinds: &[RowKind],
    ) -> Vec<RowResult> {
        with_control(|c| clean_profile(&f.env, browser, profile, kinds, c))
    }

    const ALL: [RowKind; 4] = [
        RowKind::Cache,
        RowKind::Cookies,
        RowKind::History,
        RowKind::Downloads,
    ];

    #[test]
    fn b09_profile_detection() {
        let f = fixture();
        let user_data = chrome_dir(&f);
        chromium_profile(&user_data, "Default");
        chromium_profile(&user_data, "Profile 2");
        chromium_profile(&user_data, "Guest Profile");
        chromium_profile(&user_data, "System Profile");
        chromium_profile(&user_data, "ProfileX");
        // A profile-like folder without Preferences.
        std::fs::create_dir_all(user_data.join("Profile 9")).expect("dir");
        // Edge follows the same layout (B-11); a browser not on the list is
        // not detected.
        chromium_profile(
            &f.env
                .local_app_data
                .join("Microsoft")
                .join("Edge")
                .join("User Data"),
            "Default",
        );
        chromium_profile(
            &f.env
                .local_app_data
                .join("SomeVendor")
                .join("Browser")
                .join("User Data"),
            "Default",
        );
        let scan = scan(&f);
        let names: Vec<&str> = scan.browsers.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Google Chrome", "Microsoft Edge"]);
        let profiles: Vec<&str> = scan.browsers[0]
            .profiles
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(profiles, ["Default", "Profile 2"]);
    }

    #[test]
    fn b08_extra_folders_need_local_state_and_a_profile() {
        let mut f = fixture();
        let custom = f.tmp.path().join("Portable").join("Data");
        chromium_profile(&custom, "Default");
        let no_state = f.tmp.path().join("NoState");
        write_file(&no_state.join("Default").join("Preferences"), b"{}");
        let no_profile = f.tmp.path().join("NoProfile");
        write_file(&no_profile.join("Local State"), b"{}");
        assert!(is_chromium_user_data_folder(&custom));
        assert!(!is_chromium_user_data_folder(&no_state));
        assert!(!is_chromium_user_data_folder(&no_profile));
        assert!(!is_chromium_user_data_folder(&f.tmp.path().join("missing")));
        f.env.extra_folders = vec![custom.clone(), no_state, no_profile, custom.clone()];
        let scan = scan(&f);
        assert_eq!(scan.browsers.len(), 1);
        assert_eq!(scan.browsers[0].folder, custom);
        assert_eq!(scan.browsers[0].family, BrowserFamily::Chromium);
    }

    #[test]
    fn chromium_rows_ratings_and_counts() {
        let f = fixture();
        chromium_profile(&chrome_dir(&f), "Default");
        let scan = scan(&f);
        let browser = &scan.browsers[0];
        assert_eq!(browser.running, None);
        let profile = &browser.profiles[0];
        let kinds: Vec<RowKind> = profile.rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, ALL);
        let cache = row(profile, RowKind::Cache);
        // Cache only: not the code cache (scope of 0.2.0), not the GPU cache.
        assert_eq!((cache.size, cache.count), (1500, 2));
        assert_eq!(cache.rule, "B-20");
        assert!(cache.preselected());
        let cookies = row(profile, RowKind::Cookies);
        assert_eq!(cookies.count, 4, "cookies not kept by the keep list");
        assert_eq!(cookies.rating, Rating::ReviewFirst);
        assert!(!cookies.preselected());
        assert_eq!(row(profile, RowKind::History).count, 7);
        assert_eq!(row(profile, RowKind::Downloads).count, 3);
        assert!(profile.rows.iter().all(|r| r.status == RowStatus::Ready));
    }

    #[test]
    fn b11_rows_with_missing_or_different_files_are_not_offered() {
        let f = fixture();
        let profile = chromium_profile(&chrome_dir(&f), "Default");
        std::fs::remove_file(profile.join("Network").join("Cookies")).expect("remove");
        // An old-style cookie file in the profile root with another layout.
        create(&profile.join("Cookies"), "CREATE TABLE cookies(host TEXT);");
        std::fs::remove_file(profile.join("History")).expect("remove");
        create(
            &profile.join("History"),
            "CREATE TABLE downloads(id INTEGER); CREATE TABLE meta(key TEXT, value TEXT);",
        );
        std::fs::remove_dir_all(profile.join("Cache")).expect("remove");
        let scan = scan(&f);
        let kinds: Vec<RowKind> = scan.browsers[0].profiles[0]
            .rows
            .iter()
            .map(|r| r.kind)
            .collect();
        assert_eq!(kinds, [RowKind::Downloads]);
    }

    #[test]
    fn b21_cookie_file_in_the_profile_root_is_used_when_network_has_none() {
        let f = fixture();
        let profile = chromium_profile(&chrome_dir(&f), "Default");
        std::fs::rename(
            profile.join("Network").join("Cookies"),
            profile.join("Cookies"),
        )
        .expect("move");
        let scan = scan(&f);
        let cookies = row(&scan.browsers[0].profiles[0], RowKind::Cookies);
        assert_eq!(
            cookies.database.as_deref(),
            Some(profile.join("Cookies").as_path())
        );
    }

    #[test]
    fn clean_everything_leaves_the_untouchable_files_alone() {
        let f = fixture();
        let profile_dir = chromium_profile(&chrome_dir(&f), "Default");
        let scan = scan(&f);
        let browser = &scan.browsers[0];
        let results = clean(&f, browser, &browser.profiles[0], &ALL);
        assert_eq!(results.len(), 4);
        assert!(
            results.iter().all(|r| r.outcome == DbOutcome::Cleaned),
            "{results:?}"
        );
        let by_kind = |kind: RowKind| results.iter().find(|r| r.kind == kind).expect("result");
        assert_eq!(by_kind(RowKind::Cache).bytes_freed, 1500);
        assert_eq!(by_kind(RowKind::Cache).removed, 2);
        assert_eq!(by_kind(RowKind::Cookies).removed, 4);
        assert_eq!(by_kind(RowKind::History).removed, 7);
        assert_eq!(by_kind(RowKind::Downloads).removed, 3);
        assert_eq!(
            by_kind(RowKind::History).schema_version.as_deref(),
            Some("70")
        );
        // The cache folder stays, its content is gone.
        assert!(profile_dir.join("Cache").is_dir());
        assert!(!profile_dir.join("Cache").join("Cache_Data").exists());
        // B-01
        for untouched in [
            "Bookmarks",
            "Login Data",
            "Web Data",
            "Preferences",
            "Secure Preferences",
            "Favicons",
            "Extension Cookies",
        ] {
            assert!(profile_dir.join(untouched).is_file(), "{untouched}");
        }
        assert!(chrome_dir(&f).join("Local State").is_file());
        assert!(
            profile_dir
                .join("Code Cache")
                .join("js")
                .join("index")
                .is_file()
        );
        assert!(profile_dir.join("GPUCache").join("data_1").is_file());
        // A new scan finds nothing left to remove.
        let again = super::tests::scan(&f);
        assert!(
            again.browsers[0].profiles[0]
                .rows
                .iter()
                .all(|r| r.count == 0)
        );
    }

    #[test]
    fn only_ticked_rows_are_cleaned() {
        let f = fixture();
        let profile_dir = chromium_profile(&chrome_dir(&f), "Default");
        let scan = scan(&f);
        let browser = &scan.browsers[0];
        let results = clean(&f, browser, &browser.profiles[0], &[RowKind::Downloads]);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].removed, 3);
        let again = super::tests::scan(&f);
        let profile = &again.browsers[0].profiles[0];
        assert_eq!(row(profile, RowKind::History).count, 7);
        assert_eq!(row(profile, RowKind::Cookies).count, 4);
        assert!(
            profile_dir
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .is_file()
        );
    }

    #[test]
    fn b10_a_held_lock_file_means_running_and_nothing_is_cleaned() {
        let f = fixture();
        let user_data = chrome_dir(&f);
        let profile_dir = chromium_profile(&user_data, "Default");
        let scan_before = scan(&f);
        // A left-over lock file that nobody holds: not running.
        write_file(&user_data.join("lockfile"), b"");
        assert_eq!(scan(&f).browsers[0].running, None);
        // Held for writing, others may only read: running.
        let held = std::fs::OpenOptions::new()
            .write(true)
            .share_mode(1)
            .open(user_data.join("lockfile"))
            .expect("hold lock");
        let running = scan(&f);
        let browser = &running.browsers[0];
        assert_eq!(browser.running.as_deref(), Some("Google Chrome"));
        assert_eq!(
            browser.running_note().as_deref(),
            Some("Google Chrome is running — close it and scan again")
        );
        let profile = &browser.profiles[0];
        assert_eq!(profile.rows.len(), 4);
        assert!(
            profile
                .rows
                .iter()
                .all(|r| r.status == RowStatus::BrowserRunning)
        );
        assert!(
            profile
                .rows
                .iter()
                .all(|r| r.size == 0 && r.count == 0 && !r.preselected())
        );
        // B-03: even a scan made before the browser started cleans nothing.
        let stale = &scan_before.browsers[0];
        let results = clean(&f, stale, &stale.profiles[0], &ALL);
        assert_eq!(results.len(), 4);
        assert!(
            results
                .iter()
                .all(|r| r.outcome == DbOutcome::SkippedInUse && r.removed == 0)
        );
        assert!(
            profile_dir
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .is_file()
        );
        drop(held);
        assert_eq!(scan(&f).browsers[0].running, None);
    }

    #[test]
    fn b04_restart_manager_answer_means_running() {
        let f = fixture();
        chromium_profile(&chrome_dir(&f), "Default");
        f.rm_answer
            .lock()
            .expect("lock")
            .push(String::from("Some Browser Helper"));
        let scan = scan(&f);
        assert_eq!(
            scan.browsers[0].running.as_deref(),
            Some("Some Browser Helper")
        );
        assert!(cookie_sites(&f.env).sites.is_empty());
        assert_eq!(cookie_sites(&f.env).running_browsers, ["Google Chrome"]);
    }

    #[test]
    fn b04_an_open_database_handle_skips_the_row() {
        let f = fixture();
        let profile_dir = chromium_profile(&chrome_dir(&f), "Default");
        let scan = scan(&f);
        let browser = &scan.browsers[0];
        // Another program opens the history file after the scan.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(7)
            .open(profile_dir.join("History"))
            .expect("open");
        let results = clean(&f, browser, &browser.profiles[0], &ALL);
        let outcome = |kind: RowKind| {
            results
                .iter()
                .find(|r| r.kind == kind)
                .expect("result")
                .outcome
                .clone()
        };
        assert_eq!(outcome(RowKind::History), DbOutcome::SkippedInUse);
        assert_eq!(outcome(RowKind::Downloads), DbOutcome::SkippedInUse);
        // The cache check looks at the profile's databases too.
        assert_eq!(outcome(RowKind::Cache), DbOutcome::SkippedInUse);
        assert_eq!(outcome(RowKind::Cookies), DbOutcome::Cleaned);
        drop(held);
        assert!(
            profile_dir
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .is_file()
        );
    }

    #[test]
    fn firefox_profiles_from_profiles_ini() {
        let f = fixture();
        let (profile, local) = firefox_profile(&f, "abcd1234.default-release");
        let roaming = f.env.roaming_app_data.join("Mozilla").join("Firefox");
        // An absolute-path profile keeps its cache in the profile folder.
        let absolute = f.tmp.path().join("Elsewhere").join("portable");
        create(&absolute.join("cookies.sqlite"), FIREFOX_COOKIES);
        write_file(
            &absolute.join("cache2").join("entries").join("X"),
            &[1u8; 40],
        );
        let ini = format!(
            "[Install4F96D1932A9F858E]\nDefault=Profiles/abcd1234.default-release\n\n\
             [Profile1]\nName=portable\nIsRelative=0\nPath={}\n\n\
             [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abcd1234.default-release\n\n\
             [Profile2]\nName=missing\nIsRelative=1\nPath=Profiles/does-not-exist\n\n\
             [Profile3]\nName=escape\nIsRelative=1\nPath=../../Elsewhere/portable\n\n\
             [Profile4]\nName=whole-profile\nIsRelative=0\nPath={}\n\n\
             [General]\nStartWithLastProfile=1\nVersion=2\n",
            absolute.display(),
            f.env.roaming_app_data.display(),
        );
        write_file(&roaming.join("profiles.ini"), ini.as_bytes());
        let scan = scan(&f);
        assert_eq!(scan.browsers.len(), 1);
        let browser = &scan.browsers[0];
        assert_eq!(
            (browser.name.as_str(), browser.family),
            ("Mozilla Firefox", BrowserFamily::Firefox)
        );
        let found: Vec<&Path> = browser.profiles.iter().map(|p| p.path.as_path()).collect();
        assert_eq!(found, [profile.as_path(), absolute.as_path()]);
        assert_eq!(
            browser.profiles[0].local_path.as_deref(),
            Some(local.as_path())
        );
        assert_eq!(
            browser.profiles[1].local_path.as_deref(),
            Some(absolute.as_path())
        );
        // Scope of 0.2.0: cache and cookies only.
        for p in &browser.profiles {
            let kinds: Vec<RowKind> = p.rows.iter().map(|r| r.kind).collect();
            assert_eq!(kinds, [RowKind::Cache, RowKind::Cookies]);
        }
        let cache = row(&browser.profiles[0], RowKind::Cache);
        assert_eq!(
            (cache.rule.as_str(), cache.size, cache.count),
            ("B-40", 750, 2)
        );
        assert_eq!(row(&browser.profiles[0], RowKind::Cookies).count, 2);
        assert_eq!(row(&browser.profiles[1], RowKind::Cache).size, 40);
    }

    #[test]
    fn firefox_fallback_without_profiles_ini_and_clean() {
        let f = fixture();
        let (profile, local) = firefox_profile(&f, "wxyz.default");
        // A folder without either database is not a profile.
        std::fs::create_dir_all(profile.parent().expect("parent").join("empty.folder"))
            .expect("dir");
        // A folder named cache2 that does not look like the cache.
        write_file(&profile.join("cache2").join("notes.txt"), b"x");
        let scan = scan(&f);
        let browser = &scan.browsers[0];
        assert_eq!(browser.profiles.len(), 1);
        let p = &browser.profiles[0];
        assert_eq!(p.name, "wxyz.default");
        let results = clean(&f, browser, p, &ALL);
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| r.outcome == DbOutcome::Cleaned));
        assert_eq!(results[0].bytes_freed, 750);
        assert_eq!(results[1].removed, 2);
        assert!(local.join("cache2").is_dir());
        assert!(!local.join("cache2").join("index").exists());
        assert!(!local.join("cache2").join("entries").exists());
        // B-01: every other file of the profile is untouched.
        assert_eq!(
            std::fs::read(profile.join("places.sqlite")).expect("read"),
            b"bookmarks live here"
        );
        assert!(profile.join("logins.json").is_file());
        assert!(profile.join("cache2").join("notes.txt").is_file());
        assert!(local.join("startupCache").join("startup.bin").is_file());
    }

    #[test]
    fn b30_a_held_parent_lock_means_running() {
        let f = fixture();
        let (profile, local) = firefox_profile(&f, "wxyz.default");
        write_file(&profile.join("parent.lock"), b"");
        assert_eq!(
            scan(&f).browsers[0].running,
            None,
            "the file alone means nothing"
        );
        let held = std::fs::OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(profile.join("parent.lock"))
            .expect("hold");
        let running = scan(&f);
        let browser = &running.browsers[0];
        assert_eq!(browser.running.as_deref(), Some("Mozilla Firefox"));
        let results = clean(&f, browser, &browser.profiles[0], &ALL);
        assert!(results.iter().all(|r| r.outcome == DbOutcome::SkippedInUse));
        assert!(local.join("cache2").join("index").is_file());
        drop(held);
    }

    #[test]
    fn b51_sites_with_cookies_across_profiles() {
        let f = fixture();
        chromium_profile(&chrome_dir(&f), "Default");
        firefox_profile(&f, "wxyz.default");
        let sites = cookie_sites(&f.env);
        assert!(sites.running_browsers.is_empty());
        let get = |host: &str| {
            sites
                .sites
                .iter()
                .find(|s| s.host == host)
                .unwrap_or_else(|| panic!("{host}"))
        };
        // ".example.com" and "example.com" in Chrome plus ".example.com" in
        // Firefox are one site.
        assert_eq!(
            (get("example.com").cookies, get("example.com").kept),
            (3, true)
        );
        assert!(get("www.example.com").kept);
        assert_eq!(
            (get("tracker.test").cookies, get("tracker.test").kept),
            (3, false)
        );
        assert!(!get("notexample.com").kept);
        assert!(
            get("shop.example.org")
                .host
                .chars()
                .all(|c| !c.is_uppercase())
        );
        let mut sorted = sites.sites.clone();
        sorted.sort_by(|a, b| a.host.cmp(&b.host));
        assert_eq!(sorted, sites.sites);
    }

    #[test]
    fn profiles_ini_parsing() {
        let text = "\u{feff}; comment\n[Profile0]\nName=one\nIsRelative=1\nPath=Profiles/one\n\
                    [ProfileX]\nPath=Profiles/x\n[Profile12]\nIsRelative=0\nPath=D:\\ff\\two\n\
                    [Profile3]\nName=no path\n[Install1]\nPath=Profiles/install\n";
        let parsed = parse_profiles_ini(text);
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed[0],
            IniProfile {
                name: Some("one".into()),
                is_relative: true,
                path: "Profiles/one".into()
            }
        );
        assert_eq!(
            parsed[1],
            IniProfile {
                name: None,
                is_relative: false,
                path: "D:\\ff\\two".into()
            }
        );
        assert_eq!(
            relative_parts("Profiles/a.b"),
            Some(vec!["Profiles", "a.b"])
        );
        assert_eq!(relative_parts("Profiles\\a"), Some(vec!["Profiles", "a"]));
        for bad in ["../x", "a/../b", "/abs", "C:/x", "a//b", ""] {
            assert_eq!(relative_parts(bad), None, "{bad}");
        }
    }
}
