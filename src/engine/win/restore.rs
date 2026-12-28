//! System Restore call for rule R-25.
//!
//! `SRSetRestorePointW` lives in `srclient.dll`, which Windows Server
//! editions may lack. It is therefore resolved at call time (see
//! [`super::dynlib`]) and never imported statically.

use super::dynlib::SystemLibrary;

/// `BEGIN_SYSTEM_CHANGE`
const BEGIN_SYSTEM_CHANGE: u32 = 100;
/// `END_SYSTEM_CHANGE`
const END_SYSTEM_CHANGE: u32 = 101;
/// `MODIFY_SETTINGS`
const MODIFY_SETTINGS: u32 = 12;

/// `RESTOREPOINTINFOW`; the header declares it with one-byte packing.
#[repr(C, packed(1))]
struct RestorePointInfoW {
    event_type: u32,
    restore_point_type: u32,
    sequence_number: i64,
    description: [u16; 256],
}

/// `STATEMGRSTATUS`; the header declares it with one-byte packing.
#[repr(C, packed(1))]
struct StateMgrStatus {
    status: u32,
    sequence_number: i64,
}

type SrSetRestorePointW =
    unsafe extern "system" fn(*const RestorePointInfoW, *mut StateMgrStatus) -> i32;

fn call(info: &RestorePointInfoW) -> Result<i64, u32> {
    let library = SystemLibrary::load("srclient.dll")?;
    let symbol = library.symbol(c"SRSetRestorePointW")?;
    // SAFETY: the export `SRSetRestorePointW` has the documented signature
    // `BOOL (PRESTOREPOINTINFOW, PSTATEMGRSTATUS)`; converting between
    // function pointer types of the same ABI is sound when called with that
    // signature.
    let function: SrSetRestorePointW = unsafe { core::mem::transmute(symbol) };
    let mut status = StateMgrStatus {
        status: 0,
        sequence_number: 0,
    };
    // SAFETY: both pointers refer to live, correctly laid out structures; the
    // library stays loaded until `library` is dropped after the call.
    let ok = unsafe { function(&raw const *info, &raw mut status) };
    let code = status.status;
    let sequence = status.sequence_number;
    if ok != 0 { Ok(sequence) } else { Err(code) }
}

/// Starts a restore point of type `MODIFY_SETTINGS` with the given
/// description (`BEGIN_SYSTEM_CHANGE`). Returns the sequence number to pass
/// to [`end_restore_point`], or the status code Windows reported (for
/// example when System Restore is disabled, or 126 when the library is not
/// installed).
pub fn begin_restore_point(description: &str) -> Result<i64, u32> {
    let mut info = RestorePointInfoW {
        event_type: BEGIN_SYSTEM_CHANGE,
        restore_point_type: MODIFY_SETTINGS,
        sequence_number: 0,
        description: [0u16; 256],
    };
    let mut text = [0u16; 256];
    // Leave room for the terminating NUL.
    for (slot, unit) in text.iter_mut().take(255).zip(description.encode_utf16()) {
        *slot = unit;
    }
    info.description = text;
    call(&info)
}

/// Ends the change started by [`begin_restore_point`] (`END_SYSTEM_CHANGE`).
pub fn end_restore_point(sequence_number: i64) -> Result<(), u32> {
    let info = RestorePointInfoW {
        event_type: END_SYSTEM_CHANGE,
        restore_point_type: MODIFY_SETTINGS,
        sequence_number,
        description: [0u16; 256],
    };
    call(&info).map(|_| ())
}
