//! Handle-based file operations for the data shredder (section 8.2).
//!
//! M-20 (`CreateFileW` with `GENERIC_READ | GENERIC_WRITE | DELETE`, share
//! mode 0, `FILE_FLAG_WRITE_THROUGH | FILE_FLAG_OPEN_REPARSE_POINT`), M-21
//! (`GetFileInformationByHandle`), M-22 (`FindFirstStreamW`), M-23
//! (`FlushFileBuffers`), M-25 (`SetFileInformationByHandle` with
//! `FileRenameInfo`, `FileEndOfFileInfo`, `FileDispositionInfo`) and M-31
//! (`IOCTL_STORAGE_QUERY_PROPERTY`, `StorageDeviceSeekPenaltyProperty`).

use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_BEGIN, FILE_DISPOSITION_INFO,
    FILE_END_OF_FILE_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_WRITE_THROUGH,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_MODE, FileDispositionInfo,
    FileEndOfFileInfo, FileRenameInfo, FindClose, FindFirstStreamW, FindNextStreamW,
    FindStreamInfoStandard, FlushFileBuffers, GetFileInformationByHandle, GetFileSizeEx,
    OPEN_EXISTING, ReadFile, SetFileInformationByHandle, SetFilePointerEx, WIN32_FIND_STREAM_DATA,
    WriteFile,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
};
use windows::core::PCWSTR;

use super::fs::long_path;
use super::{ERROR_HANDLE_EOF, code_of, string_from_wide, wide};

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const DELETE: u32 = 0x0001_0000;
/// `FILE_SHARE_DELETE`
const FILE_SHARE_DELETE_ONLY: u32 = 0x4;

/// What `GetFileInformationByHandle` reports (M-21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandleInfo {
    /// `dwFileAttributes`.
    pub attributes: u32,
    /// `nNumberOfLinks`.
    pub links: u32,
    /// File size in bytes.
    pub size: u64,
}

/// A named data stream of a file (M-22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    /// Name as reported, for example `:secret:$DATA`. The unnamed main
    /// stream is `::$DATA`.
    pub name: String,
    /// Stream size in bytes.
    pub size: u64,
}

/// An open file or stream being shredded. Closed on drop.
pub struct ShredHandle {
    handle: HANDLE,
}

impl Drop for ShredHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

fn open_raw(path_w: &[u16], access: u32, share: u32) -> Result<ShredHandle, u32> {
    // SAFETY: `path_w` is NUL-terminated (built by `wide`/`long_path`); no
    // security attributes or template handle are passed.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path_w.as_ptr()),
            access,
            FILE_SHARE_MODE(share),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_WRITE_THROUGH.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
            None,
        )
    }
    .map_err(|e| code_of(&e))?;
    Ok(ShredHandle { handle })
}

impl ShredHandle {
    /// Opens the file as rule M-20 prescribes. `ERROR_SHARING_VIOLATION`
    /// (32) means another program has it open.
    pub fn open(path: &Path) -> Result<ShredHandle, u32> {
        let w = long_path(path)?;
        open_raw(&w, GENERIC_READ | GENERIC_WRITE | DELETE, 0)
    }

    /// Opens a named stream (`path` + `stream_name`, the latter in the form
    /// reported by [`list_streams`]) for overwriting (M-22).
    ///
    /// The stream is opened while the handle of [`ShredHandle::open`] is
    /// held. That handle has `DELETE` access, so this open has to allow
    /// deletion (`FILE_SHARE_DELETE`) or Windows reports a sharing
    /// violation; reading and writing by others stay excluded.
    pub fn open_stream(path: &Path, stream_name: &str) -> Result<ShredHandle, u32> {
        let mut w = long_path(path)?;
        w.pop();
        if stream_name.contains('\0') {
            return Err(super::ERROR_INVALID_NAME);
        }
        w.extend(stream_name.encode_utf16());
        w.push(0);
        open_raw(&w, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_DELETE_ONLY)
    }

    /// Attributes, link count and size of the open file (M-21).
    pub fn info(&self) -> Result<HandleInfo, u32> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is live; `info` is a valid out pointer.
        unsafe { GetFileInformationByHandle(self.handle, &raw mut info) }
            .map_err(|e| code_of(&e))?;
        Ok(HandleInfo {
            attributes: info.dwFileAttributes,
            links: info.nNumberOfLinks,
            size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        })
    }

    /// Current length of the open stream.
    pub fn size(&self) -> Result<u64, u32> {
        let mut size = 0i64;
        // SAFETY: the handle is live; `size` is a valid out pointer.
        unsafe { GetFileSizeEx(self.handle, &raw mut size) }.map_err(|e| code_of(&e))?;
        Ok(size.max(0) as u64)
    }

    /// Moves the file pointer to offset 0.
    pub fn seek_start(&self) -> Result<(), u32> {
        // SAFETY: the handle is live; the new position is not requested.
        unsafe { SetFilePointerEx(self.handle, 0, None, FILE_BEGIN) }.map_err(|e| code_of(&e))
    }

    /// Writes the whole buffer at the current position.
    pub fn write_all(&self, mut data: &[u8]) -> Result<(), u32> {
        while !data.is_empty() {
            let mut written = 0u32;
            // SAFETY: the handle is live; `data` is a valid slice; `written`
            // is a valid out pointer; no overlapped I/O.
            unsafe { WriteFile(self.handle, Some(data), Some(&raw mut written), None) }
                .map_err(|e| code_of(&e))?;
            if written == 0 {
                return Err(ERROR_HANDLE_EOF);
            }
            data = data.get(written as usize..).unwrap_or(&[]);
        }
        Ok(())
    }

    /// Reads up to `buf.len()` bytes at the current position; 0 means end of
    /// file.
    pub fn read(&self, buf: &mut [u8]) -> Result<usize, u32> {
        let mut read = 0u32;
        // SAFETY: the handle is live; `buf` is a valid writable slice; `read`
        // is a valid out pointer; no overlapped I/O.
        match unsafe { ReadFile(self.handle, Some(buf), Some(&raw mut read), None) } {
            Ok(()) => Ok(read as usize),
            Err(e) if code_of(&e) == ERROR_HANDLE_EOF => Ok(0),
            Err(e) => Err(code_of(&e)),
        }
    }

    /// `FlushFileBuffers` (M-23).
    pub fn flush(&self) -> Result<(), u32> {
        // SAFETY: the handle is live and was opened for writing.
        unsafe { FlushFileBuffers(self.handle) }.map_err(|e| code_of(&e))
    }

    /// Renames the open file to `new_path` (a full path in the same folder)
    /// with `FileRenameInfo`; an existing file is not replaced (M-25).
    pub fn rename(&self, new_path: &Path) -> Result<(), u32> {
        let mut name = wide(new_path)?;
        name.pop();
        let name_bytes = name.len() * 2;
        let offset = core::mem::offset_of!(FILE_RENAME_INFO, FileName);
        let total = offset + name_bytes + 2;
        // 8-byte units keep the buffer aligned for the structure.
        let mut buffer = vec![
            0u64;
            total
                .div_ceil(8)
                .max(size_of::<FILE_RENAME_INFO>().div_ceil(8))
        ];
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: `buffer` is zeroed, aligned and at least `total` bytes
        // long, so the header fields and `name.len()` UTF-16 units after
        // `FileName` are in bounds; the zero fill supplies the terminator
        // and leaves ReplaceIfExists FALSE and RootDirectory NULL.
        unsafe {
            (*info).FileNameLength = name_bytes as u32;
            let dst = (&raw mut (*info).FileName).cast::<u16>();
            core::ptr::copy_nonoverlapping(name.as_ptr(), dst, name.len());
        }
        // SAFETY: the handle is live and has DELETE access; the buffer holds
        // a complete FILE_RENAME_INFO of `total` bytes.
        unsafe {
            SetFileInformationByHandle(
                self.handle,
                FileRenameInfo,
                buffer.as_ptr().cast(),
                total as u32,
            )
        }
        .map_err(|e| code_of(&e))
    }

    /// Sets the length to zero with `FileEndOfFileInfo` (M-25).
    pub fn truncate(&self) -> Result<(), u32> {
        let info = FILE_END_OF_FILE_INFO { EndOfFile: 0 };
        // SAFETY: the handle is live; `info` is a complete structure of the
        // size passed.
        unsafe {
            SetFileInformationByHandle(
                self.handle,
                FileEndOfFileInfo,
                (&raw const info).cast(),
                size_of::<FILE_END_OF_FILE_INFO>() as u32,
            )
        }
        .map_err(|e| code_of(&e))
    }

    /// Marks the file for deletion when the handle closes, with
    /// `FileDispositionInfo` (M-25).
    pub fn mark_for_deletion(&self) -> Result<(), u32> {
        let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
        // SAFETY: the handle is live and has DELETE access; `info` is a
        // complete structure of the size passed.
        unsafe {
            SetFileInformationByHandle(
                self.handle,
                FileDispositionInfo,
                (&raw const info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        }
        .map_err(|e| code_of(&e))
    }
}

/// Lists the data streams of a file with `FindFirstStreamW` /
/// `FindNextStreamW` (M-22), including the unnamed main stream `::$DATA`.
pub fn list_streams(path: &Path) -> Result<Vec<StreamInfo>, u32> {
    let w = long_path(path)?;
    let mut data = WIN32_FIND_STREAM_DATA::default();
    // SAFETY: `w` is NUL-terminated; `data` is the structure that
    // FindStreamInfoStandard fills.
    let handle = match unsafe {
        FindFirstStreamW(
            PCWSTR(w.as_ptr()),
            FindStreamInfoStandard,
            (&raw mut data).cast(),
            None,
        )
    } {
        Ok(h) => h,
        Err(e) if code_of(&e) == ERROR_HANDLE_EOF => return Ok(Vec::new()),
        Err(e) => return Err(code_of(&e)),
    };
    struct Guard(HANDLE);
    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: the find handle is live and closed exactly once.
            let _ = unsafe { FindClose(self.0) };
        }
    }
    let guard = Guard(handle);
    let mut out = Vec::new();
    loop {
        out.push(StreamInfo {
            name: string_from_wide(&data.cStreamName),
            size: data.StreamSize.max(0) as u64,
        });
        // SAFETY: the find handle is live; `data` is valid for writes.
        match unsafe { FindNextStreamW(guard.0, (&raw mut data).cast()) } {
            Ok(()) => {}
            Err(e) if code_of(&e) == ERROR_HANDLE_EOF => break,
            Err(e) => return Err(code_of(&e)),
        }
    }
    Ok(out)
}

/// Asks the drive behind a volume root such as `C:\` whether it has a seek
/// penalty (`IOCTL_STORAGE_QUERY_PROPERTY`, `StorageDeviceSeekPenaltyProperty`).
/// `Ok(false)` is the "looks like flash storage" signal of M-31. An error
/// means the drive did not answer the question.
pub fn incurs_seek_penalty(drive_letter: char) -> Result<bool, u32> {
    if !drive_letter.is_ascii_alphabetic() {
        return Err(super::ERROR_INVALID_NAME);
    }
    let device = format!(r"\\.\{drive_letter}:");
    let w = wide(&device)?;
    // SAFETY: `w` is NUL-terminated; access 0 only allows querying device
    // properties and needs no administrator rights.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            0,
            FILE_SHARE_MODE(0x3),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|e| code_of(&e))?;
    let guard = ShredHandle { handle };
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut descriptor = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut returned = 0u32;
    // SAFETY: input and output buffers are complete structures of the sizes
    // passed; `returned` is a valid out pointer; no overlapped I/O.
    unsafe {
        DeviceIoControl(
            guard.handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some((&raw mut descriptor).cast()),
            size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            Some(&raw mut returned),
            None,
        )
    }
    .map_err(|e| code_of(&e))?;
    if (returned as usize) < size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() {
        return Err(super::ERROR_INVALID_PARAMETER);
    }
    Ok(descriptor.IncursSeekPenalty != 0)
}
