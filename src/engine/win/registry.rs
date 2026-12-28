//! Registry wrappers.
//!
//! Implements the Win32 side of R-05 (raw value reading; strings may lack a
//! terminating NUL), R-06 (`KEY_WOW64_64KEY` / `KEY_WOW64_32KEY` views), R-09
//! (`RegDeleteValueW`, `RegDeleteTreeW`, `RegDeleteKeyExW`, least access
//! rights) and R-23 (`RegCreateKeyExW`, `RegSetValueExW`).

use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY,
    KEY_WOW64_64KEY, REG_CREATE_KEY_DISPOSITION, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteTreeW, RegDeleteValueW,
    RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::core::{PCWSTR, PWSTR};

use super::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, string_from_wide, wide};

/// `REG_SZ`
pub const REG_SZ: u32 = 1;
/// `REG_EXPAND_SZ`
pub const REG_EXPAND_SZ: u32 = 2;
/// `REG_BINARY`
pub const REG_BINARY: u32 = 3;
/// `REG_DWORD`
pub const REG_DWORD: u32 = 4;
/// `REG_MULTI_SZ`
pub const REG_MULTI_SZ: u32 = 7;

/// `KEY_QUERY_VALUE`
pub const ACCESS_QUERY_VALUE: u32 = 0x1;
/// `KEY_SET_VALUE`
pub const ACCESS_SET_VALUE: u32 = 0x2;
/// `KEY_CREATE_SUB_KEY`
pub const ACCESS_CREATE_SUB_KEY: u32 = 0x4;
/// `KEY_ENUMERATE_SUB_KEYS`
pub const ACCESS_ENUMERATE_SUB_KEYS: u32 = 0x8;
/// `DELETE`
pub const ACCESS_DELETE: u32 = 0x1_0000;
/// The rights a scan needs (R-09): `KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS`.
pub const ACCESS_SCAN: u32 = ACCESS_QUERY_VALUE | ACCESS_ENUMERATE_SUB_KEYS;

/// A predefined registry root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hive {
    /// `HKEY_LOCAL_MACHINE`
    LocalMachine,
    /// `HKEY_CURRENT_USER`
    CurrentUser,
    /// `HKEY_CLASSES_ROOT`
    ClassesRoot,
}

impl Hive {
    fn handle(self) -> HKEY {
        match self {
            Hive::LocalMachine => HKEY_LOCAL_MACHINE,
            Hive::CurrentUser => HKEY_CURRENT_USER,
            Hive::ClassesRoot => HKEY_CLASSES_ROOT,
        }
    }
}

/// The registry view a key is opened in (R-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    /// 64-bit view (`KEY_WOW64_64KEY`). Also used for keys that are shared
    /// between the views.
    Bit64,
    /// 32-bit view (`KEY_WOW64_32KEY`).
    Bit32,
}

impl View {
    fn flag(self) -> u32 {
        match self {
            View::Bit64 => KEY_WOW64_64KEY.0,
            View::Bit32 => KEY_WOW64_32KEY.0,
        }
    }
}

/// One registry value exactly as stored: name, numeric type and raw bytes
/// (R-21: "written back unchanged, so no type needs interpreting").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawValue {
    /// Value name; empty for the default value.
    pub name: String,
    /// Type as returned by the registry.
    pub kind: u32,
    /// Raw data bytes.
    pub data: Vec<u8>,
}

impl RawValue {
    /// The value as text if its type is `REG_SZ` or `REG_EXPAND_SZ` (R-05).
    /// Copes with a missing terminating NUL and an odd byte count; the text
    /// ends at the first NUL.
    pub fn as_string(&self) -> Option<String> {
        if self.kind != REG_SZ && self.kind != REG_EXPAND_SZ {
            return None;
        }
        Some(utf16_text(&self.data))
    }

    /// The strings of a `REG_MULTI_SZ` value; empty strings are dropped.
    pub fn as_multi_string(&self) -> Option<Vec<String>> {
        if self.kind != REG_MULTI_SZ {
            return None;
        }
        let units = utf16_units(&self.data);
        Some(
            units
                .split(|&c| c == 0)
                .filter(|s| !s.is_empty())
                .map(String::from_utf16_lossy)
                .collect(),
        )
    }

    /// The value as a number if it is a `REG_DWORD`, or a `REG_BINARY` of at
    /// least four bytes (little endian), as rule D-13 allows for `Flags` and
    /// `LastAccess`.
    pub fn as_u32(&self) -> Option<u32> {
        if self.kind != REG_DWORD && self.kind != REG_BINARY {
            return None;
        }
        let bytes: [u8; 4] = self.data.get(..4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }
}

fn utf16_units(data: &[u8]) -> Vec<u16> {
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect()
}

fn utf16_text(data: &[u8]) -> String {
    string_from_wide(&utf16_units(data))
}

/// Encodes text as `REG_SZ` data (UTF-16 little endian with terminating NUL).
pub fn encode_sz(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn check(e: WIN32_ERROR) -> Result<(), u32> {
    if e == ERROR_SUCCESS { Ok(()) } else { Err(e.0) }
}

/// An open registry key. Closed on drop.
pub struct Key {
    handle: HKEY,
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed once.
        let _ = unsafe { RegCloseKey(self.handle) };
    }
}

impl Key {
    /// Opens `hive\path` in the given view with the given `ACCESS_*` rights.
    /// An empty `path` opens the hive root itself.
    pub fn open(hive: Hive, path: &str, view: View, access: u32) -> Result<Key, u32> {
        let w = wide(path)?;
        let mut out = HKEY::default();
        // SAFETY: `w` is NUL-terminated; `out` is a valid out pointer.
        check(unsafe {
            RegOpenKeyExW(
                hive.handle(),
                PCWSTR(w.as_ptr()),
                None,
                REG_SAM_FLAGS(access | view.flag()),
                &raw mut out,
            )
        })?;
        Ok(Key { handle: out })
    }

    /// Opens or creates `hive\path` (R-23). Returns the key and whether it
    /// was newly created.
    pub fn create(hive: Hive, path: &str, view: View, access: u32) -> Result<(Key, bool), u32> {
        let w = wide(path)?;
        let mut out = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: `w` is NUL-terminated; out pointers are valid; no class
        // string and no security attributes are passed.
        check(unsafe {
            RegCreateKeyExW(
                hive.handle(),
                PCWSTR(w.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                REG_SAM_FLAGS(access | view.flag()),
                None,
                &raw mut out,
                Some(&raw mut disposition),
            )
        })?;
        // REG_CREATED_NEW_KEY is 1.
        Ok((Key { handle: out }, disposition.0 == 1))
    }

    /// Names of the direct sub-keys.
    pub fn subkey_names(&self) -> Result<Vec<String>, u32> {
        let mut max_len = 0u32;
        // SAFETY: only the "longest sub-key name" out pointer is requested.
        check(unsafe {
            RegQueryInfoKeyW(
                self.handle,
                None,
                None,
                None,
                None,
                Some(&raw mut max_len),
                None,
                None,
                None,
                None,
                None,
                None,
            )
        })?;
        let mut names = Vec::new();
        let mut buf = vec![0u16; max_len as usize + 2];
        let mut index = 0u32;
        loop {
            let mut len = buf.len() as u32;
            // SAFETY: `buf` has `len` writable units; `len` is updated.
            let r = unsafe {
                RegEnumKeyExW(
                    self.handle,
                    index,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &raw mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            match r.0 {
                0 => {
                    names.push(String::from_utf16_lossy(
                        buf.get(..len as usize).unwrap_or(&[]),
                    ));
                    index += 1;
                }
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA => {
                    // A longer key appeared since RegQueryInfoKeyW.
                    let grown = buf.len() * 2;
                    if grown > 70_000 {
                        return Err(ERROR_MORE_DATA);
                    }
                    buf.resize(grown, 0);
                }
                code => return Err(code),
            }
        }
        Ok(names)
    }

    /// All values of the key with their raw data.
    pub fn values(&self) -> Result<Vec<RawValue>, u32> {
        let mut max_name = 0u32;
        let mut max_data = 0u32;
        // SAFETY: only the two "longest" out pointers are requested.
        check(unsafe {
            RegQueryInfoKeyW(
                self.handle,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(&raw mut max_name),
                Some(&raw mut max_data),
                None,
                None,
            )
        })?;
        let mut out = Vec::new();
        let mut name = vec![0u16; max_name as usize + 2];
        let mut data = vec![0u8; max_data as usize + 2];
        let mut index = 0u32;
        loop {
            let mut name_len = name.len() as u32;
            let mut data_len = data.len() as u32;
            let mut kind = 0u32;
            // SAFETY: both buffers are writable for the lengths passed; the
            // lengths and the type are valid out pointers.
            let r = unsafe {
                RegEnumValueW(
                    self.handle,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &raw mut name_len,
                    None,
                    Some(&raw mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&raw mut data_len),
                )
            };
            match r.0 {
                0 => {
                    out.push(RawValue {
                        name: String::from_utf16_lossy(
                            name.get(..name_len as usize).unwrap_or(&[]),
                        ),
                        kind,
                        data: data.get(..data_len as usize).unwrap_or(&[]).to_vec(),
                    });
                    index += 1;
                }
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA => {
                    let grown_name = name.len() * 2;
                    let grown_data = (data_len as usize).max(data.len() * 2);
                    if grown_name > 70_000 || grown_data > 64 * 1024 * 1024 {
                        return Err(ERROR_MORE_DATA);
                    }
                    name.resize(grown_name, 0);
                    data.resize(grown_data, 0);
                }
                code => return Err(code),
            }
        }
        Ok(out)
    }

    /// One value by name (`""` is the default value). `Ok(None)` if the value
    /// does not exist.
    pub fn value(&self, name: &str) -> Result<Option<RawValue>, u32> {
        let w = wide(name)?;
        let mut data = vec![0u8; 512];
        loop {
            let mut len = data.len() as u32;
            let mut kind = REG_VALUE_TYPE::default();
            // SAFETY: `w` is NUL-terminated; `data` is writable for `len`
            // bytes; `kind` and `len` are valid out pointers.
            let r = unsafe {
                RegQueryValueExW(
                    self.handle,
                    PCWSTR(w.as_ptr()),
                    None,
                    Some(&raw mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&raw mut len),
                )
            };
            match r.0 {
                0 => {
                    data.truncate(len as usize);
                    return Ok(Some(RawValue {
                        name: name.to_owned(),
                        kind: kind.0,
                        data,
                    }));
                }
                super::ERROR_FILE_NOT_FOUND => return Ok(None),
                ERROR_MORE_DATA => {
                    let grown = (len as usize).max(data.len() * 2);
                    if grown > 64 * 1024 * 1024 {
                        return Err(ERROR_MORE_DATA);
                    }
                    data.resize(grown, 0);
                }
                code => return Err(code),
            }
        }
    }

    /// Writes a value with the given numeric type and raw bytes
    /// (`RegSetValueExW`, R-23).
    pub fn set_value(&self, name: &str, kind: u32, data: &[u8]) -> Result<(), u32> {
        let w = wide(name)?;
        // SAFETY: `w` is NUL-terminated; `data` is a valid slice.
        check(unsafe {
            RegSetValueExW(
                self.handle,
                PCWSTR(w.as_ptr()),
                None,
                REG_VALUE_TYPE(kind),
                Some(data),
            )
        })
    }

    /// `RegDeleteValueW` (R-09). The key needs `ACCESS_SET_VALUE`.
    pub fn delete_value(&self, name: &str) -> Result<(), u32> {
        let w = wide(name)?;
        // SAFETY: `w` is a NUL-terminated UTF-16 string.
        check(unsafe { RegDeleteValueW(self.handle, PCWSTR(w.as_ptr())) })
    }

    /// `RegDeleteTreeW` with a NULL sub-key: removes all values and sub-keys
    /// of this key, leaving the key itself (R-09, first step).
    pub fn delete_contents(&self) -> Result<(), u32> {
        // SAFETY: a NULL sub-key name is documented to mean "this key".
        check(unsafe { RegDeleteTreeW(self.handle, PCWSTR::null()) })
    }

    /// `RegDeleteKeyExW` with the view flag: removes the (empty) sub-key
    /// `name` of this key (R-09, second step).
    pub fn delete_subkey(&self, name: &str, view: View) -> Result<(), u32> {
        let w = wide(name)?;
        // SAFETY: `w` is a NUL-terminated UTF-16 string.
        check(unsafe { RegDeleteKeyExW(self.handle, PCWSTR(w.as_ptr()), view.flag(), None) })
    }
}

/// True if `hive\path` can be opened for reading in the given view; `Ok(false)`
/// only for "not found" (R-14 test A). Any other error is returned.
pub fn key_exists(hive: Hive, path: &str, view: View) -> Result<bool, u32> {
    match Key::open(hive, path, view, ACCESS_QUERY_VALUE) {
        Ok(_) => Ok(true),
        Err(super::ERROR_FILE_NOT_FOUND) | Err(super::ERROR_PATH_NOT_FOUND) => Ok(false),
        Err(code) => Err(code),
    }
}
