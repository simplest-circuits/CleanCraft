//! Process, account and system-folder wrappers.
//!
//! Implements the Win32 side of section 0 (known folders through
//! `SHGetKnownFolderPath` with `KF_FLAG_DEFAULT`, freed with
//! `CoTaskMemFree`), G-03 (elevation from `TokenElevation`), G-04 (account
//! name), T-01 (`ExpandEnvironmentStringsW`), T-02 (`PathIsNetworkPathW`) and
//! T-05 (`GetSystemWow64DirectoryW`).

use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameSamCompatible};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWow64DirectoryW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Shell::{
    self, KF_FLAG_DEFAULT, PathIsNetworkPathW, SHGetFolderPathW, SHGetKnownFolderPath,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};
use windows::core::{GUID, PCWSTR, PWSTR};

use super::{code_of, from_wide, string_from_wide, wide};

/// The known folders the specification refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    /// `FOLDERID_Windows`
    Windows,
    /// `FOLDERID_System`
    System,
    /// `FOLDERID_Profile`
    Profile,
    /// `FOLDERID_ProgramData`
    ProgramData,
    /// `FOLDERID_LocalAppData`
    LocalAppData,
    /// `FOLDERID_RoamingAppData`
    RoamingAppData,
    /// `FOLDERID_ProgramFiles`
    ProgramFiles,
    /// `FOLDERID_ProgramFilesX86`
    ProgramFilesX86,
    /// `FOLDERID_Desktop`
    Desktop,
    /// `FOLDERID_PublicDesktop`
    PublicDesktop,
    /// `FOLDERID_StartMenu`
    StartMenu,
    /// `FOLDERID_CommonStartMenu`
    CommonStartMenu,
    /// `FOLDERID_QuickLaunch`
    QuickLaunch,
    /// `FOLDERID_SendTo`
    SendTo,
    /// `FOLDERID_UserPinned`
    UserPinned,
    /// `FOLDERID_ImplicitAppShortcuts`
    ImplicitAppShortcuts,
    /// `FOLDERID_Recent`
    Recent,
    /// `FOLDERID_Documents`
    Documents,
    /// `FOLDERID_Downloads`
    Downloads,
    /// `FOLDERID_Pictures`
    Pictures,
    /// `FOLDERID_Music`
    Music,
    /// `FOLDERID_Videos`
    Videos,
}

impl KnownFolder {
    fn guid(self) -> GUID {
        match self {
            KnownFolder::Windows => Shell::FOLDERID_Windows,
            KnownFolder::System => Shell::FOLDERID_System,
            KnownFolder::Profile => Shell::FOLDERID_Profile,
            KnownFolder::ProgramData => Shell::FOLDERID_ProgramData,
            KnownFolder::LocalAppData => Shell::FOLDERID_LocalAppData,
            KnownFolder::RoamingAppData => Shell::FOLDERID_RoamingAppData,
            KnownFolder::ProgramFiles => Shell::FOLDERID_ProgramFiles,
            KnownFolder::ProgramFilesX86 => Shell::FOLDERID_ProgramFilesX86,
            KnownFolder::Desktop => Shell::FOLDERID_Desktop,
            KnownFolder::PublicDesktop => Shell::FOLDERID_PublicDesktop,
            KnownFolder::StartMenu => Shell::FOLDERID_StartMenu,
            KnownFolder::CommonStartMenu => Shell::FOLDERID_CommonStartMenu,
            KnownFolder::QuickLaunch => Shell::FOLDERID_QuickLaunch,
            KnownFolder::SendTo => Shell::FOLDERID_SendTo,
            KnownFolder::UserPinned => Shell::FOLDERID_UserPinned,
            KnownFolder::ImplicitAppShortcuts => Shell::FOLDERID_ImplicitAppShortcuts,
            KnownFolder::Recent => Shell::FOLDERID_Recent,
            KnownFolder::Documents => Shell::FOLDERID_Documents,
            KnownFolder::Downloads => Shell::FOLDERID_Downloads,
            KnownFolder::Pictures => Shell::FOLDERID_Pictures,
            KnownFolder::Music => Shell::FOLDERID_Music,
            KnownFolder::Videos => Shell::FOLDERID_Videos,
        }
    }
}

/// Resolves a known folder with `SHGetKnownFolderPath(KF_FLAG_DEFAULT)` and
/// frees the returned string with `CoTaskMemFree`.
pub fn known_folder(folder: KnownFolder) -> Result<PathBuf, u32> {
    let guid = folder.guid();
    // SAFETY: `guid` outlives the call; no token is passed (current user).
    let p: PWSTR = unsafe { SHGetKnownFolderPath(&raw const guid, KF_FLAG_DEFAULT, None) }
        .map_err(|e| code_of(&e))?;
    if p.is_null() {
        return Err(super::ERROR_PATH_NOT_FOUND);
    }
    // SAFETY: on success the function returns a valid NUL-terminated string
    // that we own until CoTaskMemFree.
    let path = unsafe { p.to_string() }.ok().map(PathBuf::from);
    // SAFETY: `p` was allocated by the shell for us and is freed exactly once.
    unsafe { CoTaskMemFree(Some(p.0.cast_const().cast())) };
    path.ok_or(super::ERROR_INVALID_NAME)
}

/// True if the process token is elevated (G-03): `OpenProcessToken`, then
/// `GetTokenInformation(TokenElevation)`.
pub fn is_elevated() -> Result<bool, u32> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo handle; `token` is a valid
    // out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }
        .map_err(|e| code_of(&e))?;
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: the buffer is a TOKEN_ELEVATION of the size passed; `token` is
    // the handle opened above.
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut returned,
        )
    };
    // SAFETY: `token` is a handle we own; closed exactly once.
    let _ = unsafe { CloseHandle(token) };
    result.map_err(|e| code_of(&e))?;
    Ok(elevation.TokenIsElevated != 0)
}

/// True while a contrast theme of Windows is turned on (Settings,
/// Accessibility, Contrast themes): `SystemParametersInfoW` with
/// `SPI_GETHIGHCONTRAST`. The interface then shows the high-contrast form of
/// its theme. False when Windows gives no answer.
pub fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a HIGHCONTRASTW with `cbSize` set, as the call asks,
    // and the size passed is its size; the call only writes into it.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// True while Windows' "Animation effects" are turned on (Settings,
/// Accessibility, Visual effects): `SystemParametersInfoW` with
/// `SPI_GETCLIENTAREAANIMATION`. The interface moves nothing when they are
/// off. True when Windows gives no answer, which is Windows' own default.
pub fn animation_effects() -> bool {
    // A Win32 BOOL is a 32-bit integer.
    let mut on: i32 = 1;
    // SAFETY: for SPI_GETCLIENTAREAANIMATION the call writes one BOOL
    // through the pointer; `on` has its size and lives across the call.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_err() || on != 0
}

/// The account the process runs as, in the form `PC\name` or `DOMAIN\name`
/// (G-04, R-21). Falls back to the `USERDOMAIN`/`USERNAME` environment
/// variables when the name cannot be obtained.
pub fn account_name() -> String {
    let mut len = 512u32;
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` has `len` writable UTF-16 units; `len` is updated by the
    // call.
    let ok = unsafe {
        GetUserNameExW(
            NameSamCompatible,
            Some(PWSTR(buf.as_mut_ptr())),
            &raw mut len,
        )
    };
    if ok != 0 {
        let s = string_from_wide(&buf);
        if !s.is_empty() {
            return s;
        }
    }
    let user = std::env::var("USERNAME").unwrap_or_default();
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    match (domain.is_empty(), user.is_empty()) {
        (false, false) => format!("{domain}\\{user}"),
        (true, false) => user,
        _ => String::from("unknown"),
    }
}

/// `ExpandEnvironmentStringsW` (T-01). A reference to an undefined variable
/// is left in the result as `%name%`.
pub fn expand_env(s: &str) -> Result<String, u32> {
    let w = wide(s)?;
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: `w` is NUL-terminated; `buf` is a valid writable slice.
        let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), Some(&mut buf)) } as usize;
        if n == 0 {
            // SAFETY: reads the calling thread's last-error value.
            return Err(unsafe { GetLastError() }.0);
        }
        if n <= buf.len() {
            return Ok(string_from_wide(&buf));
        }
        buf.resize(n + 1, 0);
    }
}

/// `PathIsNetworkPathW` (T-02).
pub fn is_network_path(path: &str) -> bool {
    match wide(path) {
        // SAFETY: `w` is a NUL-terminated UTF-16 string.
        Ok(w) => unsafe { PathIsNetworkPathW(PCWSTR(w.as_ptr())) }.as_bool(),
        // A path that cannot be passed on is treated as "not local".
        Err(_) => true,
    }
}

fn dir_from(f: impl Fn(&mut [u16]) -> u32) -> Result<PathBuf, u32> {
    let mut buf = vec![0u16; 300];
    loop {
        let n = f(&mut buf) as usize;
        if n == 0 {
            // SAFETY: reads the calling thread's last-error value.
            return Err(unsafe { GetLastError() }.0);
        }
        if n < buf.len() {
            return Ok(PathBuf::from(from_wide(&buf)));
        }
        buf.resize(n + 1, 0);
    }
}

/// `GetSystemDirectoryW`: the folder `reg.exe` and `msiexec.exe` are started
/// from (R-22, P-05).
pub fn system_directory() -> Result<PathBuf, u32> {
    // SAFETY: the closure passes a valid writable slice.
    dir_from(|b| unsafe { GetSystemDirectoryW(Some(b)) })
}

/// `GetSystemWow64DirectoryW` (T-05).
pub fn system_wow64_directory() -> Result<PathBuf, u32> {
    // SAFETY: the closure passes a valid writable slice.
    dir_from(|b| unsafe { GetSystemWow64DirectoryW(Some(b)) })
}

/// Full path of the running executable (`GetModuleFileNameW(NULL)`), used
/// to protect the program folder from the shredder (M-30).
pub fn current_exe() -> Result<PathBuf, u32> {
    let mut buf = vec![0u16; 520];
    loop {
        // SAFETY: `buf` is a valid writable slice; a NULL module means the
        // executable of the current process.
        let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
        if n == 0 {
            // SAFETY: reads the calling thread's last-error value.
            return Err(unsafe { GetLastError() }.0);
        }
        if n < buf.len() {
            return Ok(PathBuf::from(from_wide(&buf)));
        }
        let new_len = buf.len() * 2;
        if new_len > 70_000 {
            return Err(super::ERROR_INSUFFICIENT_BUFFER);
        }
        buf.resize(new_len, 0);
    }
}

/// Resolves a legacy special-folder id (`CSIDL`) with `SHGetFolderPathW`,
/// for the `CSIDL` value of rule D-13. Only a plain id is accepted: ids that
/// carry flag bits (for example "create the folder") are refused, so the
/// call never changes anything.
pub fn csidl_path(csidl: u32) -> Result<PathBuf, u32> {
    if csidl > 0xFF {
        return Err(super::ERROR_INVALID_PARAMETER);
    }
    let mut buf = [0u16; 260];
    // SAFETY: the buffer has the MAX_PATH units the function requires; no
    // window, no token (current user), SHGFP_TYPE_CURRENT (0).
    unsafe { SHGetFolderPathW(None, csidl as i32, None, 0, &mut buf) }.map_err(|e| code_of(&e))?;
    let path = from_wide(&buf);
    if path.is_empty() {
        return Err(super::ERROR_PATH_NOT_FOUND);
    }
    Ok(PathBuf::from(path))
}

/// Connects the process to the console of the program that started it, if
/// there is one. The program is built for the Windows subsystem (no console
/// window of its own); the command line (`--scan-report`, `--help`) calls
/// this so that its messages reach the console it was started from.
/// Returns false when the parent has no console.
pub fn attach_parent_console() -> bool {
    // SAFETY: the call takes no pointers; it fails harmlessly when the
    // parent has no console or this process already has one.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}
