//! Installed programs (section 7).
//!
//! Implements P-01..P-03 (the list and its columns), P-04 (when "Uninstall…"
//! is disabled), P-05 (starting the program's own uninstaller) and P-06 (no
//! silent or forced switches, nothing deleted by CleanCraft, one uninstaller
//! at a time).
//!
//! P-05 is amended for 0.2.0 by ArtCraft's rules for starting processes
//! (`standards/processes.md` in storytold/craft-contrib; see "Amendments" at
//! the end of the specification):
//!
//! - rule 1: an uninstall command whose program is a script host or a proxy
//!   loader ([`SCRIPT_HOSTS`]) is never started;
//! - rule 2: an uninstall command that carries an encoded command is never
//!   started;
//! - rule 3: CleanCraft never starts a program with elevated rights, except
//!   `msiexec.exe`. An uninstaller for which Windows reports that elevation
//!   is required is not started (there is no `runas`), and while CleanCraft
//!   itself runs elevated only `msiexec.exe` is started;
//! - rule 4: `msiexec.exe` is started by its full path from
//!   `FOLDERID_System`.
//!
//! The registry roots, the Windows Installer queries and the process start
//! come in through [`ProgramsEnv`] and [`Launcher`]; the real ones are
//! passed only by [`crate::engine::system`]. No test starts a process.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::Serialize;

use super::registry::roots::{LogicalHive, RegRoots, RegView};
use super::target::{PathEnvironment, TargetState, command_target};
use super::win;
use super::win::msi::MsiProduct;
use super::win::registry::{REG_DWORD, REG_EXPAND_SZ, REG_SZ, RawValue};

/// The note under the table.
pub const NOTE: &str = "CleanCraft starts the program's own uninstaller. It does not remove programs itself and does not search for leftovers.";

/// Where a program can be removed when CleanCraft does not start its
/// uninstaller. Ends every such reason.
pub const SETTINGS_HINT: &str =
    "To remove this program, use Windows Settings > Apps > Installed apps.";

/// Script hosts and proxy loaders that are never started (rule 1 of
/// ArtCraft's process rules), by file name without `.exe`.
pub const SCRIPT_HOSTS: [&str; 8] = [
    "powershell",
    "pwsh",
    "cmd",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
];

/// The script host a program path names, as `name.exe`, if it is one.
fn script_host_name(program: &str) -> Option<String> {
    let name = program
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(program)
        .trim()
        .to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    SCRIPT_HOSTS.contains(&stem).then(|| format!("{stem}.exe"))
}

/// The first word of a command line: the text in the leading quotation
/// marks, or the text up to the first white space.
fn first_word(command_line: &str) -> &str {
    let text = command_line.trim_start();
    match text.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or_default(),
        None => text.split_whitespace().next().unwrap_or_default(),
    }
}

/// True if the arguments carry the switch that hands a script host an
/// encoded command (`-EncodedCommand` or one of its documented short forms
/// from `-enc` on), with `-` or `/` in front.
fn carries_encoded_command(arguments: &str) -> bool {
    arguments.split_whitespace().any(|word| {
        let Some(switch) = word.strip_prefix(['-', '/']) else {
            return false;
        };
        let switch = switch.to_lowercase();
        switch.len() >= 3 && "encodedcommand".starts_with(&switch)
    })
}

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

/// The Windows Installer questions of P-01 and P-05.
pub trait MsiSource {
    /// The per-user products of the current user (P-01).
    fn user_products(&self) -> Vec<MsiProduct>;
    /// True if `MsiEnumProductsExW` reports this product code (P-05).
    fn is_known_product(&self, product_code: &str) -> bool;
}

/// What the program list needs to know about the PC.
pub struct ProgramsEnv<'a> {
    /// The registry roots.
    pub roots: &'a RegRoots,
    /// The file-system questions of T-01..T-05.
    pub paths: &'a dyn PathEnvironment,
    /// Windows Installer.
    pub msi: &'a dyn MsiSource,
    /// `FOLDERID_System`; `msiexec.exe` is started from here by full path.
    pub system_dir: &'a Path,
    /// Whether CleanCraft itself runs elevated (G-03). A program started by
    /// an elevated process is elevated too, so only `msiexec.exe` is
    /// started then.
    pub elevated: bool,
}

/// How a program is uninstalled (P-05).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum UninstallMethod {
    /// A Windows Installer product: `msiexec.exe /x {ProductCode}`.
    WindowsInstaller {
        /// The product code in braces.
        product_code: String,
    },
    /// The entry's `UninstallString`.
    Command {
        /// The string as stored.
        uninstall_string: String,
        /// True if it was read from the 32-bit registry view (T-05).
        from_32bit_view: bool,
    },
    /// "Uninstall…" is disabled (P-04); the text is the tooltip.
    Disabled(String),
}

/// One row of the program table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Program {
    /// `DisplayName`.
    pub name: String,
    /// `Publisher`.
    pub publisher: Option<String>,
    /// `DisplayVersion`.
    pub version: Option<String>,
    /// `InstallDate`, when it is a valid `YYYYMMDD` date. Serialized as
    /// `YYYY-MM-DD`.
    #[serde(serialize_with = "serialize_date")]
    pub install_date: Option<NaiveDate>,
    /// `EstimatedSize` in kilobytes, where known.
    pub size_kb: Option<u64>,
    /// How "Uninstall…" works for this row.
    pub uninstall: UninstallMethod,
}

fn serialize_date<S: serde::Serializer>(
    date: &Option<NaiveDate>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => serializer.serialize_some(&date.format("%Y-%m-%d").to_string()),
        None => serializer.serialize_none(),
    }
}

impl Program {
    /// False when the "Uninstall…" action is disabled (P-04).
    pub fn can_uninstall(&self) -> bool {
        !matches!(self.uninstall, UninstallMethod::Disabled(_))
    }
}

fn text(value: Option<RawValue>) -> Option<String> {
    let value = value?;
    if value.kind != REG_SZ && value.kind != REG_EXPAND_SZ {
        return None;
    }
    value
        .as_string()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn number(value: Option<RawValue>) -> Option<u32> {
    value.filter(|v| v.kind == REG_DWORD)?.as_u32()
}

fn parse_date(raw: Option<String>) -> Option<NaiveDate> {
    let raw = raw?;
    if raw.len() != 8 || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    NaiveDate::parse_from_str(&raw, "%Y%m%d").ok()
}

/// A product code: `{8-4-4-4-12}` hexadecimal digits in braces.
pub fn is_product_code(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 38
        && bytes.iter().enumerate().all(|(i, b)| match i {
            0 => *b == b'{',
            37 => *b == b'}',
            9 | 14 | 19 | 24 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn machine_program(env: &ProgramsEnv<'_>, view: RegView, key_name: &str) -> Option<Program> {
    let key = env
        .roots
        .base(LogicalHive::Hklm)
        .open_read(&format!("{UNINSTALL}\\{key_name}"), view.win())
        .ok()?;
    let get = |name: &str| key.value(name).ok().flatten();
    // P-03: entries without a DisplayName are not shown.
    let name = text(get("DisplayName"))?;
    let uninstall_string = text(get("UninstallString"));
    let is_msi = is_product_code(key_name) && env.msi.is_known_product(key_name);
    // P-04
    let uninstall = if number(get("NoRemove")) == Some(1) {
        UninstallMethod::Disabled(String::from(
            "The author of this program has disabled its removal.",
        ))
    } else if is_msi {
        UninstallMethod::WindowsInstaller {
            product_code: key_name.to_owned(),
        }
    } else if let Some(uninstall_string) = uninstall_string {
        UninstallMethod::Command {
            uninstall_string,
            from_32bit_view: view.is_32bit(),
        }
    } else {
        UninstallMethod::Disabled(String::from("This entry names no uninstaller."))
    };
    Some(Program {
        name,
        publisher: text(get("Publisher")),
        version: text(get("DisplayVersion")),
        install_date: parse_date(text(get("InstallDate"))),
        size_kb: number(get("EstimatedSize")).map(u64::from),
        uninstall,
    })
}

/// Reads the list of installed programs (P-01..P-04), sorted by name.
pub fn list_programs(env: &ProgramsEnv<'_>) -> Vec<Program> {
    let mut programs: Vec<Program> = Vec::new();
    for view in [RegView::Bit64, RegView::Bit32] {
        let names = env
            .roots
            .base(LogicalHive::Hklm)
            .open_read(UNINSTALL, view.win())
            .and_then(|key| key.subkey_names())
            .unwrap_or_default();
        for key_name in names {
            let Some(program) = machine_program(env, view, &key_name) else {
                continue;
            };
            // P-02: the same DisplayName and DisplayVersion from both views
            // is shown once.
            let known = programs
                .iter()
                .any(|p| p.name == program.name && p.version == program.version);
            if !(view.is_32bit() && known) {
                programs.push(program);
            }
        }
    }
    for product in env.msi.user_products() {
        // P-03
        let Some(name) = product.name.filter(|n| !n.trim().is_empty()) else {
            continue;
        };
        let uninstall = if is_product_code(&product.product_code) {
            UninstallMethod::WindowsInstaller {
                product_code: product.product_code,
            }
        } else {
            UninstallMethod::Disabled(String::from("This entry names no uninstaller."))
        };
        programs.push(Program {
            name,
            publisher: product.publisher,
            version: product.version,
            install_date: parse_date(product.install_date),
            size_kb: None,
            uninstall,
        });
    }
    programs.sort_by_key(|p| p.name.to_lowercase());
    programs
}

/// What will be started for a program (P-05).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UninstallPlan {
    /// The full command line for `CreateProcessW`.
    pub command_line: String,
    /// The executable the command line starts.
    pub executable: PathBuf,
    /// The arguments after the executable.
    pub arguments: String,
}

/// Why no uninstaller was started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum UninstallError {
    /// P-04: the action is disabled; the text is the tooltip.
    Disabled(String),
    /// P-05: "The uninstaller no longer exists".
    UninstallerMissing,
    /// The uninstall string does not start with a drive-letter path whose
    /// existence can be established, so nothing is started.
    CannotIdentify,
    /// P-06: another uninstaller started by CleanCraft is still running.
    AnotherRunning,
    /// The uninstall command runs through a script host or proxy loader,
    /// which is never started; the text is its file name.
    ScriptHost(String),
    /// The uninstall command carries an encoded command and is never
    /// started.
    EncodedCommand,
    /// Windows reported that the uninstaller needs elevation
    /// (`ERROR_ELEVATION_REQUIRED`). Nothing was started; CleanCraft never
    /// asks Windows to elevate a program.
    NeedsElevation,
    /// CleanCraft runs elevated and this is not a Windows Installer
    /// product, so nothing is started.
    RunningElevated,
    /// Windows refused to start it; the code is the Windows error.
    StartFailed(u32),
}

impl UninstallError {
    /// True if the reason holds for this program whenever CleanCraft runs
    /// the way it does now, so that the row stays disabled.
    pub fn is_lasting(&self) -> bool {
        !matches!(
            self,
            UninstallError::AnotherRunning | UninstallError::StartFailed(_)
        )
    }
}

impl std::fmt::Display for UninstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UninstallError::Disabled(why) => f.write_str(why),
            UninstallError::UninstallerMissing => f.write_str("The uninstaller no longer exists"),
            UninstallError::CannotIdentify => f.write_str(
                "Not available: the uninstall command of this entry does not name a program file on a local drive, so CleanCraft cannot tell which program it would start and does not start it",
            ),
            UninstallError::AnotherRunning => f.write_str("Another uninstaller is still running"),
            UninstallError::ScriptHost(host) => write!(
                f,
                "Not started: the uninstall command of this entry runs through {host}, and CleanCraft does not start script hosts or program loaders. {SETTINGS_HINT}"
            ),
            UninstallError::EncodedCommand => write!(
                f,
                "Not started: the uninstall command of this entry carries an encoded command, and CleanCraft does not start such commands. {SETTINGS_HINT}"
            ),
            UninstallError::NeedsElevation => write!(
                f,
                "Not started: Windows reports that this uninstaller needs administrator rights, and CleanCraft does not start programs with administrator rights. {SETTINGS_HINT}"
            ),
            UninstallError::RunningElevated => write!(
                f,
                "Not started: CleanCraft is running with administrator rights and then starts no uninstaller except Windows Installer. {SETTINGS_HINT}"
            ),
            UninstallError::StartFailed(code) => {
                write!(f, "The uninstaller could not be started (Windows error {code})")
            }
        }
    }
}

/// Works out what "Uninstall…" starts (P-05), without starting anything.
/// No silent or forced switch is ever added (P-06). A script host, an
/// encoded command and, while CleanCraft runs elevated, everything except
/// `msiexec.exe` are refused here, before anything could be started.
pub fn plan_uninstall(
    env: &ProgramsEnv<'_>,
    program: &Program,
) -> Result<UninstallPlan, UninstallError> {
    match &program.uninstall {
        UninstallMethod::Disabled(why) => Err(UninstallError::Disabled(why.clone())),
        UninstallMethod::WindowsInstaller { product_code } => {
            if !is_product_code(product_code) {
                return Err(UninstallError::CannotIdentify);
            }
            let executable = env.system_dir.join("msiexec.exe");
            let arguments = format!("/x {product_code}");
            Ok(UninstallPlan {
                command_line: format!("\"{}\" {arguments}", executable.display()),
                executable,
                arguments,
            })
        }
        UninstallMethod::Command {
            uninstall_string,
            from_32bit_view,
        } => {
            // X-01 and X-02; the host rule X-03 does not apply here.
            let found = command_target(env.paths, uninstall_string, *from_32bit_view, false);
            // Rule 1: the program found, or, where none can be identified,
            // the first word of the command (a bare `rundll32 …`).
            let named = match (&found.state, &found.executable) {
                (TargetState::Exists, Some(executable)) => executable.as_str(),
                _ => first_word(uninstall_string),
            };
            if let Some(host) = script_host_name(named) {
                return Err(UninstallError::ScriptHost(host));
            }
            match (found.state, found.executable) {
                (TargetState::Missing, _) => Err(UninstallError::UninstallerMissing),
                (TargetState::Exists, Some(executable)) if !executable.contains('"') => {
                    // Rule 2.
                    if carries_encoded_command(&found.arguments) {
                        return Err(UninstallError::EncodedCommand);
                    }
                    // An uninstall command that names Windows Installer
                    // itself (`MsiExec.exe /X{…}`) is started like the
                    // `/x` of a Windows Installer entry.
                    let installer = env.system_dir.join("msiexec.exe");
                    let is_installer = installer
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&executable);
                    // Rule 3: what an elevated process starts is elevated,
                    // and only Windows Installer may be.
                    if env.elevated && !is_installer {
                        return Err(UninstallError::RunningElevated);
                    }
                    let arguments = found.arguments;
                    let command_line = if is_installer {
                        // Rule 4: always by its full path, whatever the
                        // entry wrote.
                        format!("\"{}\" {arguments}", installer.display())
                            .trim_end()
                            .to_owned()
                    } else if found.quoted {
                        uninstall_string.trim_start().to_owned()
                    } else if arguments.is_empty() {
                        format!("\"{executable}\"")
                    } else {
                        // An unquoted string gets quotation marks around
                        // the executable path found.
                        format!("\"{executable}\" {arguments}")
                    };
                    Ok(UninstallPlan {
                        command_line,
                        executable: PathBuf::from(executable),
                        arguments,
                    })
                }
                _ => Err(UninstallError::CannotIdentify),
            }
        }
    }
}

/// The text for the program's row when "Uninstall…" cannot be used for it
/// (P-04, P-05): the action is disabled, the uninstaller no longer exists,
/// or its program cannot be identified. `None` when the action is
/// available. Starts nothing.
pub fn unavailable_reason(env: &ProgramsEnv<'_>, program: &Program) -> Option<String> {
    plan_uninstall(env, program).err().map(|e| e.to_string())
}

/// A started uninstaller.
pub trait RunningProcess: Send {
    /// True while the process has not ended.
    fn is_running(&self) -> bool;
}

/// Starts processes for P-05. The real implementation is
/// [`crate::engine::system::WindowsLauncher`]. There is no way to start a
/// program elevated: CleanCraft never uses the verb `runas`.
pub trait Launcher {
    /// `CreateProcessW` with `lpApplicationName = NULL`.
    fn create_process(&self, command_line: &str) -> Result<Box<dyn RunningProcess>, u32>;
}

/// Keeps track of the one uninstaller CleanCraft may have running (P-06).
#[derive(Default)]
pub struct Uninstaller {
    current: Option<Box<dyn RunningProcess>>,
}

impl Uninstaller {
    /// Nothing running.
    pub fn new() -> Uninstaller {
        Uninstaller::default()
    }

    /// True while the uninstaller started last is still running; the row
    /// then shows "uninstaller running". When this turns false, read the
    /// program list again.
    pub fn is_running(&self) -> bool {
        self.current.as_ref().is_some_and(|p| p.is_running())
    }

    /// Starts the uninstaller of `program` (after the user confirmed "Start
    /// the uninstaller of <name>?"). If `CreateProcessW` reports that
    /// elevation is required, nothing is started and the answer is
    /// [`UninstallError::NeedsElevation`].
    pub fn start(
        &mut self,
        env: &ProgramsEnv<'_>,
        program: &Program,
        launcher: &dyn Launcher,
    ) -> Result<UninstallPlan, UninstallError> {
        if self.is_running() {
            return Err(UninstallError::AnotherRunning);
        }
        self.current = None;
        let plan = plan_uninstall(env, program)?;
        let process = match launcher.create_process(&plan.command_line) {
            Ok(process) => process,
            Err(win::ERROR_ELEVATION_REQUIRED) => return Err(UninstallError::NeedsElevation),
            Err(code) => return Err(UninstallError::StartFailed(code)),
        };
        self.current = Some(process);
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::target::SystemPaths;
    use crate::engine::testutil::{TempDir, TestRegistry, write_file};
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const CODE_MACHINE: &str = "{11111111-2222-3333-4444-555555555555}";
    const CODE_USER: &str = "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}";
    const CODE_UNKNOWN: &str = "{99999999-9999-9999-9999-999999999999}";

    struct FakeMsi;

    impl MsiSource for FakeMsi {
        fn user_products(&self) -> Vec<MsiProduct> {
            vec![
                MsiProduct {
                    product_code: CODE_USER.to_owned(),
                    name: Some(String::from("User product")),
                    version: Some(String::from("2.0")),
                    publisher: Some(String::from("Vendor")),
                    install_date: Some(String::from("20260301")),
                    install_location: None,
                },
                MsiProduct {
                    product_code: String::from("{nameless}"),
                    name: None,
                    version: None,
                    publisher: None,
                    install_date: None,
                    install_location: None,
                },
            ]
        }
        fn is_known_product(&self, product_code: &str) -> bool {
            product_code == CODE_MACHINE
        }
    }

    struct Fixture {
        tmp: TempDir,
        registry: TestRegistry,
        roots: RegRoots,
        system_dir: PathBuf,
        uninstaller: String,
        elevated: bool,
    }

    impl Fixture {
        fn new() -> Fixture {
            let tmp = TempDir::new("programs");
            let uninstaller = tmp.path().join("My Program").join("uninstall.exe");
            write_file(&uninstaller, b"MZ");
            let registry = TestRegistry::new();
            Fixture {
                roots: registry.roots(),
                system_dir: tmp.path().join("System32"),
                uninstaller: uninstaller.to_string_lossy().into_owned(),
                tmp,
                registry,
                elevated: false,
            }
        }

        fn env(&self) -> ProgramsEnv<'_> {
            ProgramsEnv {
                roots: &self.roots,
                paths: &SystemPaths,
                msi: &FakeMsi,
                system_dir: &self.system_dir,
                elevated: self.elevated,
            }
        }

        fn set(&self, key: &str, name: &str, value: &str) {
            self.registry.set_sz(
                &self.roots.hklm,
                &format!("{UNINSTALL}\\{key}"),
                name,
                value,
            );
        }

        fn dword(&self, key: &str, name: &str, value: u32) {
            self.registry.set_dword(
                &self.roots.hklm,
                &format!("{UNINSTALL}\\{key}"),
                name,
                value,
            );
        }

        fn program(&self, name: &str) -> Program {
            list_programs(&self.env())
                .into_iter()
                .find(|p| p.name == name)
                .unwrap_or_else(|| panic!("program {name}"))
        }
    }

    /// Records what would be started; starts nothing.
    #[derive(Default)]
    struct FakeLauncher {
        calls: RefCell<Vec<String>>,
        create_error: Option<u32>,
        running: Arc<AtomicBool>,
    }

    struct FakeProcess(Arc<AtomicBool>);

    impl RunningProcess for FakeProcess {
        fn is_running(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }

    impl Launcher for FakeLauncher {
        fn create_process(&self, command_line: &str) -> Result<Box<dyn RunningProcess>, u32> {
            self.calls
                .borrow_mut()
                .push(format!("create {command_line}"));
            match self.create_error {
                Some(code) => Err(code),
                None => {
                    self.running.store(true, Ordering::SeqCst);
                    Ok(Box::new(FakeProcess(Arc::clone(&self.running))))
                }
            }
        }
    }

    fn command_program(uninstall_string: &str) -> Program {
        Program {
            name: String::from("x"),
            publisher: None,
            version: None,
            install_date: None,
            size_kb: None,
            uninstall: UninstallMethod::Command {
                uninstall_string: uninstall_string.to_owned(),
                from_32bit_view: false,
            },
        }
    }

    fn msi_program(code: &str) -> Program {
        Program {
            uninstall: UninstallMethod::WindowsInstaller {
                product_code: code.to_owned(),
            },
            ..command_program("")
        }
    }

    #[test]
    fn p01_to_p04_list_columns_and_disabled_rows() {
        let f = Fixture::new();
        f.set("Tool", "DisplayName", "Tool");
        f.set("Tool", "Publisher", "Tool Makers");
        f.set("Tool", "DisplayVersion", "1.2.3");
        f.set("Tool", "InstallDate", "20251130");
        f.dword("Tool", "EstimatedSize", 2048);
        f.set("Tool", "UninstallString", &f.uninstaller);
        // P-03: no DisplayName, not shown.
        f.set("Nameless", "UninstallString", &f.uninstaller);
        // P-04: removal disabled by the author; no uninstaller named.
        f.set("Locked", "DisplayName", "Locked");
        f.set("Locked", "UninstallString", &f.uninstaller);
        f.dword("Locked", "NoRemove", 1);
        f.set("Bare", "DisplayName", "Bare");
        f.set("Bare", "InstallDate", "not a date");
        // Windows Installer products: one that the installer reports, one
        // whose key only looks like a product code.
        f.set(CODE_MACHINE, "DisplayName", "Machine product");
        f.set(
            CODE_MACHINE,
            "UninstallString",
            "MsiExec.exe /I{11111111-2222-3333-4444-555555555555}",
        );
        f.set(CODE_UNKNOWN, "DisplayName", "Looks like MSI");
        f.set(CODE_UNKNOWN, "UninstallString", &f.uninstaller);

        let programs = list_programs(&f.env());
        let names: Vec<&str> = programs.iter().map(|p| p.name.as_str()).collect();
        // Sorted by name; the test subtree is one key in both views, so
        // every entry is shown once (P-02).
        assert_eq!(
            names,
            [
                "Bare",
                "Locked",
                "Looks like MSI",
                "Machine product",
                "Tool",
                "User product"
            ]
        );

        let tool = f.program("Tool");
        assert_eq!(tool.publisher.as_deref(), Some("Tool Makers"));
        assert_eq!(tool.version.as_deref(), Some("1.2.3"));
        assert_eq!(tool.install_date, NaiveDate::from_ymd_opt(2025, 11, 30));
        assert_eq!(tool.size_kb, Some(2048));
        assert!(tool.can_uninstall());
        assert!(!f.program("Locked").can_uninstall());
        assert!(!f.program("Bare").can_uninstall());
        assert_eq!(f.program("Bare").install_date, None);
        assert_eq!(
            f.program("Machine product").uninstall,
            UninstallMethod::WindowsInstaller {
                product_code: CODE_MACHINE.to_owned()
            }
        );
        assert!(matches!(
            f.program("Looks like MSI").uninstall,
            UninstallMethod::Command { .. }
        ));
        let user = f.program("User product");
        assert_eq!(user.install_date, NaiveDate::from_ymd_opt(2026, 3, 1));
        assert_eq!(
            user.uninstall,
            UninstallMethod::WindowsInstaller {
                product_code: CODE_USER.to_owned()
            }
        );
    }

    #[test]
    fn p05_plans() {
        let f = Fixture::new();
        let plan_for = |uninstall_string: &str| {
            let program = Program {
                name: String::from("x"),
                publisher: None,
                version: None,
                install_date: None,
                size_kb: None,
                uninstall: UninstallMethod::Command {
                    uninstall_string: uninstall_string.to_owned(),
                    from_32bit_view: false,
                },
            };
            plan_uninstall(&f.env(), &program)
        };
        let exe = &f.uninstaller;
        assert!(exe.contains(' '), "the fixture path has a space");
        // Unquoted with a space in the path: quotation marks are added
        // around the executable found; the arguments stay as they are.
        let plan = plan_for(&format!("{exe} /remove --id 7")).expect("plan");
        assert_eq!(plan.command_line, format!("\"{exe}\" /remove --id 7"));
        assert_eq!(plan.executable, PathBuf::from(exe));
        assert_eq!(plan.arguments, "/remove --id 7");
        assert_eq!(
            plan_for(exe).expect("plan").command_line,
            format!("\"{exe}\"")
        );
        // Quoted: started as stored.
        let quoted = format!("\"{exe}\" /remove");
        assert_eq!(plan_for(&quoted).expect("plan").command_line, quoted);
        // No switch is ever added (P-06).
        for plan in [plan_for(exe), plan_for(&quoted)] {
            let line = plan.expect("plan").command_line.to_lowercase();
            assert!(!line.contains("/s") && !line.contains("/q") && !line.contains("silent"));
        }
        // Missing uninstaller; a string whose program cannot be identified.
        let gone = f.tmp.path().join("gone").join("uninstall.exe");
        assert_eq!(
            plan_for(&gone.to_string_lossy()),
            Err(UninstallError::UninstallerMissing)
        );
        assert_eq!(
            UninstallError::UninstallerMissing.to_string(),
            "The uninstaller no longer exists"
        );
        assert_eq!(
            plan_for("uninstall.exe /x"),
            Err(UninstallError::CannotIdentify)
        );
        // The row says plainly why the action is not available.
        let bare = Program {
            name: String::from("bare"),
            publisher: None,
            version: None,
            install_date: None,
            size_kb: None,
            uninstall: UninstallMethod::Command {
                uninstall_string: String::from("uninstall.exe /x"),
                from_32bit_view: false,
            },
        };
        let reason = unavailable_reason(&f.env(), &bare).expect("reason");
        assert!(reason.starts_with("Not available: ") && reason.contains("does not start it"));
        let fine = Program {
            uninstall: UninstallMethod::Command {
                uninstall_string: exe.clone(),
                from_32bit_view: false,
            },
            ..bare.clone()
        };
        assert_eq!(unavailable_reason(&f.env(), &fine), None);
        assert_eq!(
            plan_for(r"\\server\share\uninstall.exe"),
            Err(UninstallError::CannotIdentify)
        );

        // Windows Installer: msiexec by full path, /x and nothing else.
        let msi = |code: &str| Program {
            name: String::from("m"),
            publisher: None,
            version: None,
            install_date: None,
            size_kb: None,
            uninstall: UninstallMethod::WindowsInstaller {
                product_code: code.to_owned(),
            },
        };
        let plan = plan_uninstall(&f.env(), &msi(CODE_USER)).expect("plan");
        assert_eq!(plan.executable, f.system_dir.join("msiexec.exe"));
        assert_eq!(plan.arguments, format!("/x {CODE_USER}"));
        assert_eq!(
            plan.command_line,
            format!("\"{}\" /x {CODE_USER}", plan.executable.display())
        );
        // Anything that is not exactly a product code is refused.
        for bad in [
            "{1234}",
            "{11111111-2222-3333-4444-555555555555} /qn",
            "11111111-2222-3333-4444-555555555555",
        ] {
            assert_eq!(
                plan_uninstall(&f.env(), &msi(bad)),
                Err(UninstallError::CannotIdentify),
                "{bad}"
            );
        }
    }

    #[test]
    fn p05_and_p06_start_through_the_launcher_one_at_a_time() {
        let f = Fixture::new();
        f.set("Tool", "DisplayName", "Tool");
        f.set("Tool", "UninstallString", &f.uninstaller);
        f.set("Locked", "DisplayName", "Locked");
        f.dword("Locked", "NoRemove", 1);
        let tool = f.program("Tool");
        let mut uninstaller = Uninstaller::new();
        assert!(!uninstaller.is_running());

        // A disabled row starts nothing.
        let launcher = FakeLauncher::default();
        assert!(matches!(
            uninstaller.start(&f.env(), &f.program("Locked"), &launcher),
            Err(UninstallError::Disabled(_))
        ));
        assert!(launcher.calls.borrow().is_empty());

        let plan = uninstaller
            .start(&f.env(), &tool, &launcher)
            .expect("start");
        assert_eq!(
            *launcher.calls.borrow(),
            [format!("create {}", plan.command_line)]
        );
        assert!(uninstaller.is_running());
        // P-06: one uninstaller at a time.
        assert_eq!(
            uninstaller.start(&f.env(), &tool, &launcher),
            Err(UninstallError::AnotherRunning)
        );
        assert_eq!(launcher.calls.borrow().len(), 1);
        launcher.running.store(false, Ordering::SeqCst);
        assert!(!uninstaller.is_running());

        // Any other failure is reported and nothing else is tried.
        let failing = FakeLauncher {
            create_error: Some(5),
            ..FakeLauncher::default()
        };
        assert_eq!(
            uninstaller.start(&f.env(), &tool, &failing),
            Err(UninstallError::StartFailed(5))
        );
        assert_eq!(failing.calls.borrow().len(), 1);
        assert!(!uninstaller.is_running());
    }

    #[test]
    fn an_uninstaller_that_needs_elevation_is_not_started() {
        let f = Fixture::new();
        let tool = command_program(&f.uninstaller);
        let mut uninstaller = Uninstaller::new();
        // Windows answers ERROR_ELEVATION_REQUIRED: the one attempt without
        // elevation is all there is. Nothing runs afterwards.
        let launcher = FakeLauncher {
            create_error: Some(win::ERROR_ELEVATION_REQUIRED),
            ..FakeLauncher::default()
        };
        let error = uninstaller
            .start(&f.env(), &tool, &launcher)
            .expect_err("not started");
        assert_eq!(error, UninstallError::NeedsElevation);
        assert_eq!(
            *launcher.calls.borrow(),
            [format!("create \"{}\"", f.uninstaller)]
        );
        assert!(!uninstaller.is_running());
        assert!(!launcher.running.load(Ordering::SeqCst));
        // The row says why and where the program can be removed instead.
        let text = error.to_string();
        assert!(text.contains("needs administrator rights") && text.ends_with(SETTINGS_HINT));
        assert!(error.is_lasting());
        assert!(!UninstallError::StartFailed(5).is_lasting());
        assert!(!UninstallError::AnotherRunning.is_lasting());
    }

    #[test]
    fn while_elevated_only_windows_installer_is_started() {
        let mut f = Fixture::new();
        f.elevated = true;
        let mut uninstaller = Uninstaller::new();
        let launcher = FakeLauncher::default();
        // An ordinary uninstaller that exists: refused before any start.
        for command in [
            f.uninstaller.clone(),
            format!("\"{}\" /remove", f.uninstaller),
        ] {
            let program = command_program(&command);
            assert_eq!(
                plan_uninstall(&f.env(), &program),
                Err(UninstallError::RunningElevated)
            );
            assert_eq!(
                uninstaller.start(&f.env(), &program, &launcher),
                Err(UninstallError::RunningElevated)
            );
            let reason = unavailable_reason(&f.env(), &program).expect("reason");
            assert!(
                reason.contains("running with administrator rights")
                    && reason.ends_with(SETTINGS_HINT)
            );
        }
        // A copy of msiexec.exe named by an uninstall command is not
        // Windows Installer's own program in FOLDERID_System.
        let copy = f.tmp.path().join("My Program").join("msiexec.exe");
        write_file(&copy, b"MZ");
        assert_eq!(
            plan_uninstall(&f.env(), &command_program(&copy.to_string_lossy())),
            Err(UninstallError::RunningElevated)
        );
        assert!(launcher.calls.borrow().is_empty());
        // An uninstall command that names Windows Installer in
        // FOLDERID_System is Windows Installer: planned with the full
        // path, also while elevated.
        let installer = f.system_dir.join("msiexec.exe");
        write_file(&installer, b"MZ");
        for command in [
            format!("{} /X{CODE_MACHINE}", installer.display()),
            format!("\"{}\" /X{CODE_MACHINE}", installer.display()),
        ] {
            let plan = plan_uninstall(&f.env(), &command_program(&command)).expect("plan");
            assert_eq!(
                plan.command_line,
                format!("\"{}\" /X{CODE_MACHINE}", installer.display())
            );
        }
        // The other reasons still come first.
        let gone = f.tmp.path().join("gone").join("uninstall.exe");
        assert_eq!(
            plan_uninstall(&f.env(), &command_program(&gone.to_string_lossy())),
            Err(UninstallError::UninstallerMissing)
        );

        // A Windows Installer product: msiexec.exe by full path, nothing
        // else on the command line.
        let plan = uninstaller
            .start(&f.env(), &msi_program(CODE_USER), &launcher)
            .expect("start");
        assert_eq!(plan.executable, f.system_dir.join("msiexec.exe"));
        assert_eq!(
            *launcher.calls.borrow(),
            [format!(
                "create \"{}\" /x {CODE_USER}",
                f.system_dir.join("msiexec.exe").display()
            )]
        );
    }

    #[test]
    fn script_hosts_and_encoded_commands_are_never_started() {
        let f = Fixture::new();
        let folder = f.tmp.path().join("My Program");
        let launcher = FakeLauncher::default();
        let mut uninstaller = Uninstaller::new();
        for host in SCRIPT_HOSTS {
            let file = folder.join(format!("{host}.exe"));
            write_file(&file, b"MZ");
            let path = file.to_string_lossy().into_owned();
            let upper = folder
                .join(format!("{}.EXE", host.to_uppercase()))
                .to_string_lossy()
                .into_owned();
            let without_extension = folder.join(host).to_string_lossy().into_owned();
            for command in [
                // Quoted and unquoted full paths, any case, with and
                // without the extension; and the bare name, which Windows
                // would find through its search order.
                format!("\"{path}\" /c something"),
                format!("{path} something,Start"),
                format!("{upper} something"),
                format!("{without_extension} something"),
                format!("{host}.exe /c something"),
                format!("{host} something"),
                format!("\"{host}.exe\" something"),
                format!("  {} something", host.to_uppercase()),
            ] {
                let program = command_program(&command);
                let expected = UninstallError::ScriptHost(format!("{host}.exe"));
                assert_eq!(
                    plan_uninstall(&f.env(), &program),
                    Err(expected.clone()),
                    "{command}"
                );
                assert_eq!(
                    uninstaller.start(&f.env(), &program, &launcher),
                    Err(expected),
                    "{command}"
                );
                let reason = unavailable_reason(&f.env(), &program).expect("reason");
                assert!(
                    reason.contains(&format!("runs through {host}.exe"))
                        && reason.ends_with(SETTINGS_HINT),
                    "{reason}"
                );
            }
        }
        // A program whose name merely contains a host's name is none.
        let near = folder.join("cmdhelper.exe");
        write_file(&near, b"MZ");
        assert!(plan_uninstall(&f.env(), &command_program(&near.to_string_lossy())).is_ok());
        // A host named only in the arguments is not what would be started.
        let plan = plan_uninstall(
            &f.env(),
            &command_program(&format!("\"{}\" /log cmd.exe", f.uninstaller)),
        );
        assert!(plan.is_ok());

        // Rule 2: an encoded command in the arguments.
        for arguments in [
            "-EncodedCommand AAAA",
            "/remove -enc AAAA",
            "-ENCODEDC AAAA",
            "/EncodedCommand AAAA",
        ] {
            let program = command_program(&format!("\"{}\" {arguments}", f.uninstaller));
            assert_eq!(
                uninstaller.start(&f.env(), &program, &launcher),
                Err(UninstallError::EncodedCommand),
                "{arguments}"
            );
        }
        for arguments in ["-e", "/en", "-encoding utf8", "--remove -encrypt"] {
            let program = command_program(&format!("\"{}\" {arguments}", f.uninstaller));
            assert!(plan_uninstall(&f.env(), &program).is_ok(), "{arguments}");
        }
        // Not one process was started in this test.
        assert!(launcher.calls.borrow().is_empty());
    }

    #[test]
    fn product_code_shape() {
        assert!(is_product_code(CODE_MACHINE));
        assert!(is_product_code("{abcdef01-2345-6789-abcd-ef0123456789}"));
        for bad in [
            "",
            "{}",
            "{11111111-2222-3333-4444-55555555555}",
            "{11111111-2222-3333-4444-5555555555555}",
            "{1111111122223333444455555555555555555}",
            "{GGGGGGGG-2222-3333-4444-555555555555}",
        ] {
            assert!(!is_product_code(bad), "{bad}");
        }
    }
}
