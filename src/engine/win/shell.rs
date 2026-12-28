//! Shell wrappers.
//!
//! Implements the Win32 side of D-22 (`SHQueryRecycleBinW`,
//! `SHEmptyRecycleBinW`), R-14 (`SHChangeNotify(SHCNE_ASSOCCHANGED)`) and
//! S-04..S-06 (reading a shortcut through `CLSID_ShellLink`, `IPersistFile`
//! and `IShellLinkDataList`; `IShellLinkW::Resolve` is never called).

use std::path::Path;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM,
};
use windows::Win32::UI::Shell::{
    IShellLinkDataList, IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO,
    SHQueryRecycleBinW, SLGP_RAWPATH, ShellLink,
};
use windows::core::{Interface, PCWSTR, PWSTR};

use super::{string_from_wide, wide};

/// `SLDF_HAS_DARWINID`: "a special Windows Installer link" (S-05).
pub const SLDF_HAS_DARWINID: u32 = 0x1000;

/// Size and item count of the recycle bin of one drive root such as `C:\`
/// (`SHQueryRecycleBinW`, D-22). The error is the HRESULT.
pub fn recycle_bin_query(root: &str) -> Result<(u64, u64), u32> {
    let w = wide(root)?;
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `w` is NUL-terminated; `info` has `cbSize` set as required.
    unsafe { SHQueryRecycleBinW(PCWSTR(w.as_ptr()), &raw mut info) }
        .map_err(|e| e.code().0 as u32)?;
    let size = info.i64Size;
    let items = info.i64NumItems;
    Ok((size.max(0) as u64, items.max(0) as u64))
}

/// Empties the recycle bin of one drive root (`SHEmptyRecycleBinW` with
/// `SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND`, D-22). The
/// error is the HRESULT.
pub fn recycle_bin_empty(root: &str) -> Result<(), u32> {
    let w = wide(root)?;
    // SAFETY: `w` is NUL-terminated; no owner window is passed.
    unsafe {
        SHEmptyRecycleBinW(
            None,
            PCWSTR(w.as_ptr()),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    }
    .map_err(|e| e.code().0 as u32)
}

/// `SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, NULL, NULL)` (R-14).
pub fn notify_association_changed() {
    // SAFETY: both item pointers are NULL, as documented for this event.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Keeps COM initialised on the current thread for as long as it lives.
/// Shortcut functions need one on the thread that calls them.
pub struct ComApartment {
    uninitialize: bool,
    /// A raw pointer makes the type neither `Send` nor `Sync`: COM must be
    /// uninitialised on the thread that initialised it.
    _this_thread_only: core::marker::PhantomData<*const ()>,
}

impl ComApartment {
    /// Initialises a single-threaded apartment on this thread. If the thread
    /// already uses another model, COM stays as it is and is still usable.
    pub fn new() -> ComApartment {
        // SAFETY: plain COM initialisation for the calling thread; the
        // matching CoUninitialize runs in Drop on the same thread because
        // the type is not Send.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        ComApartment {
            uninitialize: hr.is_ok(),
            _this_thread_only: core::marker::PhantomData,
        }
    }
}

impl Default for ComApartment {
    fn default() -> Self {
        ComApartment::new()
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: balances the successful CoInitializeEx of `new` on the
            // same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// What a shortcut file says about its target (S-05, S-06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutData {
    /// `IShellLinkDataList::GetFlags`.
    pub flags: u32,
    /// `GetPath(SLGP_RAWPATH)`; `None` when it returned `S_FALSE` (the target
    /// is not a file-system path).
    pub raw_path: Option<String>,
    /// `GetPath(0)`; `None` when it returned `S_FALSE`.
    pub plain_path: Option<String>,
}

fn get_path(link: &IShellLinkW, flags: u32) -> Result<Option<String>, u32> {
    let mut buf = vec![0u16; 32_768];
    // SAFETY: calls IShellLinkW::GetPath through its vtable so that the raw
    // HRESULT (S_OK or S_FALSE) is visible; the buffer is writable for the
    // length passed and no find data is requested.
    let hr = unsafe {
        (Interface::vtable(link).GetPath)(
            Interface::as_raw(link),
            PWSTR(buf.as_mut_ptr()),
            buf.len() as i32,
            core::ptr::null_mut(),
            flags,
        )
    };
    if hr.is_err() {
        return Err(hr.0 as u32);
    }
    // S_FALSE is 1.
    if hr.0 == 1 {
        return Ok(None);
    }
    Ok(Some(string_from_wide(&buf)))
}

/// Loads a `.lnk` file with `IPersistFile::Load(path, STGM_READ)` and reads
/// its flags and target paths. Needs a [`ComApartment`] on the calling
/// thread. The error is the HRESULT of the failing call.
pub fn read_shortcut(path: &Path) -> Result<ShortcutData, u32> {
    let w = wide(path)?;
    // SAFETY: standard in-process creation of the shell link object.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| e.code().0 as u32)?;
    let file: IPersistFile = link.cast().map_err(|e| e.code().0 as u32)?;
    // STGM_READ is 0.
    // SAFETY: `w` is a NUL-terminated UTF-16 path.
    unsafe { file.Load(PCWSTR(w.as_ptr()), STGM(0)) }.map_err(|e| e.code().0 as u32)?;
    let data: IShellLinkDataList = link.cast().map_err(|e| e.code().0 as u32)?;
    // SAFETY: plain getter on a live interface.
    let flags = unsafe { data.GetFlags() }.map_err(|e| e.code().0 as u32)?;
    let raw_path = get_path(&link, SLGP_RAWPATH.0 as u32)?;
    let plain_path = get_path(&link, 0)?;
    Ok(ShortcutData {
        flags,
        raw_path,
        plain_path,
    })
}

/// Creates a `.lnk` file that points to `target`. Used by the tests and by
/// demo mode to build their fixtures; the product never creates a shortcut
/// on the real PC.
pub fn create_shortcut(link_path: &Path, target: &str) -> Result<(), u32> {
    let target_w = wide(target)?;
    let link_w = wide(link_path)?;
    // SAFETY: standard in-process creation of the shell link object.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| e.code().0 as u32)?;
    // SAFETY: `target_w` is a NUL-terminated UTF-16 string.
    unsafe { link.SetPath(PCWSTR(target_w.as_ptr())) }.map_err(|e| e.code().0 as u32)?;
    let file: IPersistFile = link.cast().map_err(|e| e.code().0 as u32)?;
    // SAFETY: `link_w` is a NUL-terminated UTF-16 path.
    unsafe { file.Save(PCWSTR(link_w.as_ptr()), true) }.map_err(|e| e.code().0 as u32)
}
