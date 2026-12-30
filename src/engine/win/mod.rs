//! Safe wrappers around the Win32 calls the engine needs.
//!
//! This is the only place in the crate where `unsafe` is allowed. Every
//! function exported from here is safe to call; each `unsafe` block carries a
//! `// SAFETY:` comment. Errors are plain Win32 error codes (`u32`), so the
//! rest of the engine can map them to the results the specification names
//! (G-20, T-04, B-04, M-20).
//!
//! Functions whose DLL may be absent on Windows Server editions are resolved
//! at call time through [`dynlib`] (System Restore, rule R-25; the WinINet
//! cache, rule D-23), so the program starts without those libraries.
#![allow(unsafe_code)]

pub mod dynlib;
pub mod fs;
pub mod http;
pub mod msi;
pub mod process;
pub mod random;
pub mod registry;
pub mod restore;
pub mod rstmgr;
pub mod service;
pub mod shell;
pub mod shredio;
pub mod sys;
pub mod wininet;

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};

/// `ERROR_FILE_NOT_FOUND`
pub const ERROR_FILE_NOT_FOUND: u32 = 2;
/// `ERROR_PATH_NOT_FOUND`
pub const ERROR_PATH_NOT_FOUND: u32 = 3;
/// `ERROR_ACCESS_DENIED`
pub const ERROR_ACCESS_DENIED: u32 = 5;
/// `ERROR_NO_MORE_FILES`
pub const ERROR_NO_MORE_FILES: u32 = 18;
/// `ERROR_SHARING_VIOLATION`
pub const ERROR_SHARING_VIOLATION: u32 = 32;
/// `ERROR_LOCK_VIOLATION`
pub const ERROR_LOCK_VIOLATION: u32 = 33;
/// `ERROR_HANDLE_EOF`
pub const ERROR_HANDLE_EOF: u32 = 38;
/// `ERROR_INVALID_PARAMETER`
pub const ERROR_INVALID_PARAMETER: u32 = 87;
/// `ERROR_INVALID_NAME`
pub const ERROR_INVALID_NAME: u32 = 123;
/// `ERROR_DIR_NOT_EMPTY`
pub const ERROR_DIR_NOT_EMPTY: u32 = 145;
/// `ERROR_MORE_DATA`
pub const ERROR_MORE_DATA: u32 = 234;
/// `ERROR_NO_MORE_ITEMS`
pub const ERROR_NO_MORE_ITEMS: u32 = 259;
/// `ERROR_ELEVATION_REQUIRED`
pub const ERROR_ELEVATION_REQUIRED: u32 = 740;
/// `ERROR_INSUFFICIENT_BUFFER`
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// `ERROR_PROC_NOT_FOUND`
pub const ERROR_PROC_NOT_FOUND: u32 = 127;
/// `ERROR_MOD_NOT_FOUND`
pub const ERROR_MOD_NOT_FOUND: u32 = 126;
/// `ERROR_DEPENDENT_SERVICES_RUNNING`
pub const ERROR_DEPENDENT_SERVICES_RUNNING: u32 = 1051;
/// `ERROR_SERVICE_NOT_ACTIVE`
pub const ERROR_SERVICE_NOT_ACTIVE: u32 = 1062;
/// `ERROR_SERVICE_ALREADY_RUNNING`
pub const ERROR_SERVICE_ALREADY_RUNNING: u32 = 1056;
/// `ERROR_SERVICE_DOES_NOT_EXIST`
pub const ERROR_SERVICE_DOES_NOT_EXIST: u32 = 1060;
/// `ERROR_TIMEOUT`
pub const ERROR_TIMEOUT: u32 = 1460;

/// Converts a string to a NUL-terminated UTF-16 buffer.
///
/// A string with an interior NUL is rejected with `ERROR_INVALID_NAME`: passed
/// to Windows it would silently be cut short and name a different object.
pub(crate) fn wide(s: impl AsRef<OsStr>) -> Result<Vec<u16>, u32> {
    let mut v: Vec<u16> = s.as_ref().encode_wide().collect();
    if v.contains(&0) {
        return Err(ERROR_INVALID_NAME);
    }
    v.push(0);
    Ok(v)
}

/// Converts UTF-16 up to (not including) the first NUL.
pub(crate) fn from_wide(buf: &[u16]) -> OsString {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(buf.get(..end).unwrap_or(&[]))
}

/// Converts UTF-16 up to the first NUL into a `String`, replacing invalid
/// sequences.
pub(crate) fn string_from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(buf.get(..end).unwrap_or(&[]))
}

/// Extracts the Win32 error code from a `windows` crate error.
///
/// Errors produced from `GetLastError` are wrapped as `HRESULT_FROM_WIN32`
/// (facility 7); the low word is the original code. Other HRESULTs are
/// returned unchanged so they still show up in reports.
pub(crate) fn code_of(e: &windows::core::Error) -> u32 {
    let hr = e.code().0 as u32;
    if hr >> 16 == 0x8007 { hr & 0xFFFF } else { hr }
}

/// Combines the two halves of a `FILETIME`.
pub(crate) fn filetime_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}
