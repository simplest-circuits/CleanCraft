//! Starting other programs.
//!
//! Implements the Win32 side of P-05 and R-22: `CreateProcessW` with
//! `lpApplicationName = NULL`. That is the only way this program starts
//! another one. There is no `ShellExecuteExW` and no verb `runas`: CleanCraft
//! never elevates itself and never asks Windows to elevate a program it
//! starts (rule 3 of ArtCraft's process rules).
//!
//! Nothing in the engine starts a program by bare name: callers pass full
//! paths (R-22, P-05; rule 4). `CREATE_NO_WINDOW` is used only for
//! `reg.exe`, whose result the user sees in the result list (rule 5).

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_CREATION_FLAGS,
    PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use super::{code_of, wide};

/// A started process. The handle is closed on drop; the process itself keeps
/// running.
pub struct Process {
    handle: HANDLE,
}

// SAFETY: a process handle is a kernel object reference that may be used and
// closed from any thread; `Process` gives no shared mutable access to it.
unsafe impl Send for Process {}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

impl Process {
    /// Waits up to `timeout_ms` milliseconds. Returns the exit code when the
    /// process has ended, `Ok(None)` when it is still running.
    pub fn wait(&self, timeout_ms: u32) -> Result<Option<u32>, u32> {
        // SAFETY: the handle is a live process handle owned by `self`.
        let r = unsafe { WaitForSingleObject(self.handle, timeout_ms) };
        if r == WAIT_TIMEOUT {
            return Ok(None);
        }
        if r != WAIT_OBJECT_0 {
            // SAFETY: reads the calling thread's last-error value.
            return Err(unsafe { windows::Win32::Foundation::GetLastError() }.0);
        }
        let mut code = 0u32;
        // SAFETY: the handle is live; `code` is a valid out pointer.
        unsafe { GetExitCodeProcess(self.handle, &raw mut code) }.map_err(|e| code_of(&e))?;
        Ok(Some(code))
    }

    /// True while the process has not ended (P-06, "uninstaller running").
    pub fn is_running(&self) -> bool {
        matches!(self.wait(0), Ok(None))
    }
}

/// Starts a command line with `CreateProcessW` and `lpApplicationName = NULL`
/// (P-05). The command line must already carry quotation marks around an
/// executable path that contains spaces.
pub fn spawn_command_line(command_line: &str) -> Result<Process, u32> {
    spawn(command_line, PROCESS_CREATION_FLAGS(0))
}

/// Like [`spawn_command_line`], with `CREATE_NO_WINDOW`, so that a console
/// program (`reg.exe`, R-22) does not open a console window.
pub fn spawn_command_line_hidden(command_line: &str) -> Result<Process, u32> {
    spawn(command_line, CREATE_NO_WINDOW)
}

fn spawn(command_line: &str, flags: PROCESS_CREATION_FLAGS) -> Result<Process, u32> {
    // CreateProcessW may modify the buffer, so it must be writable.
    let mut cmd = wide(command_line)?;
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: `cmd` is a writable NUL-terminated buffer; `startup` has its
    // size set; `info` is a valid out pointer; no handles are inherited.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            false,
            flags,
            None,
            PCWSTR::null(),
            &raw const startup,
            &raw mut info,
        )
    }
    .map_err(|e| code_of(&e))?;
    // SAFETY: the thread handle was returned to us and is not needed.
    let _ = unsafe { CloseHandle(info.hThread) };
    Ok(Process {
        handle: info.hProcess,
    })
}
