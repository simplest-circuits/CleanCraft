//! WinINet cache API for procedure D-23 (legacy Windows internet cache).
//!
//! Only the four cache functions are used: `FindFirstUrlCacheEntryW`,
//! `FindNextUrlCacheEntryW`, `FindCloseUrlCache`, `DeleteUrlCacheEntryW`.
//! They work on the local cache index and open no connection (G-01).
//! `wininet.dll` is resolved at call time, so the program has no static
//! import of a networking library and starts on systems without it.

use core::ffi::c_void;

use windows::Win32::Foundation::GetLastError;

use super::dynlib::SystemLibrary;
use super::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, wide};

/// `INTERNET_CACHE_ENTRY_INFOW` (64-bit layout).
#[repr(C)]
struct CacheEntryInfoW {
    struct_size: u32,
    source_url_name: *const u16,
    local_file_name: *const u16,
    cache_entry_type: u32,
    use_count: u32,
    hit_rate: u32,
    size_low: u32,
    size_high: u32,
    // Four FILETIME values; each is two 32-bit halves with 4-byte alignment.
    last_modified: [u32; 2],
    expire: [u32; 2],
    last_access: [u32; 2],
    last_sync: [u32; 2],
    header_info: *const u16,
    header_info_size: u32,
    file_extension: *const u16,
    reserved: u32,
}

type FindFirst =
    unsafe extern "system" fn(*const u16, *mut CacheEntryInfoW, *mut u32) -> *mut c_void;
type FindNext = unsafe extern "system" fn(*mut c_void, *mut CacheEntryInfoW, *mut u32) -> i32;
type FindClose = unsafe extern "system" fn(*mut c_void) -> i32;
type DeleteEntry = unsafe extern "system" fn(*const u16) -> i32;

/// One content entry of the WinINet cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    /// The entry's source name, the key for `DeleteUrlCacheEntryW`.
    pub source_name: Vec<u16>,
    /// Size of the cached file in bytes.
    pub size: u64,
}

/// The loaded cache API.
pub struct UrlCache {
    _library: SystemLibrary,
    find_first: FindFirst,
    find_next: FindNext,
    find_close: FindClose,
    delete_entry: DeleteEntry,
}

fn last_error() -> u32 {
    // SAFETY: reads the calling thread's last-error value.
    unsafe { GetLastError() }.0
}

/// Reads the fields the engine needs out of an entry buffer.
fn read_entry(buffer: &[u64]) -> Option<CacheEntry> {
    if size_of_val(buffer) < size_of::<CacheEntryInfoW>() {
        return None;
    }
    // SAFETY: the buffer is 8-byte aligned and at least as large as the
    // structure, which the API has just filled in.
    let info = unsafe { &*buffer.as_ptr().cast::<CacheEntryInfoW>() };
    if info.source_url_name.is_null() {
        return None;
    }
    let start = buffer.as_ptr() as usize;
    let end = start + size_of_val(buffer);
    let mut name = Vec::new();
    let mut p = info.source_url_name;
    loop {
        let address = p as usize;
        // The string must lie inside the buffer the API filled.
        if address < start || address + 2 > end {
            return None;
        }
        // SAFETY: `p` was just checked to point inside `buffer`; the read is
        // unaligned-safe.
        let unit = unsafe { p.read_unaligned() };
        if unit == 0 {
            break;
        }
        name.push(unit);
        // SAFETY: stays within, or one unit past, the checked range; the next
        // iteration re-checks before reading.
        p = unsafe { p.add(1) };
    }
    Some(CacheEntry {
        source_name: name,
        size: (u64::from(info.size_high) << 32) | u64::from(info.size_low),
    })
}

impl UrlCache {
    /// Loads `wininet.dll` from the system directory and resolves the four
    /// cache functions.
    pub fn load() -> Result<UrlCache, u32> {
        let library = SystemLibrary::load("wininet.dll")?;
        let first = library.symbol(c"FindFirstUrlCacheEntryW")?;
        let next = library.symbol(c"FindNextUrlCacheEntryW")?;
        let close = library.symbol(c"FindCloseUrlCache")?;
        let delete = library.symbol(c"DeleteUrlCacheEntryW")?;
        // SAFETY: each export has the documented signature named by the
        // target type; the library stays loaded for the life of `UrlCache`.
        let (find_first, find_next, find_close, delete_entry) = unsafe {
            (
                core::mem::transmute::<super::dynlib::RawSymbol, FindFirst>(first),
                core::mem::transmute::<super::dynlib::RawSymbol, FindNext>(next),
                core::mem::transmute::<super::dynlib::RawSymbol, FindClose>(close),
                core::mem::transmute::<super::dynlib::RawSymbol, DeleteEntry>(delete),
            )
        };
        Ok(UrlCache {
            _library: library,
            find_first,
            find_next,
            find_close,
            delete_entry,
        })
    }

    /// Enumerates the content entries (search pattern NULL, which leaves out
    /// cookies and history) and returns their source names and sizes.
    pub fn entries(&self) -> Result<Vec<CacheEntry>, u32> {
        let mut out = Vec::new();
        // 8-byte units keep the buffer aligned for the structure.
        let mut buffer = vec![0u64; 1024];
        let handle;
        loop {
            let mut size = size_of_val(buffer.as_slice()) as u32;
            // SAFETY: the buffer is writable for `size` bytes and aligned; a
            // NULL pattern is documented.
            let h = unsafe {
                (self.find_first)(core::ptr::null(), buffer.as_mut_ptr().cast(), &raw mut size)
            };
            if !h.is_null() {
                handle = h;
                break;
            }
            match last_error() {
                ERROR_NO_MORE_ITEMS => return Ok(out),
                ERROR_INSUFFICIENT_BUFFER if (size as usize) <= 16 * 1024 * 1024 => {
                    buffer.resize(size as usize / 8 + 2, 0);
                }
                code => return Err(code),
            }
        }
        struct Guard<'a>(&'a UrlCache, *mut c_void);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                // SAFETY: the enumeration handle is live and closed once.
                let _ = unsafe { (self.0.find_close)(self.1) };
            }
        }
        let guard = Guard(self, handle);
        if let Some(e) = read_entry(&buffer) {
            out.push(e);
        }
        loop {
            let mut size = size_of_val(buffer.as_slice()) as u32;
            // SAFETY: `guard.1` is the live enumeration handle; the buffer is
            // writable for `size` bytes and aligned.
            let ok =
                unsafe { (self.find_next)(guard.1, buffer.as_mut_ptr().cast(), &raw mut size) };
            if ok != 0 {
                if let Some(e) = read_entry(&buffer) {
                    out.push(e);
                }
                continue;
            }
            match last_error() {
                ERROR_NO_MORE_ITEMS => break,
                ERROR_INSUFFICIENT_BUFFER if (size as usize) <= 16 * 1024 * 1024 => {
                    buffer.resize(size as usize / 8 + 2, 0);
                }
                code => return Err(code),
            }
        }
        Ok(out)
    }

    /// `DeleteUrlCacheEntryW`. `ERROR_ACCESS_DENIED` (5) means the entry is
    /// in use.
    pub fn delete(&self, source_name: &[u16]) -> Result<(), u32> {
        let name = wide(std::ffi::OsString::from(String::from_utf16_lossy(
            source_name,
        )))?;
        // Use the original units when they contain no NUL, so that a name
        // with unpaired surrogates is passed unchanged.
        let exact: Vec<u16> = if source_name.contains(&0) {
            name
        } else {
            source_name
                .iter()
                .copied()
                .chain(std::iter::once(0))
                .collect()
        };
        // SAFETY: `exact` is a NUL-terminated UTF-16 string.
        let ok = unsafe { (self.delete_entry)(exact.as_ptr()) };
        if ok != 0 { Ok(()) } else { Err(last_error()) }
    }
}
