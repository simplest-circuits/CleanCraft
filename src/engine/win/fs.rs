//! File-system wrappers.
//!
//! Implements the Win32 side of G-11 (enumeration with `FindFirstFileExW` and
//! `\\?\` paths), G-15 (`DeleteFileW`, `SetFileAttributesW`), G-18
//! (`RemoveDirectoryW`), T-03/T-04 (`GetLogicalDrives`, `GetDriveTypeW`,
//! `GetFileAttributesW`), B-04/B-10/B-30/D-18 (share-mode probes with
//! `CreateFileW`), S-08/F-03 (`MoveFileExW`) and M-30/M-31
//! (`GetVolumeInformationW`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DeleteFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE, FIND_FIRST_EX_FLAGS,
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    FlushFileBuffers, GETFINALPATHNAMEBYHANDLE_FLAGS, GetDriveTypeW, GetFileAttributesExW,
    GetFileAttributesW, GetFileExInfoStandard, GetFinalPathNameByHandleW, GetFullPathNameW,
    GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW, MOVE_FILE_FLAGS, MoveFileExW,
    OPEN_EXISTING, RemoveDirectoryW, SetFileAttributesW, WIN32_FILE_ATTRIBUTE_DATA,
    WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

use super::{code_of, filetime_u64, from_wide, wide};

/// `FILE_ATTRIBUTE_READONLY`
pub const ATTR_READONLY: u32 = 0x1;
/// `FILE_ATTRIBUTE_HIDDEN`
pub const ATTR_HIDDEN: u32 = 0x2;
/// `FILE_ATTRIBUTE_SYSTEM`
pub const ATTR_SYSTEM: u32 = 0x4;
/// `FILE_ATTRIBUTE_DIRECTORY`
pub const ATTR_DIRECTORY: u32 = 0x10;
/// `FILE_ATTRIBUTE_NORMAL`
pub const ATTR_NORMAL: u32 = 0x80;
/// `FILE_ATTRIBUTE_SPARSE_FILE`
pub const ATTR_SPARSE: u32 = 0x200;
/// `FILE_ATTRIBUTE_REPARSE_POINT` (G-12)
pub const ATTR_REPARSE_POINT: u32 = 0x400;
/// `FILE_ATTRIBUTE_COMPRESSED`
pub const ATTR_COMPRESSED: u32 = 0x800;
/// `FILE_ATTRIBUTE_OFFLINE` (G-13)
pub const ATTR_OFFLINE: u32 = 0x1000;
/// `FILE_ATTRIBUTE_RECALL_ON_OPEN` (G-13)
pub const ATTR_RECALL_ON_OPEN: u32 = 0x4_0000;
/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` (G-13)
pub const ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// `GENERIC_READ`
pub const GENERIC_READ: u32 = 0x8000_0000;
/// `GENERIC_WRITE`
pub const GENERIC_WRITE: u32 = 0x4000_0000;
/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`
pub const SHARE_ALL: u32 = 0x7;
/// Share mode 0: no other handle may be open.
pub const SHARE_NONE: u32 = 0;

/// `MOVEFILE_REPLACE_EXISTING`
pub const MOVE_REPLACE_EXISTING: u32 = 0x1;
/// `MOVEFILE_COPY_ALLOWED`
pub const MOVE_COPY_ALLOWED: u32 = 0x2;
/// `MOVEFILE_WRITE_THROUGH`
pub const MOVE_WRITE_THROUGH: u32 = 0x8;

/// `DRIVE_REMOVABLE`
pub const DRIVE_REMOVABLE: u32 = 2;
/// `DRIVE_FIXED`
pub const DRIVE_FIXED: u32 = 3;

/// `FILE_READ_ONLY_VOLUME`
pub const VOL_READ_ONLY: u32 = 0x0008_0000;
/// `FILE_SUPPORTS_INTEGRITY_STREAMS`
pub const VOL_INTEGRITY_STREAMS: u32 = 0x0400_0000;
/// `FILE_SUPPORTS_BLOCK_REFCOUNTING`
pub const VOL_BLOCK_REFCOUNTING: u32 = 0x0800_0000;

/// One entry returned by [`read_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// File or directory name (no path).
    pub name: OsString,
    /// `dwFileAttributes`.
    pub attributes: u32,
    /// Size in bytes as reported by enumeration (G-22).
    pub size: u64,
    /// Creation time, 100 ns ticks since 1601 (UTC).
    pub created: u64,
    /// Last-write time, 100 ns ticks since 1601 (UTC).
    pub last_write: u64,
    /// Last-access time, 100 ns ticks since 1601 (UTC). Used by D-13 only.
    pub last_access: u64,
}

impl DirEntry {
    /// True for a directory entry.
    pub fn is_dir(&self) -> bool {
        self.attributes & ATTR_DIRECTORY != 0
    }
    /// True for a reparse point (junction, symbolic link, mount point…).
    pub fn is_reparse(&self) -> bool {
        self.attributes & ATTR_REPARSE_POINT != 0
    }
}

/// Attributes, size and times of one path, from `GetFileAttributesExW`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    /// `dwFileAttributes`.
    pub attributes: u32,
    /// Size in bytes.
    pub size: u64,
    /// Creation time (FILETIME ticks).
    pub created: u64,
    /// Last-write time (FILETIME ticks).
    pub last_write: u64,
    /// Last-access time (FILETIME ticks).
    pub last_access: u64,
}

/// Returns the absolute form of `path` without touching the disk
/// (`GetFullPathNameW`).
pub fn full_path(path: &Path) -> Result<PathBuf, u32> {
    let w = wide(path)?;
    let mut buf = vec![0u16; 512];
    loop {
        // SAFETY: `w` is NUL-terminated and outlives the call; `buf` is a
        // valid writable slice whose length the wrapper passes along.
        let n = unsafe { GetFullPathNameW(PCWSTR(w.as_ptr()), Some(&mut buf), None) } as usize;
        if n == 0 {
            // SAFETY: reads the calling thread's last-error value.
            return Err(unsafe { GetLastError() }.0);
        }
        if n < buf.len() {
            return Ok(PathBuf::from(from_wide(buf.get(..n).unwrap_or(&[]))));
        }
        buf.resize(n + 1, 0);
    }
}

/// Builds the `\\?\` form of an absolute path (G-11).
///
/// Paths that are already prefixed are returned unchanged. A drive path
/// `C:\x` becomes `\\?\C:\x`; a UNC path `\\srv\share` becomes
/// `\\?\UNC\srv\share`. Relative paths are made absolute first.
pub fn long_path(path: &Path) -> Result<Vec<u16>, u32> {
    use std::os::windows::ffi::OsStrExt;
    const BS: u16 = b'\\' as u16;
    fn is_prefixed(u: &[u16]) -> bool {
        matches!(u, [BS, BS, c, BS, ..] if *c == u16::from(b'?') || *c == u16::from(b'.'))
    }
    let given: Vec<u16> = path.as_os_str().encode_wide().collect();
    if is_prefixed(&given) {
        return wide(path);
    }
    let abs = full_path(path)?;
    let units: Vec<u16> = abs.as_os_str().encode_wide().collect();
    if is_prefixed(&units) {
        return wide(&abs);
    }
    let mut out: Vec<u16> = Vec::with_capacity(units.len() + 8);
    if let [BS, BS, rest @ ..] = units.as_slice() {
        out.extend(r"\\?\UNC\".encode_utf16());
        out.extend_from_slice(rest);
    } else {
        out.extend(r"\\?\".encode_utf16());
        out.extend_from_slice(&units);
    }
    if out.contains(&0) {
        return Err(super::ERROR_INVALID_NAME);
    }
    out.push(0);
    Ok(out)
}

struct FindGuard(HANDLE);
impl Drop for FindGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from FindFirstFileExW and is closed once.
        let _ = unsafe { FindClose(self.0) };
    }
}

fn entry_from(fd: &WIN32_FIND_DATAW) -> DirEntry {
    DirEntry {
        name: from_wide(&fd.cFileName),
        attributes: fd.dwFileAttributes,
        size: (u64::from(fd.nFileSizeHigh) << 32) | u64::from(fd.nFileSizeLow),
        created: filetime_u64(fd.ftCreationTime),
        last_write: filetime_u64(fd.ftLastWriteTime),
        last_access: filetime_u64(fd.ftLastAccessTime),
    }
}

/// Lists the entries of a directory with `FindFirstFileExW`/`FindNextFileW`
/// on a `\\?\` path (G-11). `.` and `..` are left out. Nothing is followed:
/// the caller decides what to do with directories and reparse points.
pub fn read_dir(dir: &Path) -> Result<Vec<DirEntry>, u32> {
    let mut pattern = PathBuf::from(dir);
    pattern.push("*");
    let w = long_path(&pattern)?;
    let mut fd = WIN32_FIND_DATAW::default();
    // SAFETY: `w` is a NUL-terminated UTF-16 string; `fd` is a properly sized
    // WIN32_FIND_DATAW, which is what FindExInfoBasic writes.
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(w.as_ptr()),
            FindExInfoBasic,
            (&raw mut fd).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_FLAGS(0),
        )
    };
    let handle = match handle {
        Ok(h) => FindGuard(h),
        Err(e) => {
            let code = code_of(&e);
            // An empty root directory of a drive reports "file not found".
            if code == super::ERROR_FILE_NOT_FOUND {
                return Ok(Vec::new());
            }
            return Err(code);
        }
    };
    let mut out = Vec::new();
    loop {
        let e = entry_from(&fd);
        if e.name != "." && e.name != ".." {
            out.push(e);
        }
        // SAFETY: the handle is a live find handle; `fd` is valid for writes.
        match unsafe { FindNextFileW(handle.0, &raw mut fd) } {
            Ok(()) => {}
            Err(e) => {
                let code = code_of(&e);
                if code == super::ERROR_NO_MORE_FILES {
                    break;
                }
                return Err(code);
            }
        }
    }
    Ok(out)
}

/// `GetFileAttributesW` on the path exactly as given (no `\\?\` prefix), as
/// rule T-04 asks: the path is interpreted the way Windows would interpret it
/// for a program.
pub fn attributes_plain(path: &str) -> Result<u32, u32> {
    let w = wide(path)?;
    // SAFETY: `w` is a NUL-terminated UTF-16 string.
    let a = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
    if a == u32::MAX {
        // SAFETY: reads the calling thread's last-error value.
        Err(unsafe { GetLastError() }.0)
    } else {
        Ok(a)
    }
}

/// Attributes, size and times of a path (`\\?\` form, G-11).
pub fn file_info(path: &Path) -> Result<FileInfo, u32> {
    let w = long_path(path)?;
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: `w` is NUL-terminated; `data` is the structure that
    // GetFileExInfoStandard fills.
    unsafe {
        GetFileAttributesExW(
            PCWSTR(w.as_ptr()),
            GetFileExInfoStandard,
            (&raw mut data).cast(),
        )
    }
    .map_err(|e| code_of(&e))?;
    Ok(FileInfo {
        attributes: data.dwFileAttributes,
        size: (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
        created: filetime_u64(data.ftCreationTime),
        last_write: filetime_u64(data.ftLastWriteTime),
        last_access: filetime_u64(data.ftLastAccessTime),
    })
}

/// `DeleteFileW` (G-15).
pub fn delete_file(path: &Path) -> Result<(), u32> {
    let w = long_path(path)?;
    // SAFETY: `w` is a NUL-terminated UTF-16 string.
    unsafe { DeleteFileW(PCWSTR(w.as_ptr())) }.map_err(|e| code_of(&e))
}

/// `RemoveDirectoryW` (G-18). Fails if the directory is not empty.
pub fn remove_dir(path: &Path) -> Result<(), u32> {
    let w = long_path(path)?;
    // SAFETY: `w` is a NUL-terminated UTF-16 string.
    unsafe { RemoveDirectoryW(PCWSTR(w.as_ptr())) }.map_err(|e| code_of(&e))
}

/// `SetFileAttributesW` (G-15, clearing the read-only attribute).
pub fn set_attributes(path: &Path, attributes: u32) -> Result<(), u32> {
    let w = long_path(path)?;
    // SAFETY: `w` is a NUL-terminated UTF-16 string.
    unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }
        .map_err(|e| code_of(&e))
}

/// `MoveFileExW` with the given `MOVE_*` flags (S-08, S-09, F-03). The flag
/// `MOVEFILE_DELAY_UNTIL_REBOOT` is refused here, so rule G-17 holds for the
/// whole crate.
pub fn move_file(from: &Path, to: &Path, flags: u32) -> Result<(), u32> {
    const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 0x4;
    if flags & MOVEFILE_DELAY_UNTIL_REBOOT != 0 {
        return Err(super::ERROR_INVALID_PARAMETER);
    }
    let a = long_path(from)?;
    let b = long_path(to)?;
    // SAFETY: both buffers are NUL-terminated UTF-16 strings.
    unsafe {
        MoveFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            MOVE_FILE_FLAGS(flags),
        )
    }
    .map_err(|e| code_of(&e))
}

/// Bit mask of the drive letters that exist (`GetLogicalDrives`, T-03).
pub fn logical_drives() -> u32 {
    // SAFETY: no arguments; returns a bit mask.
    unsafe { GetLogicalDrives() }
}

/// `GetDriveTypeW` for a root such as `C:\` (T-03, M-30).
pub fn drive_type(root: &str) -> u32 {
    match wide(root) {
        // SAFETY: `w` is a NUL-terminated UTF-16 string.
        Ok(w) => unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) },
        Err(_) => 0,
    }
}

/// File-system flags of the volume with the given root (`C:\`), from
/// `GetVolumeInformationW` (M-30, M-31).
pub fn volume_flags(root: &str) -> Result<u32, u32> {
    let w = wide(root)?;
    let mut flags = 0u32;
    // SAFETY: `w` is NUL-terminated; `flags` is a valid out pointer; the
    // optional buffers are not requested.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(w.as_ptr()),
            None,
            None,
            None,
            Some(&raw mut flags),
            None,
        )
    }
    .map_err(|e| code_of(&e))?;
    Ok(flags)
}

/// Root of the volume a path lies on (`GetVolumePathNameW`), for example
/// `C:\`.
pub fn volume_root(path: &Path) -> Result<String, u32> {
    let w = wide(path)?;
    let mut buf = vec![0u16; w.len() + 8];
    // SAFETY: `w` is NUL-terminated; `buf` is a valid writable slice.
    unsafe { GetVolumePathNameW(PCWSTR(w.as_ptr()), &mut buf) }.map_err(|e| code_of(&e))?;
    Ok(super::string_from_wide(&buf))
}

/// Opens an existing file with the given access and share mode and closes it
/// again at once, without reading or writing.
///
/// Used as the "is another handle open?" probe of B-04 (3), B-10, B-30 and
/// D-18: the caller looks for `ERROR_SHARING_VIOLATION` (32).
pub fn probe_open(path: &Path, access: u32, share: u32) -> Result<(), u32> {
    let w = long_path(path)?;
    // SAFETY: `w` is NUL-terminated; no security attributes or template.
    let h = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            access,
            FILE_SHARE_MODE(share),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|e| code_of(&e))?;
    // SAFETY: `h` is a valid handle we own; closed exactly once.
    let _ = unsafe { CloseHandle(h) };
    Ok(())
}

/// `GetFinalPathNameByHandleW`: where an open file really lies, as
/// `\\?\C:\…`, with every link on the way resolved.
pub fn final_path(file: &std::fs::File) -> Result<PathBuf, u32> {
    use std::os::windows::io::AsRawHandle;
    let h = HANDLE(file.as_raw_handle());
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the handle belongs to `file`, which is borrowed for the
        // call; the binding passes the length of `buffer`.
        let length =
            unsafe { GetFinalPathNameByHandleW(h, &mut buffer, GETFINALPATHNAMEBYHANDLE_FLAGS(0)) }
                as usize;
        if length == 0 {
            // SAFETY: no preconditions.
            return Err(unsafe { GetLastError() }.0);
        }
        // Longer than the buffer: the length that is needed.
        if length > buffer.len() {
            buffer.resize(length, 0);
            continue;
        }
        return Ok(PathBuf::from(from_wide(&buffer)));
    }
}

/// Flushes a file that was written through `std::fs` (F-03: "write, flush,
/// then replace").
pub fn flush_file(file: &std::fs::File) -> Result<(), u32> {
    use std::os::windows::io::AsRawHandle;
    let h = HANDLE(file.as_raw_handle());
    // SAFETY: the handle belongs to `file`, which is borrowed for the call.
    unsafe { FlushFileBuffers(h) }.map_err(|e| code_of(&e))
}

/// Turns the empty folder `dir` into a junction to `target`, also while
/// another handle holds it open: what a program would do that wants to
/// redirect a deletion (W-13). `mklink` cannot do this.
#[cfg(test)]
pub fn turn_into_junction(dir: &Path, target: &Path) -> Result<(), u32> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::IO::DeviceIoControl;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    const BACKUP_SEMANTICS_OPEN_REPARSE_POINT: u32 = 0x0220_0000;
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    let folder = std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .share_mode(SHARE_ALL)
        .custom_flags(BACKUP_SEMANTICS_OPEN_REPARSE_POINT)
        .open(dir)
        .map_err(|e| e.raw_os_error().map_or(0, i32::cast_unsigned))?;
    let name: Vec<u8> = std::ffi::OsStr::new(r"\??\")
        .encode_wide()
        .chain(target.as_os_str().encode_wide())
        .flat_map(u16::to_le_bytes)
        .collect();
    let length = u16::try_from(name.len()).expect("short path");
    let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    // Length of what follows, reserved, then offset and length of the
    // target and of the name to show (empty), both ending with a zero.
    for number in [length + 12, 0, 0, length, length + 2, 0] {
        data.extend_from_slice(&number.to_le_bytes());
    }
    data.extend_from_slice(&name);
    data.extend_from_slice(&[0; 4]);
    // SAFETY: the handle belongs to `folder`; `data` is a complete reparse
    // buffer that lives for the call.
    unsafe {
        DeviceIoControl(
            HANDLE(folder.as_raw_handle()),
            FSCTL_SET_REPARSE_POINT,
            Some(data.as_ptr().cast()),
            u32::try_from(data.len()).expect("short"),
            None,
            0,
            None,
            None,
        )
    }
    .map_err(|e| code_of(&e))
}
