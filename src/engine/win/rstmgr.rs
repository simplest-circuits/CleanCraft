//! Restart Manager query for rule B-04 (2): which processes hold a file?
//!
//! `RmStartSession` (flags 0), `RmRegisterResources` with file paths,
//! `RmGetList`, `RmEndSession`. Nothing is shut down or restarted; the
//! session is only used to ask.

use std::path::PathBuf;

use windows::Win32::System::RestartManager::{
    RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
};
use windows::core::{PCWSTR, PWSTR};

use super::{ERROR_MORE_DATA, string_from_wide, wide};

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session handle came from RmStartSession and is ended
        // exactly once.
        let _ = unsafe { RmEndSession(self.0) };
    }
}

/// Returns the application names (`strAppName`) of the processes that have
/// any of `files` open. An empty list means no process was reported.
pub fn processes_using(files: &[PathBuf]) -> Result<Vec<String>, u32> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let wide_paths: Vec<Vec<u16>> = files.iter().map(wide).collect::<Result<_, _>>()?;
    let pointers: Vec<PCWSTR> = wide_paths.iter().map(|w| PCWSTR(w.as_ptr())).collect();

    let mut handle = 0u32;
    // CCH_RM_SESSION_KEY (32) characters plus the terminating NUL.
    let mut key = [0u16; 33];
    // SAFETY: `handle` is a valid out pointer; `key` has room for the
    // session key the function writes.
    let r = unsafe { RmStartSession(&raw mut handle, None, PWSTR(key.as_mut_ptr())) };
    if r.0 != 0 {
        return Err(r.0);
    }
    let session = Session(handle);

    // SAFETY: `pointers` holds NUL-terminated strings that live in
    // `wide_paths` for the duration of the call.
    let r = unsafe { RmRegisterResources(session.0, Some(&pointers), None, None) };
    if r.0 != 0 {
        return Err(r.0);
    }

    let mut needed = 0u32;
    let mut count = 0u32;
    let mut reasons = 0u32;
    let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
    for _ in 0..4 {
        count = infos.len() as u32;
        let ptr = if infos.is_empty() {
            None
        } else {
            Some(infos.as_mut_ptr())
        };
        // SAFETY: `infos` has `count` writable elements (or NULL with count
        // 0, which asks only for the number needed).
        let r = unsafe {
            RmGetList(
                session.0,
                &raw mut needed,
                &raw mut count,
                ptr,
                &raw mut reasons,
            )
        };
        match r.0 {
            0 => break,
            ERROR_MORE_DATA => {
                infos.resize(needed as usize + 2, RM_PROCESS_INFO::default());
            }
            code => return Err(code),
        }
    }
    Ok(infos
        .iter()
        .take(count as usize)
        .map(|i| string_from_wide(&i.strAppName))
        .collect())
}
