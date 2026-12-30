//! Section 19: the update on request.
//!
//! Only when the user presses "Update", CleanCraft asks GitHub for the
//! newest release of its own repository (UP-01, UP-02). If that is newer
//! than the running program, the file for this copy is downloaded, checked
//! against the SHA-256 sum GitHub states for it (UP-03), and put in place
//! (UP-04, UP-05): the installed copy by Windows Installer, a portable copy
//! by replacing the program file.

use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::common::{Control, Progress, Stage};
use super::programs::Launcher;
use super::win;
use super::win::fs::{ATTR_DIRECTORY, ATTR_REPARSE_POINT};
use super::win::http::{HttpError, Target};

/// The name progress reports use for this feature.
pub const FEATURE: &str = "update";
/// Where a person finds the releases. Shown as text only.
pub const RELEASES_PAGE: &str = "https://github.com/simplestsoft/CleanCraft/releases";

/// GitHub's number of CleanCraft's repository (UP-02). A name can be given
/// up and taken by somebody else; the number cannot.
const REPOSITORY_ID: u64 = 1_515_480_649;
const HOST: &str = "api.github.com";
/// The program's name and nothing about the PC; GitHub refuses requests
/// without one.
const USER_AGENT: &str = "CleanCraft";
const JSON: &str = "application/vnd.github+json";
const FILE_CONTENT: &str = "application/octet-stream";
/// The answer about a release is a few kilobytes.
const MAX_ANSWER: u64 = 1024 * 1024;
/// Several times the size of a release file.
const MAX_FILE: u64 = 300 * 1024 * 1024;
/// The folder for the installer, inside the program or data folder.
const FOLDER_NAME: &str = "update";
/// The end of the name of a file that is not complete yet.
const PARTIAL_SUFFIX: &str = ".cleancraft-new";
/// The end of the name of a program file that was replaced.
const OLD_SUFFIX: &str = ".cleancraft-old";

/// A version such as `0.4.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    /// The version of the running program.
    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version(0, 0, 0))
    }

    /// Three plain numbers with points between them, and nothing else.
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.').map(|part| {
            let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            plain.then(|| part.parse().ok()).flatten()
        });
        let version = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// How this copy of CleanCraft came to the PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKind {
    /// By the installer, into `Program Files\CleanCraft`.
    Installed,
    /// A program file somewhere else.
    Portable,
}

/// What an update needs to know about this PC.
#[derive(Debug, Clone)]
pub struct UpdateEnv {
    /// The version of the running program.
    pub current: Version,
    /// How this copy is updated.
    pub kind: CopyKind,
    /// The running program file.
    pub program: PathBuf,
    /// Where the installer is stored. While CleanCraft runs with
    /// administrator rights, a folder that only administrators can write
    /// to: nobody else can exchange the file before it is started.
    pub folder: PathBuf,
    /// `FOLDERID_System`.
    pub system_dir: PathBuf,
}

impl UpdateEnv {
    /// `program_files` is `FOLDERID_ProgramFiles`, `data` CleanCraft's data
    /// folder.
    pub fn new(
        program: PathBuf,
        program_files: Option<&Path>,
        data: &Path,
        system_dir: &Path,
        elevated: bool,
    ) -> UpdateEnv {
        let folder = program.parent().map(Path::to_path_buf).unwrap_or_default();
        let installed = program_files.is_some_and(|files| {
            folder
                .to_string_lossy()
                .eq_ignore_ascii_case(&files.join("CleanCraft").to_string_lossy())
        });
        UpdateEnv {
            current: Version::current(),
            kind: if installed {
                CopyKind::Installed
            } else {
                CopyKind::Portable
            },
            folder: if installed && elevated {
                folder.join(FOLDER_NAME)
            } else {
                data.join(FOLDER_NAME)
            },
            program,
            system_dir: system_dir.to_path_buf(),
        }
    }
}

/// What an update did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// There is no newer release.
    UpToDate,
    /// Windows Installer was started for this version. CleanCraft has to
    /// close now, so that its file can be replaced.
    InstallerStarted(Version),
    /// The program file was replaced by this version; it is used from the
    /// next start on.
    Replaced(Version),
}

/// Why there was no update. Nothing about the installed program changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// GitHub could not be reached; the code is the Windows error.
    NoConnection(u32),
    /// GitHub answered with this status.
    Refused(u32),
    /// The answer, or the release, is not what CleanCraft expects.
    UnexpectedAnswer,
    /// The file does not match its size or checksum.
    WrongContent,
    /// The file could not be written; the code is the Windows error.
    CannotWrite(u32),
    /// Windows Installer could not be started.
    CannotStart(u32),
    /// The user stopped it.
    Cancelled,
}

/// What fetches from GitHub: the real connection, or a stand-in in tests.
pub trait Web {
    /// Requests `path` from GitHub's interface for programs.
    fn get(
        &self,
        path: &str,
        accept: &str,
        receive: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), HttpError>;
}

/// GitHub, over HTTPS.
pub struct GitHub;

impl Web for GitHub {
    fn get(
        &self,
        path: &str,
        accept: &str,
        receive: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), HttpError> {
        let target = Target {
            host: HOST,
            port: 443,
            secure: true,
            path,
        };
        win::http::get(USER_AGENT, target, accept, receive)
    }
}

#[derive(Deserialize)]
struct ReleaseAnswer {
    tag_name: String,
    assets: Vec<AssetAnswer>,
}

#[derive(Deserialize)]
struct AssetAnswer {
    id: u64,
    name: String,
    size: u64,
    digest: Option<String>,
}

/// The file of a release that fits this copy.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    version: Version,
    asset: u64,
    size: u64,
    sha256: String,
}

fn file_name(version: Version, kind: CopyKind) -> String {
    let end = match kind {
        CopyKind::Installed => "msi",
        CopyKind::Portable => "exe",
    };
    format!("cleancraft-{version}-windows-x64.{end}")
}

/// UP-02: the newest release, if it is newer than the running program.
fn newer_release(env: &UpdateEnv, answer: &[u8]) -> Result<Option<Release>, UpdateError> {
    let answer: ReleaseAnswer =
        serde_json::from_slice(answer).map_err(|_| UpdateError::UnexpectedAnswer)?;
    let version = answer
        .tag_name
        .strip_prefix('v')
        .and_then(Version::parse)
        .ok_or(UpdateError::UnexpectedAnswer)?;
    if version <= env.current {
        return Ok(None);
    }
    let name = file_name(version, env.kind);
    let asset = answer
        .assets
        .into_iter()
        .find(|asset| asset.name == name)
        .ok_or(UpdateError::UnexpectedAnswer)?;
    // UP-03: without a checksum there is no update.
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|sum| sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(UpdateError::UnexpectedAnswer)?
        .to_ascii_lowercase();
    if asset.size == 0 || asset.size > MAX_FILE {
        return Err(UpdateError::UnexpectedAnswer);
    }
    Ok(Some(Release {
        version,
        asset: asset.id,
        size: asset.size,
        sha256,
    }))
}

fn web_error(error: HttpError, stopped: UpdateError) -> UpdateError {
    match error {
        HttpError::Windows(code) => UpdateError::NoConnection(code),
        HttpError::Status(status) => UpdateError::Refused(status),
        HttpError::Stopped => stopped,
    }
}

fn write_error(error: &std::io::Error) -> UpdateError {
    UpdateError::CannotWrite(error.raw_os_error().map_or(0, i32::cast_unsigned))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// UP-03: downloads the file to `path`, which must not exist, and checks
/// size and checksum. On any failure the file is deleted again.
fn download(
    web: &dyn Web,
    release: &Release,
    path: &Path,
    control: &mut Control<'_>,
) -> Result<(), UpdateError> {
    let mut file = File::create_new(path).map_err(|e| write_error(&e))?;
    let result = receive_file(web, release, &mut file, control);
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn receive_file(
    web: &dyn Web,
    release: &Release,
    file: &mut File,
    control: &mut Control<'_>,
) -> Result<(), UpdateError> {
    let mut sum = Sha256::new();
    let mut done = 0u64;
    let mut why = UpdateError::Cancelled;
    let mut progress = Progress::items(Stage::Downloading, FEATURE, 0, None);
    progress.bytes_total = release.size;
    control.report(&progress);
    web.get(
        &format!(
            "/repositories/{REPOSITORY_ID}/releases/assets/{}",
            release.asset
        ),
        FILE_CONTENT,
        &mut |piece| {
            if control.cancelled() {
                return false;
            }
            done += piece.len() as u64;
            if done > release.size {
                why = UpdateError::WrongContent;
                return false;
            }
            if let Err(e) = file.write_all(piece) {
                why = write_error(&e);
                return false;
            }
            sum.update(piece);
            progress.bytes_done = done;
            control.report(&progress);
            true
        },
    )
    .map_err(|error| web_error(error, why))?;
    if done != release.size || hex(&sum.finalize()) != release.sha256 {
        return Err(UpdateError::WrongContent);
    }
    file.sync_all().map_err(|e| write_error(&e))
}

fn is_plain_dir(path: &Path) -> bool {
    win::fs::file_info(path)
        .is_ok_and(|info| info.attributes & (ATTR_DIRECTORY | ATTR_REPARSE_POINT) == ATTR_DIRECTORY)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// UP-04: the installed copy. Windows Installer replaces it and asks for
/// administrator rights itself if they are needed.
fn install(
    env: &UpdateEnv,
    web: &dyn Web,
    launcher: &dyn Launcher,
    release: &Release,
    control: &mut Control<'_>,
) -> Result<UpdateOutcome, UpdateError> {
    fs::create_dir_all(&env.folder).map_err(|e| write_error(&e))?;
    if !is_plain_dir(&env.folder) {
        return Err(UpdateError::CannotWrite(win::ERROR_ACCESS_DENIED));
    }
    let package = env.folder.join(file_name(release.version, env.kind));
    let _ = fs::remove_file(&package);
    download(web, release, &package, control)?;
    if control.cancelled() {
        let _ = fs::remove_file(&package);
        return Err(UpdateError::Cancelled);
    }
    // `/passive` shows the progress and asks nothing; the property makes
    // the package start the new version at the end (wix/main.wxs).
    let command_line = format!(
        "\"{}\" /i \"{}\" /passive /norestart CLEANCRAFT_RESTART=1",
        env.system_dir.join("msiexec.exe").display(),
        package.display()
    );
    launcher
        .create_process(&command_line)
        .map_err(UpdateError::CannotStart)?;
    Ok(UpdateOutcome::InstallerStarted(release.version))
}

/// UP-05: a portable copy. Windows lets a running program file be renamed,
/// but not overwritten: the old one makes room and is deleted at the next
/// start.
fn replace(
    env: &UpdateEnv,
    web: &dyn Web,
    release: &Release,
    control: &mut Control<'_>,
) -> Result<UpdateOutcome, UpdateError> {
    let new = with_suffix(&env.program, PARTIAL_SUFFIX);
    let old = with_suffix(&env.program, OLD_SUFFIX);
    let _ = fs::remove_file(&new);
    let _ = fs::remove_file(&old);
    download(web, release, &new, control)?;
    let moved = fs::rename(&env.program, &old).and_then(|()| {
        fs::rename(&new, &env.program).inspect_err(|_| {
            let _ = fs::rename(&old, &env.program);
        })
    });
    if let Err(e) = moved {
        let _ = fs::remove_file(&new);
        return Err(write_error(&e));
    }
    Ok(UpdateOutcome::Replaced(release.version))
}

/// Looks for a newer release and puts it in place. Cancel takes effect
/// until the download is complete.
pub fn update(
    env: &UpdateEnv,
    web: &dyn Web,
    launcher: &dyn Launcher,
    control: &mut Control<'_>,
) -> Result<UpdateOutcome, UpdateError> {
    let mut answer = Vec::new();
    let mut why = UpdateError::Cancelled;
    web.get(
        &format!("/repositories/{REPOSITORY_ID}/releases/latest"),
        JSON,
        &mut |piece| {
            if control.cancelled() {
                return false;
            }
            if answer.len() as u64 + piece.len() as u64 > MAX_ANSWER {
                why = UpdateError::UnexpectedAnswer;
                return false;
            }
            answer.extend_from_slice(piece);
            true
        },
    )
    .map_err(|error| web_error(error, why))?;
    if control.cancelled() {
        return Err(UpdateError::Cancelled);
    }
    let Some(release) = newer_release(env, &answer)? else {
        return Ok(UpdateOutcome::UpToDate);
    };
    match env.kind {
        CopyKind::Installed => install(env, web, launcher, &release, control),
        CopyKind::Portable => replace(env, web, &release, control),
    }
}

/// UP-06: at the start of the program, deletes what an earlier update left:
/// the installer, or the replaced program file. What is still in use goes
/// at the next start.
pub fn clean_up(env: &UpdateEnv) {
    if env.kind == CopyKind::Portable {
        for suffix in [OLD_SUFFIX, PARTIAL_SUFFIX] {
            let _ = fs::remove_file(with_suffix(&env.program, suffix));
        }
    }
    if !is_plain_dir(&env.folder) {
        return;
    }
    let Ok(entries) = win::fs::read_dir(&env.folder) else {
        return;
    };
    for entry in entries {
        let name = entry.name.to_string_lossy();
        let ours = name
            .strip_prefix("cleancraft-")
            .and_then(|rest| rest.strip_suffix("-windows-x64.msi"))
            .is_some_and(|version| Version::parse(version).is_some());
        if ours && !entry.is_dir() && !entry.is_reparse() {
            let _ = fs::remove_file(env.folder.join(&entry.name));
        }
    }
    // Works only while it is empty.
    let _ = fs::remove_dir(&env.folder);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::programs::RunningProcess;
    use crate::engine::testutil::{TempDir, with_control, write_file};
    use std::cell::{Cell, RefCell};

    const CONTENT: &[u8] = b"MZ the new program";

    /// GitHub as the tests need it: one release and one file.
    struct FakeWeb {
        answer: String,
        content: Vec<u8>,
        asked: RefCell<Vec<(String, String)>>,
        fail: Cell<Option<HttpError>>,
    }

    impl FakeWeb {
        fn new(tag: &str) -> FakeWeb {
            let version = tag.trim_start_matches('v');
            let sum = hex(&Sha256::digest(CONTENT));
            let size = CONTENT.len();
            let asset = |id: u32, end: &str| {
                format!(
                    r#"{{"id":{id},"name":"cleancraft-{version}-windows-x64.{end}","size":{size},"digest":"sha256:{sum}","url":"https://example.invalid/other"}}"#
                )
            };
            FakeWeb {
                answer: format!(
                    r#"{{"tag_name":"{tag}","body":"text","assets":[{},{}]}}"#,
                    asset(7, "exe"),
                    asset(8, "msi")
                ),
                content: CONTENT.to_vec(),
                asked: RefCell::new(Vec::new()),
                fail: Cell::new(None),
            }
        }
    }

    impl Web for FakeWeb {
        fn get(
            &self,
            path: &str,
            accept: &str,
            receive: &mut dyn FnMut(&[u8]) -> bool,
        ) -> Result<(), HttpError> {
            self.asked
                .borrow_mut()
                .push((path.to_owned(), accept.to_owned()));
            let content = if path.ends_with("/latest") {
                self.answer.as_bytes()
            } else {
                if let Some(error) = self.fail.get() {
                    receive(&self.content[..4]);
                    return Err(error);
                }
                &self.content
            };
            for piece in content.chunks(7) {
                if !receive(piece) {
                    return Err(HttpError::Stopped);
                }
            }
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeLauncher {
        calls: RefCell<Vec<String>>,
        refuse: Cell<bool>,
    }

    struct Ended;
    impl RunningProcess for Ended {
        fn is_running(&self) -> bool {
            false
        }
    }

    impl Launcher for FakeLauncher {
        fn create_process(&self, command_line: &str) -> Result<Box<dyn RunningProcess>, u32> {
            self.calls.borrow_mut().push(command_line.to_owned());
            if self.refuse.get() {
                return Err(win::ERROR_ACCESS_DENIED);
            }
            Ok(Box::new(Ended))
        }
    }

    struct Fixture {
        tmp: TempDir,
        env: UpdateEnv,
        launcher: FakeLauncher,
    }

    impl Fixture {
        fn new(kind: CopyKind) -> Fixture {
            let tmp = TempDir::new("update");
            let files = tmp.path().join("Program Files");
            let program = match kind {
                CopyKind::Installed => files.join("CleanCraft"),
                CopyKind::Portable => tmp.path().join("my tools"),
            }
            .join("cleancraft.exe");
            write_file(&program, b"MZ the old program");
            let mut env = UpdateEnv::new(
                program,
                Some(&files),
                &tmp.path().join("data"),
                &tmp.path().join("System32"),
                true,
            );
            assert_eq!(env.kind, kind);
            env.current = Version(0, 4, 0);
            Fixture {
                tmp,
                env,
                launcher: FakeLauncher::default(),
            }
        }

        fn update(&self, web: &FakeWeb) -> Result<UpdateOutcome, UpdateError> {
            with_control(|control| update(&self.env, web, &self.launcher, control))
        }

        fn program(&self) -> Vec<u8> {
            fs::read(&self.env.program).expect("program")
        }

        /// The files next to the program and in the download folder.
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> =
                [self.env.program.parent().expect("dir"), &self.env.folder]
                    .iter()
                    .filter_map(|dir| fs::read_dir(dir).ok())
                    .flatten()
                    .map(|entry| entry.expect("entry"))
                    .filter(|entry| entry.path().is_file())
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect();
            names.sort();
            names
        }
    }

    #[test]
    fn versions_are_three_numbers_and_compare_as_numbers() {
        assert_eq!(Version::parse("0.10.2"), Some(Version(0, 10, 2)));
        assert!(Version::parse("0.10.0") > Version::parse("0.9.9"));
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "+1.2.3",
            "1..3",
            "1.2.3-rc1",
        ] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn up02_nothing_is_downloaded_without_a_newer_release() {
        for kind in [CopyKind::Installed, CopyKind::Portable] {
            let f = Fixture::new(kind);
            for tag in ["v0.4.0", "v0.3.9"] {
                let web = FakeWeb::new(tag);
                assert_eq!(f.update(&web), Ok(UpdateOutcome::UpToDate));
                assert_eq!(
                    *web.asked.borrow(),
                    [(
                        String::from("/repositories/1515480649/releases/latest"),
                        String::from("application/vnd.github+json")
                    )]
                );
            }
            assert_eq!(f.files(), ["cleancraft.exe"]);
            assert!(f.launcher.calls.borrow().is_empty());
        }
    }

    #[test]
    fn up04_the_installed_copy_is_updated_by_windows_installer() {
        let f = Fixture::new(CopyKind::Installed);
        // With administrator rights the package lies where only
        // administrators can write.
        let folder = f.env.program.with_file_name("update");
        assert_eq!(f.env.folder, folder);
        let web = FakeWeb::new("v0.5.0");
        assert_eq!(
            f.update(&web),
            Ok(UpdateOutcome::InstallerStarted(Version(0, 5, 0)))
        );
        let package = folder.join("cleancraft-0.5.0-windows-x64.msi");
        assert_eq!(fs::read(&package).expect("package"), CONTENT);
        assert_eq!(
            *f.launcher.calls.borrow(),
            [format!(
                "\"{}\" /i \"{}\" /passive /norestart CLEANCRAFT_RESTART=1",
                f.tmp.path().join("System32").join("msiexec.exe").display(),
                package.display()
            )]
        );
        // The address in the answer is not used.
        assert_eq!(
            web.asked.borrow()[1],
            (
                String::from("/repositories/1515480649/releases/assets/8"),
                String::from("application/octet-stream")
            )
        );
        // The program itself is Windows Installer's business.
        assert_eq!(f.program(), b"MZ the old program");
        clean_up(&f.env);
        assert!(!folder.exists());
    }

    #[test]
    fn up04_without_administrator_rights_the_data_folder_is_used() {
        let f = Fixture::new(CopyKind::Installed);
        let env = UpdateEnv::new(
            f.env.program.clone(),
            Some(&f.tmp.path().join("program files")),
            &f.tmp.path().join("data"),
            &f.env.system_dir,
            false,
        );
        assert_eq!(env.kind, CopyKind::Installed);
        assert_eq!(env.folder, f.tmp.path().join("data").join("update"));
    }

    #[test]
    fn up05_a_portable_copy_is_replaced_and_the_old_one_goes_later() {
        let f = Fixture::new(CopyKind::Portable);
        let web = FakeWeb::new("v1.0.0");
        assert_eq!(
            f.update(&web),
            Ok(UpdateOutcome::Replaced(Version(1, 0, 0)))
        );
        assert_eq!(f.program(), CONTENT);
        assert_eq!(
            f.files(),
            ["cleancraft.exe", "cleancraft.exe.cleancraft-old"]
        );
        assert!(f.launcher.calls.borrow().is_empty());
        clean_up(&f.env);
        assert_eq!(f.files(), ["cleancraft.exe"]);
    }

    /// The program file of a running program can be renamed: the way a
    /// portable copy is replaced works while CleanCraft runs.
    #[test]
    fn up05_the_running_program_can_be_replaced() {
        let mut f = Fixture::new(CopyKind::Portable);
        let system = win::sys::system_directory().expect("system folder");
        let program = f.env.program.with_file_name("running.exe");
        fs::copy(system.join("PING.EXE"), &program).expect("copy");
        let mut running = std::process::Command::new(&program)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("start");
        f.env.program = program;
        let result = f.update(&FakeWeb::new("v1.0.0"));
        let content = f.program();
        running.kill().expect("stop");
        running.wait().expect("ended");
        assert_eq!(result, Ok(UpdateOutcome::Replaced(Version(1, 0, 0))));
        assert_eq!(content, CONTENT);
    }

    #[test]
    fn up03_a_file_that_does_not_match_is_deleted() {
        for kind in [CopyKind::Installed, CopyKind::Portable] {
            let f = Fixture::new(kind);
            let mut other = CONTENT.to_vec();
            other[3] ^= 1;
            let longer = [CONTENT, b"x"].concat();
            for content in [other, longer, CONTENT[..5].to_vec()] {
                let mut web = FakeWeb::new("v0.5.0");
                web.content = content;
                assert_eq!(f.update(&web), Err(UpdateError::WrongContent));
            }
            let web = FakeWeb::new("v0.5.0");
            web.fail.set(Some(HttpError::Windows(12_030)));
            assert_eq!(f.update(&web), Err(UpdateError::NoConnection(12_030)));
            assert_eq!(f.files(), ["cleancraft.exe"]);
            assert_eq!(f.program(), b"MZ the old program");
            assert!(f.launcher.calls.borrow().is_empty());
        }
    }

    #[test]
    fn up03_a_release_without_a_checksum_or_a_file_is_refused() {
        let f = Fixture::new(CopyKind::Installed);
        let good = FakeWeb::new("v0.5.0").answer;
        for answer in [
            good.replace("sha256:", "md5:"),
            good.replace("\"digest\"", "\"other\""),
            good.replace("x64.msi", "arm64.msi"),
            good.replace("\"size\":18", "\"size\":0"),
            good.replace("v0.5.0", "nightly"),
            String::from("<html>"),
            String::from("{}"),
            " ".repeat(2 * 1024 * 1024),
        ] {
            let mut web = FakeWeb::new("v0.5.0");
            web.answer = answer;
            assert_eq!(f.update(&web), Err(UpdateError::UnexpectedAnswer));
            assert_eq!(web.asked.borrow().len(), 1);
        }
    }

    #[test]
    fn g21_cancel_leaves_nothing_behind() {
        let f = Fixture::new(CopyKind::Portable);
        let web = FakeWeb::new("v0.5.0");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut stop_after_some = |progress: &Progress| {
            if progress.bytes_done > 0 {
                cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        };
        let mut control = Control::new(&cancel, &mut stop_after_some);
        assert_eq!(
            update(&f.env, &web, &f.launcher, &mut control),
            Err(UpdateError::Cancelled)
        );
        assert_eq!(f.files(), ["cleancraft.exe"]);
        assert_eq!(f.program(), b"MZ the old program");
    }

    #[test]
    fn a_refused_start_of_windows_installer_is_reported() {
        let f = Fixture::new(CopyKind::Installed);
        f.launcher.refuse.set(true);
        assert_eq!(
            f.update(&FakeWeb::new("v0.5.0")),
            Err(UpdateError::CannotStart(win::ERROR_ACCESS_DENIED))
        );
    }

    #[test]
    fn up06_the_clean_up_leaves_other_files_alone() {
        let f = Fixture::new(CopyKind::Installed);
        write_file(&f.env.folder.join("cleancraft-0.4.0-windows-x64.msi"), b"x");
        write_file(&f.env.folder.join("cleancraft-notes-windows-x64.msi"), b"x");
        write_file(&f.env.program.with_file_name("cleancraft.exe.old"), b"x");
        clean_up(&f.env);
        assert_eq!(
            f.files(),
            [
                "cleancraft-notes-windows-x64.msi",
                "cleancraft.exe",
                "cleancraft.exe.old"
            ]
        );
    }

    /// Asks the real GitHub and downloads the real file, into the fixture.
    /// Installs nothing. Run by hand:
    /// `cargo test --lib github_answers -- --ignored`.
    #[test]
    #[ignore = "needs the internet"]
    fn github_answers_as_expected() {
        let mut f = Fixture::new(CopyKind::Portable);
        f.env.current = Version(0, 0, 1);
        let result = with_control(|control| update(&f.env, &GitHub, &f.launcher, control));
        assert!(
            matches!(result, Ok(UpdateOutcome::Replaced(_))),
            "{result:?}"
        );
        assert!(f.program().starts_with(b"MZ") && f.program().len() > 1_000_000);
        let mut f = Fixture::new(CopyKind::Installed);
        f.env.current = Version(0, 0, 1);
        let result = with_control(|control| update(&f.env, &GitHub, &f.launcher, control));
        assert!(
            matches!(result, Ok(UpdateOutcome::InstallerStarted(_))),
            "{result:?}"
        );
        assert_eq!(f.launcher.calls.borrow().len(), 1);
        f.env.current = Version(u32::MAX, 0, 0);
        let result = with_control(|control| update(&f.env, &GitHub, &f.launcher, control));
        assert_eq!(result, Ok(UpdateOutcome::UpToDate));
    }
}
