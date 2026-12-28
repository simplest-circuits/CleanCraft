//! Fixtures for tests: a private temporary folder, a private registry
//! subtree under `HKCU\Software\CleanCraftTests\<random>`, file ageing and
//! junction creation. Nothing here touches a real clean-up location.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};

use super::common::{Control, Progress};
use super::registry::roots::{RegBase, RegRoots};
use super::win;
use super::win::registry::{Hive, Key, View};

/// Eight random hex digits from the system generator.
pub fn random_tag() -> String {
    let mut bytes = [0u8; 4];
    win::random::fill_random(&mut bytes).expect("system random generator");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A fresh folder below the system temporary directory, removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("cleancraft-test-{tag}-{}", random_tag()));
        std::fs::create_dir_all(&path).expect("create fixture folder");
        // Compare and guard with the absolute, non-8.3 form.
        let path = std::fs::canonicalize(&path)
            .map(|p| {
                let s = p.to_string_lossy();
                PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned())
            })
            .unwrap_or(path);
        TempDir { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        clear_read_only(&self.path);
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn clear_read_only(dir: &Path) {
    let Ok(entries) = win::fs::read_dir(dir) else {
        return;
    };
    for e in entries {
        let p = dir.join(&e.name);
        if e.is_reparse() {
            continue;
        }
        if e.attributes & win::fs::ATTR_READONLY != 0 {
            let _ = win::fs::set_attributes(&p, e.attributes & !win::fs::ATTR_READONLY);
        }
        if e.is_dir() {
            clear_read_only(&p);
        }
    }
}

/// Writes a file, creating parent folders.
pub fn write_file(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent");
    }
    std::fs::write(path, content).expect("write fixture file");
}

/// Sets creation and last-write time of a file or folder.
pub fn set_times(path: &Path, created: DateTime<Utc>, written: DateTime<Utc>) {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    // FILE_FLAG_BACKUP_SEMANTICS lets the same call open a directory.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(0x0200_0000)
        .open(path)
        .expect("open for set_times");
    let times = std::fs::FileTimes::new()
        .set_created(created.into())
        .set_modified(written.into());
    file.set_times(times).expect("set times");
}

/// Makes a file or folder look `days` days old (both times).
pub fn age(path: &Path, now: DateTime<Utc>, days: i64) {
    let t = now - chrono::Duration::days(days);
    set_times(path, t, t);
}

/// Creates a directory junction with the system's own `mklink /J`. Returns
/// false if the file system does not support it.
pub fn make_junction(link: &Path, target: &Path) -> bool {
    let Ok(system) = win::sys::system_directory() else {
        return false;
    };
    std::process::Command::new(system.join("cmd.exe"))
        .arg("/c")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Runs `f` with a [`Control`] that never cancels and drops progress.
pub fn with_control<R>(f: impl FnOnce(&mut Control<'_>) -> R) -> R {
    let cancel = AtomicBool::new(false);
    let mut sink = |_: &Progress| {};
    let mut control = Control::new(&cancel, &mut sink);
    f(&mut control)
}

/// A private registry subtree `HKCU\Software\CleanCraftTests\<random>` that
/// stands in for `HKLM`, `HKCU` and `HKCR`. Deleted on drop.
pub struct TestRegistry {
    base: String,
}

impl TestRegistry {
    pub fn new() -> TestRegistry {
        let base = format!(r"Software\CleanCraftTests\{}", random_tag());
        Key::create(
            Hive::CurrentUser,
            &base,
            View::Bit64,
            win::registry::ACCESS_SCAN,
        )
        .expect("create test registry subtree");
        TestRegistry { base }
    }

    /// Roots that map the three logical hives into the private subtree.
    pub fn roots(&self) -> RegRoots {
        let base = |name: &str| RegBase {
            hive: Hive::CurrentUser,
            prefix: format!(r"{}\{name}", self.base),
        };
        RegRoots {
            hklm: base("HKLM"),
            hkcu: base("HKCU"),
            hkcr: base("HKCR"),
        }
    }

    /// Creates a key below one of the mapped hives and returns it writable.
    pub fn create_key(&self, base: &RegBase, path: &str) -> Key {
        let access = win::registry::ACCESS_SCAN
            | win::registry::ACCESS_SET_VALUE
            | win::registry::ACCESS_CREATE_SUB_KEY;
        Key::create(base.hive, &base.full_path(path), View::Bit64, access)
            .expect("create test key")
            .0
    }

    /// Sets a `REG_SZ` value (name `""` is the default value).
    pub fn set_sz(&self, base: &RegBase, path: &str, name: &str, text: &str) {
        self.create_key(base, path)
            .set_value(name, win::registry::REG_SZ, &win::registry::encode_sz(text))
            .expect("set test value");
    }

    /// Sets a `REG_DWORD` value.
    pub fn set_dword(&self, base: &RegBase, path: &str, name: &str, value: u32) {
        self.create_key(base, path)
            .set_value(name, win::registry::REG_DWORD, &value.to_le_bytes())
            .expect("set test value");
    }
}

impl Drop for TestRegistry {
    fn drop(&mut self) {
        // Guard: only ever delete below the tests' own key.
        if !self.base.starts_with(r"Software\CleanCraftTests\") || self.base.len() < 30 {
            return;
        }
        let access = win::registry::ACCESS_SCAN
            | win::registry::ACCESS_SET_VALUE
            | win::registry::ACCESS_DELETE;
        if let Ok(key) = Key::open(Hive::CurrentUser, &self.base, View::Bit64, access) {
            let _ = key.delete_contents();
        }
        if let Ok(parent) = Key::open(
            Hive::CurrentUser,
            r"Software\CleanCraftTests",
            View::Bit64,
            win::registry::ACCESS_SCAN,
        ) {
            let name = self.base.rsplit('\\').next().unwrap_or_default();
            let _ = parent.delete_subkey(name, View::Bit64);
            // Remove the shared parent when no other test is using it.
            if parent.subkey_names().map(|n| n.is_empty()).unwrap_or(false)
                && let Ok(software) = Key::open(
                    Hive::CurrentUser,
                    "Software",
                    View::Bit64,
                    win::registry::ACCESS_SCAN,
                )
            {
                let _ = software.delete_subkey("CleanCraftTests", View::Bit64);
            }
        }
    }
}
