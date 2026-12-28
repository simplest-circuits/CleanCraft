//! Shared tests: "does a target exist?" (T-01..T-05) and "which executable
//! does a command line start?" (X-01..X-04).
//!
//! Used by the registry (section 5), shortcut (section 6) and program
//! (section 7) features. Only the answer `Missing` can ever lead to an item
//! being offered; everything uncertain is `Unknown`.
//!
//! All questions to Windows go through [`PathEnvironment`], so the rules can
//! be tested with drive layouts this PC does not have.

use serde::Serialize;

use super::common::is_drive_path;
use super::win;

/// Result of the target test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TargetState {
    /// The path exists.
    Exists,
    /// The path is on a present, fixed drive and does not exist.
    Missing,
    /// Anything else: network or removable drive, unexpanded variable,
    /// relative path, unreadable location.
    Unknown,
}

/// `DRIVE_FIXED`, the only drive type on which a target can be `Missing`
/// (T-03).
const DRIVE_FIXED: u32 = 3;

/// The questions the target test asks Windows.
pub trait PathEnvironment {
    /// `ExpandEnvironmentStringsW` (T-01). `None` if the call fails.
    fn expand(&self, text: &str) -> Option<String>;
    /// `PathIsNetworkPathW` (T-02).
    fn is_network_path(&self, path: &str) -> bool;
    /// `GetLogicalDrives` (T-03).
    fn logical_drives(&self) -> u32;
    /// `GetDriveTypeW` for a root like `C:\` (T-03).
    fn drive_type(&self, root: &str) -> u32;
    /// `GetFileAttributesW`: attributes or the error code (T-04).
    fn attributes(&self, path: &str) -> Result<u32, u32>;
    /// `%windir%\System32` (T-05).
    fn system32_dir(&self) -> Option<String>;
    /// `GetSystemWow64DirectoryW` (T-05).
    fn system_wow64_dir(&self) -> Option<String>;
}

/// The real Windows answers.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPaths;

impl PathEnvironment for SystemPaths {
    fn expand(&self, text: &str) -> Option<String> {
        win::sys::expand_env(text).ok()
    }
    fn is_network_path(&self, path: &str) -> bool {
        win::sys::is_network_path(path)
    }
    fn logical_drives(&self) -> u32 {
        win::fs::logical_drives()
    }
    fn drive_type(&self, root: &str) -> u32 {
        win::fs::drive_type(root)
    }
    fn attributes(&self, path: &str) -> Result<u32, u32> {
        win::fs::attributes_plain(path)
    }
    fn system32_dir(&self) -> Option<String> {
        win::sys::system_directory()
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }
    fn system_wow64_dir(&self) -> Option<String> {
        win::sys::system_wow64_directory()
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }
}

/// True if the text still contains a `%name%` pair (T-01).
fn has_unexpanded_reference(text: &str) -> bool {
    let mut parts = text.split('%');
    // Text before the first '%' is never a variable name.
    let _ = parts.next();
    let segments: Vec<&str> = parts.collect();
    // With n '%' signs there are n segments after the first; a pair exists
    // when a segment that is followed by another '%' is a non-empty name.
    segments
        .iter()
        .take(segments.len().saturating_sub(1))
        .any(|name| !name.is_empty())
}

/// Rules T-02..T-04 for an already expanded path.
fn expanded_state(env: &dyn PathEnvironment, path: &str) -> TargetState {
    // T-02
    if !is_drive_path(path) || env.is_network_path(path) {
        return TargetState::Unknown;
    }
    // T-03
    let Some(letter) = path.chars().next().map(|c| c.to_ascii_uppercase()) else {
        return TargetState::Unknown;
    };
    let bit = (letter as u32).wrapping_sub('A' as u32);
    if bit >= 26 || env.logical_drives() & (1 << bit) == 0 {
        return TargetState::Unknown;
    }
    if env.drive_type(&format!("{letter}:\\")) != DRIVE_FIXED {
        return TargetState::Unknown;
    }
    // T-04
    match env.attributes(path) {
        Ok(_) => TargetState::Exists,
        Err(win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND) => TargetState::Missing,
        Err(_) => TargetState::Unknown,
    }
}

/// Rule T-05: for a path under `%windir%\System32` read from the 32-bit
/// registry view, the same relative path under the WOW64 directory.
fn wow64_twin(env: &dyn PathEnvironment, path: &str) -> Option<String> {
    let system32 = env.system32_dir()?;
    let wow64 = env.system_wow64_dir()?;
    let lower_path = path.to_lowercase();
    let lower_sys = system32.trim_end_matches('\\').to_lowercase();
    let rest = lower_path.strip_prefix(&lower_sys)?;
    if !rest.starts_with('\\') {
        return None;
    }
    // `rest` has the same byte length as the tail of `path` only for ASCII
    // folders; take the tail by character count to stay correct otherwise.
    let skip = lower_sys.chars().count();
    let tail: String = path.chars().skip(skip).collect();
    Some(format!("{}{}", wow64.trim_end_matches('\\'), tail))
}

/// The target test of section 1.3 for an expanded path.
fn state_of_expanded(env: &dyn PathEnvironment, path: &str, from_32bit_view: bool) -> TargetState {
    let state = expanded_state(env, path);
    if state == TargetState::Missing
        && from_32bit_view
        && let Some(twin) = wow64_twin(env, path)
    {
        return match expanded_state(env, &twin) {
            TargetState::Missing => TargetState::Missing,
            TargetState::Exists => TargetState::Exists,
            TargetState::Unknown => TargetState::Unknown,
        };
    }
    state
}

/// The target test (T-01..T-05). `from_32bit_view` is set for entries read
/// from the 32-bit registry view (R-06).
pub fn target_state(env: &dyn PathEnvironment, path: &str, from_32bit_view: bool) -> TargetState {
    // T-01
    let Some(expanded) = env.expand(path) else {
        return TargetState::Unknown;
    };
    if expanded.is_empty() || has_unexpanded_reference(&expanded) {
        return TargetState::Unknown;
    }
    state_of_expanded(env, &expanded, from_32bit_view)
}

/// File names of host programs (X-03): the real target is in their
/// arguments, which CleanCraft does not interpret.
const HOST_PROGRAMS: [&str; 12] = [
    "rundll32.exe",
    "msiexec.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wscript.exe",
    "cscript.exe",
    "regsvr32.exe",
    "mshta.exe",
    "explorer.exe",
    "dllhost.exe",
    "conhost.exe",
];

fn file_name_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn is_host_program(path: &str) -> bool {
    let name = file_name_of(path).to_lowercase();
    HOST_PROGRAMS.contains(&name.as_str())
}

fn has_extension(path: &str) -> bool {
    file_name_of(path).contains('.')
}

/// True if the text ends like the name of a file: a dot followed by two to
/// four letters or digits, at least one of them a letter (`.exe`, `.bat`,
/// `.msi`; not the `.5` of "Tools v1.5"). Used only to choose which reading
/// of a missing unquoted command line is named in a message.
fn ends_like_a_file_name(path: &str) -> bool {
    let Some((stem, extension)) = file_name_of(path).rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (2..=4).contains(&extension.len())
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
        && extension.chars().any(|c| c.is_ascii_alphabetic())
}

/// What the command-line rules found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandTarget {
    /// Whether the executable exists.
    pub state: TargetState,
    /// The executable path the state refers to. For `Exists`: the candidate
    /// that exists. For `Missing`: the reading to name in a message. A
    /// quoted command line has one reading. An unquoted one with spaces has
    /// several (X-02), none of which exists; named is the shortest reading
    /// that ends like a file name (`C:\Old Stuff\tool.exe` for
    /// `C:\Old Stuff\tool.exe /s`, not the prefix `C:\Old`), or the whole
    /// command line if no reading does. `None` for `Unknown`.
    pub executable: Option<String>,
    /// The rest of the command line after the executable (arguments), with
    /// leading white space removed. Empty when unknown.
    pub arguments: String,
    /// True if the executable was written in quotation marks.
    pub quoted: bool,
}

impl CommandTarget {
    fn unknown() -> CommandTarget {
        CommandTarget {
            state: TargetState::Unknown,
            executable: None,
            arguments: String::new(),
            quoted: false,
        }
    }
}

/// Rules X-01, X-02 and X-04 (and X-03 when `apply_host_rule` is set): finds
/// the executable a command line starts and tests whether it exists.
pub fn command_target(
    env: &dyn PathEnvironment,
    command_line: &str,
    from_32bit_view: bool,
    apply_host_rule: bool,
) -> CommandTarget {
    // T-01 on the whole string first.
    let Some(expanded) = env.expand(command_line) else {
        return CommandTarget::unknown();
    };
    // X-01
    let text = expanded.trim_start();
    if text.is_empty() {
        return CommandTarget::unknown();
    }
    if let Some(rest) = text.strip_prefix('"') {
        let Some(end) = rest.find('"') else {
            return CommandTarget::unknown();
        };
        let exe = rest.get(..end).unwrap_or_default();
        let arguments = rest
            .get(end + 1..)
            .unwrap_or_default()
            .trim_start()
            .to_owned();
        // X-04, T-01
        if !is_drive_path(exe) || has_unexpanded_reference(exe) {
            return CommandTarget::unknown();
        }
        if apply_host_rule && is_host_program(exe) {
            return CommandTarget::unknown();
        }
        let state = state_of_expanded(env, exe, from_32bit_view);
        return CommandTarget {
            state,
            executable: (state != TargetState::Unknown).then(|| exe.to_owned()),
            arguments,
            quoted: true,
        };
    }
    // X-04
    if !is_drive_path(text) {
        return CommandTarget::unknown();
    }
    // X-02: up to the first space, the second space, …, the whole string.
    let mut ends: Vec<usize> = text.match_indices(' ').map(|(i, _)| i).collect();
    ends.push(text.len());
    let mut all_missing = true;
    let mut any_candidate = false;
    // The reading named in a message when every candidate is missing.
    let mut named: Option<(String, String)> = None;
    for end in ends {
        let base = text.get(..end).unwrap_or_default();
        if base.trim_end().len() != base.len() && end != text.len() {
            // Two spaces in a row: the candidate equals the previous one.
            continue;
        }
        let arguments = text.get(end..).unwrap_or_default().trim_start().to_owned();
        if named.is_none() && ends_like_a_file_name(base) {
            named = Some((base.to_owned(), arguments.clone()));
        }
        let mut candidates = vec![base.to_owned()];
        if !has_extension(base) {
            candidates.push(format!("{base}.exe"));
        }
        for candidate in candidates {
            if has_unexpanded_reference(&candidate) {
                all_missing = false;
                continue;
            }
            if apply_host_rule && is_host_program(&candidate) {
                return CommandTarget::unknown();
            }
            any_candidate = true;
            match state_of_expanded(env, &candidate, from_32bit_view) {
                TargetState::Exists => {
                    return CommandTarget {
                        state: TargetState::Exists,
                        executable: Some(candidate),
                        arguments,
                        quoted: false,
                    };
                }
                TargetState::Missing => {}
                TargetState::Unknown => all_missing = false,
            }
        }
    }
    if !(all_missing && any_candidate) {
        return CommandTarget::unknown();
    }
    let (executable, arguments) =
        named.unwrap_or_else(|| (text.trim_end().to_owned(), String::new()));
    CommandTarget {
        state: TargetState::Missing,
        executable: Some(executable),
        arguments,
        quoted: false,
    }
}

/// The command-line test as the registry rules use it (X-01..X-04).
pub fn command_state(
    env: &dyn PathEnvironment,
    command_line: &str,
    from_32bit_view: bool,
) -> TargetState {
    command_target(env, command_line, from_32bit_view, true).state
}

#[cfg(test)]
pub mod fake {
    //! A scripted [`PathEnvironment`] for tests.
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// Drives, files and variables that exist only in the test.
    #[derive(Default)]
    pub struct FakePaths {
        pub vars: HashMap<String, String>,
        /// Drive letter → drive type.
        pub drives: HashMap<char, u32>,
        /// Lower-cased paths that exist.
        pub existing: HashSet<String>,
        /// Lower-cased paths that fail with this error code.
        pub errors: HashMap<String, u32>,
        pub network: HashSet<String>,
        pub system32: Option<String>,
        pub wow64: Option<String>,
    }

    impl FakePaths {
        /// One fixed drive `C:`.
        pub fn with_c() -> FakePaths {
            let mut f = FakePaths::default();
            f.drives.insert('C', DRIVE_FIXED);
            f
        }
        pub fn add(&mut self, path: &str) -> &mut Self {
            self.existing.insert(path.to_lowercase());
            self
        }
    }

    impl PathEnvironment for FakePaths {
        fn expand(&self, text: &str) -> Option<String> {
            let mut out = text.to_owned();
            for (k, v) in &self.vars {
                out = out.replace(&format!("%{k}%"), v);
            }
            Some(out)
        }
        fn is_network_path(&self, path: &str) -> bool {
            self.network.contains(&path.to_lowercase())
        }
        fn logical_drives(&self) -> u32 {
            self.drives
                .keys()
                .fold(0, |m, c| m | (1 << (*c as u32 - 'A' as u32)))
        }
        fn drive_type(&self, root: &str) -> u32 {
            root.chars()
                .next()
                .and_then(|c| self.drives.get(&c.to_ascii_uppercase()).copied())
                .unwrap_or(1)
        }
        fn attributes(&self, path: &str) -> Result<u32, u32> {
            let p = path.to_lowercase();
            if let Some(code) = self.errors.get(&p) {
                return Err(*code);
            }
            if self.existing.contains(&p) {
                Ok(0x20)
            } else {
                Err(2)
            }
        }
        fn system32_dir(&self) -> Option<String> {
            self.system32.clone()
        }
        fn system_wow64_dir(&self) -> Option<String> {
            self.wow64.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakePaths;
    use super::*;
    use crate::engine::testutil::{TempDir, write_file};

    #[test]
    fn t01_unexpanded_reference_is_unknown() {
        let mut env = FakePaths::with_c();
        env.vars.insert("TOOLS".into(), r"C:\Tools".into());
        env.add(r"C:\Tools\a.exe");
        assert_eq!(
            target_state(&env, r"%TOOLS%\a.exe", false),
            TargetState::Exists
        );
        assert_eq!(
            target_state(&env, r"%TOOLS%\gone.exe", false),
            TargetState::Missing
        );
        assert_eq!(
            target_state(&env, r"%NOPE%\a.exe", false),
            TargetState::Unknown
        );
        assert_eq!(
            target_state(&env, r"C:\x\%NOPE%\a.exe", false),
            TargetState::Unknown
        );
        // A single percent sign is not a reference.
        assert_eq!(
            target_state(&env, r"C:\100% done.exe", false),
            TargetState::Missing
        );
        assert_eq!(target_state(&env, "", false), TargetState::Unknown);
    }

    #[test]
    fn t02_only_drive_letter_paths_can_be_missing() {
        let mut env = FakePaths::with_c();
        env.network.insert(r"c:\mapped\x.exe".into());
        for p in [
            r"\\server\share\x.exe",
            "x.exe",
            r"tools\x.exe",
            r"\x.exe",
            r"C:x.exe",
        ] {
            assert_eq!(target_state(&env, p, false), TargetState::Unknown, "{p}");
        }
        assert_eq!(
            target_state(&env, r"C:\mapped\x.exe", false),
            TargetState::Unknown
        );
    }

    #[test]
    fn t03_absent_and_non_fixed_drives_are_unknown() {
        let mut env = FakePaths::with_c();
        // Removable, remote, optical, RAM disk, unknown, no root.
        for (letter, kind) in [('E', 2), ('F', 4), ('G', 5), ('H', 6), ('I', 0), ('J', 1)] {
            env.drives.insert(letter, kind);
            assert_eq!(
                target_state(&env, &format!(r"{letter}:\gone.exe"), false),
                TargetState::Unknown,
                "drive type {kind}"
            );
        }
        // Drive letter not present at all.
        assert_eq!(
            target_state(&env, r"Z:\gone.exe", false),
            TargetState::Unknown
        );
        assert_eq!(
            target_state(&env, r"C:\gone.exe", false),
            TargetState::Missing
        );
    }

    #[test]
    fn t04_only_not_found_errors_mean_missing() {
        let mut env = FakePaths::with_c();
        env.errors.insert(r"c:\denied\x.exe".into(), 5);
        env.errors.insert(r"c:\notready\x.exe".into(), 21);
        env.errors.insert(r"c:\nopath\x.exe".into(), 3);
        assert_eq!(
            target_state(&env, r"C:\denied\x.exe", false),
            TargetState::Unknown
        );
        assert_eq!(
            target_state(&env, r"C:\notready\x.exe", false),
            TargetState::Unknown
        );
        assert_eq!(
            target_state(&env, r"C:\nopath\x.exe", false),
            TargetState::Missing
        );
    }

    #[test]
    fn t05_system32_is_also_checked_in_the_wow64_folder() {
        let mut env = FakePaths::with_c();
        env.system32 = Some(r"C:\Windows\System32".into());
        env.wow64 = Some(r"C:\Windows\SysWOW64".into());
        env.add(r"C:\Windows\SysWOW64\only32.dll");
        let p = r"C:\WINDOWS\system32\only32.dll";
        assert_eq!(target_state(&env, p, true), TargetState::Exists);
        // The 64-bit view does not get the second look.
        assert_eq!(target_state(&env, p, false), TargetState::Missing);
        assert_eq!(
            target_state(&env, r"C:\Windows\System32\neither.dll", true),
            TargetState::Missing
        );
        // A folder that merely starts with the same letters is not System32.
        assert_eq!(
            target_state(&env, r"C:\Windows\System32x\only32.dll", true),
            TargetState::Missing
        );
    }

    #[test]
    fn x01_quoted_executable() {
        let mut env = FakePaths::with_c();
        env.add(r"C:\Program Files\App\app.exe");
        let t = command_target(
            &env,
            r#"  "C:\Program Files\App\app.exe" --start"#,
            false,
            true,
        );
        assert_eq!(t.state, TargetState::Exists);
        assert_eq!(
            t.executable.as_deref(),
            Some(r"C:\Program Files\App\app.exe")
        );
        assert_eq!(t.arguments, "--start");
        assert!(t.quoted);
        assert_eq!(
            command_state(&env, r#""C:\Program Files\Gone\app.exe" /x"#, false),
            TargetState::Missing
        );
        // No closing quotation mark.
        assert_eq!(
            command_state(&env, r#""C:\Program Files\App\app.exe"#, false),
            TargetState::Unknown
        );
    }

    #[test]
    fn x02_unquoted_candidates_in_documented_order() {
        let mut env = FakePaths::with_c();
        env.add(r"C:\Program Files\My App\tool.exe");
        // Found at the third candidate, with ".exe" appended.
        let t = command_target(&env, r"C:\Program Files\My App\tool /quiet", false, true);
        assert_eq!(t.state, TargetState::Exists);
        assert_eq!(
            t.executable.as_deref(),
            Some(r"C:\Program Files\My App\tool.exe")
        );
        assert_eq!(t.arguments, "/quiet");
        assert!(!t.quoted);
        // Every candidate missing.
        let t = command_target(&env, r"C:\Old Stuff\gone.exe /s", false, true);
        assert_eq!(t.state, TargetState::Missing);
        // The reading named is the one a person recognises, not the prefix
        // up to the first space.
        assert_eq!(t.executable.as_deref(), Some(r"C:\Old Stuff\gone.exe"));
        assert_eq!(t.arguments, "/s");
        // An earlier candidate that exists wins even if it is a folder-like
        // prefix: nothing is flagged then.
        env.add(r"C:\Old.exe");
        assert_eq!(
            command_state(&env, r"C:\Old Stuff\gone.exe /s", false),
            TargetState::Exists
        );
        // One candidate unknown: the command is unknown, not missing.
        let mut env = FakePaths::with_c();
        env.errors.insert(r"c:\a.exe".into(), 5);
        assert_eq!(
            command_state(&env, r"C:\a b\c.exe", false),
            TargetState::Unknown
        );
    }

    #[test]
    fn x02_unquoted_path_with_spaces_that_exists_is_never_missing() {
        let mut env = FakePaths::with_c();
        env.add(r"C:\Program Files\Sample Player\player helper.exe");
        // Spaces in two folders and in the file name, arguments after it:
        // the earlier readings are missing, a later one exists.
        for command in [
            r"C:\Program Files\Sample Player\player helper.exe",
            r"C:\Program Files\Sample Player\player helper.exe /background",
            r"C:\Program Files\Sample Player\player helper /background --port 7",
            r"  C:\Program Files\Sample Player\player helper.exe  /background",
        ] {
            let t = command_target(&env, command, false, true);
            assert_eq!(t.state, TargetState::Exists, "{command}");
            assert_eq!(
                t.executable.as_deref(),
                Some(r"C:\Program Files\Sample Player\player helper.exe"),
                "{command}"
            );
        }
    }

    #[test]
    fn x02_missing_unquoted_command_names_a_recognisable_reading() {
        let env = FakePaths::with_c();
        let named = |command: &str| {
            let t = command_target(&env, command, false, true);
            assert_eq!(t.state, TargetState::Missing, "{command}");
            t.executable.unwrap_or_default()
        };
        assert_eq!(
            named(r"C:\Programs\Removed Player\player-helper.exe /background"),
            r"C:\Programs\Removed Player\player-helper.exe"
        );
        // The version number of a folder is not a file extension.
        assert_eq!(
            named(r"C:\Tools v1.5 beta\run.cmd /x"),
            r"C:\Tools v1.5 beta\run.cmd"
        );
        // No reading ends like a file name: the whole command line is named.
        assert_eq!(
            named(r"C:\Old Stuff\My Tool\start /quiet"),
            r"C:\Old Stuff\My Tool\start /quiet"
        );
        // One reading only.
        assert_eq!(named(r"C:\gone.exe"), r"C:\gone.exe");
        assert!(ends_like_a_file_name(r"C:\a b\tool.exe"));
        assert!(!ends_like_a_file_name(r"C:\Tools v1.5"));
        assert!(!ends_like_a_file_name(r"C:\a.b\tool"));
        assert!(!ends_like_a_file_name(r"C:\folder\.exe"));
    }

    #[test]
    fn x03_host_programs_are_unknown() {
        let env = FakePaths::with_c();
        for host in HOST_PROGRAMS {
            let quoted = format!(r#""C:\Windows\System32\{host}" something"#);
            assert_eq!(
                command_state(&env, &quoted, false),
                TargetState::Unknown,
                "{host}"
            );
            let unquoted = format!(r"C:\Windows\System32\{} something", host.to_uppercase());
            assert_eq!(
                command_state(&env, &unquoted, false),
                TargetState::Unknown,
                "{host}"
            );
        }
        // Without an extension the ".exe" candidate is the host.
        assert_eq!(
            command_state(&env, r"C:\Windows\System32\rundll32 x.dll,Run", false),
            TargetState::Unknown
        );
        // For starting an uninstaller the host rule does not apply (P-05).
        let t = command_target(
            &env,
            r#""C:\Windows\System32\msiexec.exe" /x"#,
            false,
            false,
        );
        assert_eq!(t.state, TargetState::Missing);
    }

    #[test]
    fn x04_empty_and_non_path_commands_are_unknown() {
        let env = FakePaths::with_c();
        for cmd in [
            "",
            "   ",
            "notepad.exe",
            "tool /x",
            r#""tool.exe" /x"#,
            r"\\srv\s\t.exe",
        ] {
            assert_eq!(
                command_state(&env, cmd, false),
                TargetState::Unknown,
                "{cmd:?}"
            );
        }
    }

    #[test]
    fn real_windows_answers_on_a_fixture() {
        let tmp = TempDir::new("target");
        let file = tmp.path().join("present.exe");
        write_file(&file, b"x");
        let env = SystemPaths;
        let present = file.to_string_lossy().into_owned();
        let absent = tmp.path().join("absent.exe").to_string_lossy().into_owned();
        // The fixture drive is fixed on developer PCs and CI runners; if it
        // is not, both answers must be Unknown, never Missing.
        let fixed = env.drive_type(&present[..3]) == DRIVE_FIXED;
        if fixed {
            assert_eq!(target_state(&env, &present, false), TargetState::Exists);
            assert_eq!(target_state(&env, &absent, false), TargetState::Missing);
            assert_eq!(
                command_state(&env, &format!("\"{absent}\" /x"), false),
                TargetState::Missing
            );
        } else {
            assert_eq!(target_state(&env, &absent, false), TargetState::Unknown);
        }
        assert_eq!(
            target_state(&env, r"%CLEANCRAFT_UNDEFINED_VARIABLE%\x.exe", false),
            TargetState::Unknown
        );
    }
}
