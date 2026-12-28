//! Run-time loading of optional system libraries.
//!
//! Some DLLs are not present on every Windows edition (`srclient.dll` for
//! System Restore is missing on Windows Server; rule R-25). A static import
//! of such a DLL would stop the program from starting there, so the engine
//! loads these libraries when the function is needed:
//! `LoadLibraryExW(name, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32)` and
//! `GetProcAddress`. The search flag restricts the lookup to the system
//! directory, so a DLL of the same name next to the program is never loaded.

use std::ffi::CStr;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, PCWSTR};

use super::{code_of, wide};

/// A library loaded from the system directory. Unloaded on drop.
pub struct SystemLibrary(HMODULE);

/// Address of an exported function. Only meaningful to the `win` modules,
/// which convert it to the documented signature.
pub(super) type RawSymbol = unsafe extern "system" fn() -> isize;

impl SystemLibrary {
    /// Loads `name` (a bare file name such as `srclient.dll`) from the system
    /// directory. Returns the Win32 error code if it is not there.
    pub fn load(name: &str) -> Result<SystemLibrary, u32> {
        if name.contains(['\\', '/', ':']) {
            return Err(super::ERROR_INVALID_NAME);
        }
        let w = wide(name)?;
        // SAFETY: `w` is a NUL-terminated UTF-16 string; the file handle
        // parameter is reserved and passed as NULL.
        let module =
            unsafe { LoadLibraryExW(PCWSTR(w.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                .map_err(|e| code_of(&e))?;
        Ok(SystemLibrary(module))
    }

    /// Looks up an exported function.
    pub(super) fn symbol(&self, name: &CStr) -> Result<RawSymbol, u32> {
        // SAFETY: the module handle is live for as long as `self`; `name` is
        // a NUL-terminated ANSI string.
        unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) }
            .ok_or(super::ERROR_PROC_NOT_FOUND)
    }
}

impl Drop for SystemLibrary {
    fn drop(&mut self) {
        // SAFETY: the module was loaded by `load` and is released once.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}
