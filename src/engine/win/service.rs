//! Service control for procedure D-20.
//!
//! `ControlService(SERVICE_CONTROL_STOP)` needs the `SERVICE_STOP` right; the
//! handles here are opened with exactly the rights each call needs.

use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
    SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_START,
    SERVICE_STATUS, SERVICE_STOP, StartServiceW,
};
use windows::core::PCWSTR;

use super::{code_of, wide};

/// `SERVICE_STOPPED`
pub const STATE_STOPPED: u32 = 1;
/// `SERVICE_RUNNING`
pub const STATE_RUNNING: u32 = 4;

struct ScHandle(SC_HANDLE);
impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from the service control manager and is
        // closed exactly once.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn open(name: &str, access: u32) -> Result<(ScHandle, ScHandle), u32> {
    let w = wide(name)?;
    // SAFETY: NULL machine and database names select the local, active
    // database.
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
        .map_err(|e| code_of(&e))?;
    let scm = ScHandle(scm);
    // SAFETY: `scm` is live; `w` is a NUL-terminated UTF-16 string.
    let svc =
        unsafe { OpenServiceW(scm.0, PCWSTR(w.as_ptr()), access) }.map_err(|e| code_of(&e))?;
    Ok((scm, ScHandle(svc)))
}

/// Current state of a service (`dwCurrentState`), for example
/// [`STATE_RUNNING`].
pub fn query_state(name: &str) -> Result<u32, u32> {
    let (_scm, svc) = open(name, SERVICE_QUERY_STATUS)?;
    let mut status = SERVICE_STATUS::default();
    // SAFETY: `svc` is live; `status` is a valid out pointer.
    unsafe { QueryServiceStatus(svc.0, &raw mut status) }.map_err(|e| code_of(&e))?;
    Ok(status.dwCurrentState.0)
}

/// Sends `SERVICE_CONTROL_STOP`. Does not wait. Fails with
/// `ERROR_DEPENDENT_SERVICES_RUNNING` (1051) when other running services
/// depend on this one.
pub fn request_stop(name: &str) -> Result<(), u32> {
    let (_scm, svc) = open(name, SERVICE_STOP)?;
    let mut status = SERVICE_STATUS::default();
    // SAFETY: `svc` is live and has SERVICE_STOP; `status` is a valid out
    // pointer.
    unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &raw mut status) }.map_err(|e| code_of(&e))
}

/// Starts a service without arguments. Does not wait.
pub fn request_start(name: &str) -> Result<(), u32> {
    let (_scm, svc) = open(name, SERVICE_START)?;
    // SAFETY: `svc` is live and has SERVICE_START; no arguments are passed.
    unsafe { StartServiceW(svc.0, None) }.map_err(|e| code_of(&e))
}
