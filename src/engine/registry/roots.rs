//! Where the logical registry hives live.
//!
//! Every registry function of the engine takes a [`RegRoots`] instead of
//! using `HKEY_LOCAL_MACHINE` and friends directly. Production code passes
//! [`RegRoots::system`]; tests pass roots that map all three hives into a
//! private subtree of `HKEY_CURRENT_USER`, so no test can touch a real key.

use serde::{Deserialize, Serialize};

use crate::engine::win::registry::{ACCESS_SCAN, Hive, Key, RawValue, View};

/// A logical hive as written in backups and shown to the user (R-21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LogicalHive {
    /// `HKEY_LOCAL_MACHINE`
    #[serde(rename = "HKLM")]
    Hklm,
    /// `HKEY_CURRENT_USER`
    #[serde(rename = "HKCU")]
    Hkcu,
}

impl LogicalHive {
    /// `HKLM` or `HKCU`.
    pub fn short_name(self) -> &'static str {
        match self {
            LogicalHive::Hklm => "HKLM",
            LogicalHive::Hkcu => "HKCU",
        }
    }
}

/// A real hive plus a path prefix below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegBase {
    /// The predefined key to open.
    pub hive: Hive,
    /// Path below the hive that stands for the logical root; empty in
    /// production.
    pub prefix: String,
}

impl RegBase {
    /// The path to open below [`RegBase::hive`] for a logical sub-path.
    pub fn full_path(&self, sub: &str) -> String {
        match (self.prefix.is_empty(), sub.is_empty()) {
            (true, _) => sub.to_owned(),
            (false, true) => self.prefix.clone(),
            (false, false) => format!("{}\\{}", self.prefix, sub),
        }
    }

    /// The real key path in the notation `reg.exe` understands
    /// (`HKLM\…`, `HKCU\…`, `HKCR\…`), for R-22.
    pub fn reg_exe_path(&self, sub: &str) -> String {
        let hive = match self.hive {
            Hive::LocalMachine => "HKLM",
            Hive::CurrentUser => "HKCU",
            Hive::ClassesRoot => "HKCR",
        };
        let path = self.full_path(sub);
        if path.is_empty() {
            hive.to_owned()
        } else {
            format!("{hive}\\{path}")
        }
    }
}

/// The three logical roots the engine reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegRoots {
    /// Stands for `HKEY_LOCAL_MACHINE`.
    pub hklm: RegBase,
    /// Stands for `HKEY_CURRENT_USER`.
    pub hkcu: RegBase,
    /// Stands for `HKEY_CLASSES_ROOT` (the merged view, R-14).
    pub hkcr: RegBase,
}

impl RegRoots {
    /// The real registry. This is the production wiring.
    pub fn system() -> RegRoots {
        RegRoots {
            hklm: RegBase {
                hive: Hive::LocalMachine,
                prefix: String::new(),
            },
            hkcu: RegBase {
                hive: Hive::CurrentUser,
                prefix: String::new(),
            },
            hkcr: RegBase {
                hive: Hive::ClassesRoot,
                prefix: String::new(),
            },
        }
    }

    /// The base for a logical hive.
    pub fn base(&self, hive: LogicalHive) -> &RegBase {
        match hive {
            LogicalHive::Hklm => &self.hklm,
            LogicalHive::Hkcu => &self.hkcu,
        }
    }
}

impl RegBase {
    /// Opens a key below this base for reading (`KEY_QUERY_VALUE |
    /// KEY_ENUMERATE_SUB_KEYS`, R-09).
    pub fn open_read(&self, sub: &str, view: View) -> Result<Key, u32> {
        Key::open(self.hive, &self.full_path(sub), view, ACCESS_SCAN)
    }

    /// Reads one value; `None` if the key or value does not exist or cannot
    /// be read.
    pub fn read_value(&self, sub: &str, name: &str, view: View) -> Option<RawValue> {
        self.open_read(sub, view).ok()?.value(name).ok()?
    }

    /// Reads a `REG_SZ` / `REG_EXPAND_SZ` value as text (R-05). Empty
    /// strings count as absent.
    pub fn read_text(&self, sub: &str, name: &str, view: View) -> Option<String> {
        self.read_value(sub, name, view)?
            .as_string()
            .filter(|s| !s.is_empty())
    }
}

/// A registry view (R-06). Written to backups as the number 64 or 32.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "u8", try_from = "u8")]
pub enum RegView {
    /// The 64-bit view, also used for keys shared between the views.
    Bit64,
    /// The 32-bit view.
    Bit32,
}

impl RegView {
    /// The view flag for opening a key.
    pub fn win(self) -> View {
        match self {
            RegView::Bit64 => View::Bit64,
            RegView::Bit32 => View::Bit32,
        }
    }

    /// True for the 32-bit view: rule T-05 applies to entries read from it.
    pub fn is_32bit(self) -> bool {
        self == RegView::Bit32
    }
}

impl From<RegView> for u8 {
    fn from(view: RegView) -> u8 {
        match view {
            RegView::Bit64 => 64,
            RegView::Bit32 => 32,
        }
    }
}

impl TryFrom<u8> for RegView {
    type Error = String;
    fn try_from(number: u8) -> Result<RegView, String> {
        match number {
            64 => Ok(RegView::Bit64),
            32 => Ok(RegView::Bit32),
            other => Err(format!("{other} is not a registry view")),
        }
    }
}
