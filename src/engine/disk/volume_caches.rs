//! Procedure D-13: clean-up locations registered with Windows.
//!
//! Reads the sub-keys of
//! `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches`
//! and uses only those whose default value is the class id of Windows'
//! data-driven cleaner. The documented values `Folder`, `FileList`, `Flags`,
//! `LastAccess`, `CSIDL`, `Display` and `Description` are interpreted;
//! `CleanupString` is never read or executed (OC-33), the registration is
//! never changed and a root is never removed (OC-32).

use std::path::PathBuf;

use super::DiskEnv;
use crate::engine::fsclean::{AgeRule, AttributeFilter, FileRule, RuleKind};
use crate::engine::win::registry::{REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, RawValue, View};

/// The registry key of the handlers, below `HKLM`.
pub const VOLUME_CACHES_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches";

/// Class id of the data-driven cleaner.
pub const DATA_DRIVEN_CLEANER: &str = "{C0E13E61-0CC6-11d1-BBB6-0060978B2AE6}";

const FLAG_RECURSE: u32 = 0x1;
const FLAG_READ_ONLY: u32 = 0x4;
const FLAG_SYSTEM: u32 = 0x8;
const FLAG_HIDDEN: u32 = 0x10;
const FLAG_MATCH_FOLDERS: u32 = 0x40;
const FLAG_ONLY_WHEN_SPACE_IS_LOW: u32 = 0x80;

/// One usable handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handler {
    /// The sub-key name.
    pub key_name: String,
    /// Row title: the `Display` value, or the sub-key name.
    pub title: String,
    /// Tooltip: the `Description` value.
    pub description: Option<String>,
    /// One rule per resolved folder.
    pub rules: Vec<FileRule>,
}

/// The raw values of one handler key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawHandler {
    /// Sub-key name.
    pub key_name: String,
    /// Default value.
    pub class_id: Option<RawValue>,
    /// `Folder`
    pub folder: Option<RawValue>,
    /// `FileList`
    pub file_list: Option<RawValue>,
    /// `Flags`
    pub flags: Option<RawValue>,
    /// `LastAccess`
    pub last_access: Option<RawValue>,
    /// `CSIDL`
    pub csidl: Option<RawValue>,
    /// `Display`
    pub display: Option<RawValue>,
    /// `Description`
    pub description: Option<RawValue>,
}

fn string_list(value: &RawValue, separators: &[char]) -> Vec<String> {
    let parts: Vec<String> = match value.kind {
        REG_MULTI_SZ => value.as_multi_string().unwrap_or_default(),
        REG_SZ | REG_EXPAND_SZ => value
            .as_string()
            .unwrap_or_default()
            .split(separators)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    parts
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// A plain text value that is not an indirect resource reference.
fn display_text(value: &Option<RawValue>) -> Option<String> {
    value
        .as_ref()
        .and_then(RawValue::as_string)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !s.starts_with('@'))
}

/// Interprets the values of one handler (D-13). `None` means the handler is
/// ignored.
pub fn interpret(raw: &RawHandler, env: &DiskEnv) -> Option<Handler> {
    let class_id = raw.class_id.as_ref()?.as_string()?;
    if !class_id.trim().eq_ignore_ascii_case(DATA_DRIVEN_CLEANER) {
        return None;
    }
    let flags = match &raw.flags {
        Some(v) => v.as_u32()?,
        None => 0,
    };
    if flags & FLAG_ONLY_WHEN_SPACE_IS_LOW != 0 {
        return None;
    }
    // Without `Folder` the handler is ignored, as Windows does.
    let folder_value = raw.folder.as_ref()?;
    let folders = string_list(folder_value, &['|']);
    if folders.is_empty() {
        return None;
    }
    // Without masks nothing can match.
    let masks = string_list(raw.file_list.as_ref()?, &['|', ':']);
    if masks.is_empty() {
        return None;
    }
    let age = match &raw.last_access {
        Some(v) => AgeRule::LastAccessDays(v.as_u32()?),
        None => AgeRule::None,
    };

    let mut expanded: Vec<String> = Vec::new();
    for folder in &folders {
        expanded.push((env.expand)(folder)?);
    }
    if let Some(csidl) = &raw.csidl {
        // With CSIDL exactly one folder is allowed; the special folder's
        // path is put in front of it.
        let [only] = expanded.as_slice() else {
            return None;
        };
        let base = (env.csidl)(csidl.as_u32()?)?;
        let relative = only.trim_start_matches('\\');
        expanded = vec![base.join(relative).to_string_lossy().into_owned()];
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in expanded {
        let candidates: Vec<String> = match folder.strip_prefix("?:") {
            // `?:` stands for each fixed drive in turn (OC-30).
            Some(rest) => env
                .fixed_drives
                .iter()
                .map(|drive| format!("{}{}", drive.trim_end_matches('\\'), rest))
                .collect(),
            None => vec![folder],
        };
        for candidate in candidates {
            // Folders with wildcards elsewhere are ignored (OC-31).
            if candidate.contains(['*', '?']) {
                continue;
            }
            roots.push(PathBuf::from(candidate));
        }
    }
    if roots.is_empty() {
        return None;
    }
    // A handler that names a folder which can hold the user's own files is
    // never offered (decided by the spec owner for 0.2.0). The test is made
    // on the resolved path text, whether or not the folder exists.
    for root in &roots {
        match crate::engine::win::fs::full_path(root) {
            Ok(full) if !env.is_personal_location(&full) => {}
            _ => return None,
        }
    }
    // Every resolved folder must pass G-10 and must not be the system or a
    // program folder; otherwise the whole handler is ignored (OC-34). A
    // folder that simply does not exist is not a failure of the guard.
    let guard = env.guard.with_extra(&env.system_and_program_folders);
    for root in &roots {
        match guard.check(root) {
            Ok(_) | Err(crate::engine::fsclean::RootRejection::Missing) => {}
            Err(_) => return None,
        }
    }

    let recursive = flags & FLAG_RECURSE != 0;
    let kind = if flags & FLAG_MATCH_FOLDERS != 0 {
        RuleKind::FilesAndMatchingFolders { recursive }
    } else {
        RuleKind::Files { recursive }
    };
    let attributes = AttributeFilter {
        read_only: flags & FLAG_READ_ONLY != 0,
        system: flags & FLAG_SYSTEM != 0,
        hidden: flags & FLAG_HIDDEN != 0,
    };
    let rules = roots
        .into_iter()
        .map(|root| FileRule {
            root,
            kind,
            masks: masks.clone(),
            exclude_names: Vec::new(),
            age,
            attributes,
            remove_empty_dirs: false,
        })
        .collect();
    Some(Handler {
        key_name: raw.key_name.clone(),
        title: display_text(&raw.display).unwrap_or_else(|| raw.key_name.clone()),
        description: display_text(&raw.description),
        rules,
    })
}

/// Reads the raw values of every handler key.
pub fn read_raw_handlers(env: &DiskEnv) -> Vec<RawHandler> {
    let Ok(key) = env.reg.hklm.open_read(VOLUME_CACHES_KEY, View::Bit64) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in key.subkey_names().unwrap_or_default() {
        let Ok(sub) = env
            .reg
            .hklm
            .open_read(&format!(r"{VOLUME_CACHES_KEY}\{name}"), View::Bit64)
        else {
            continue;
        };
        let get = |value: &str| sub.value(value).ok().flatten();
        out.push(RawHandler {
            class_id: get(""),
            folder: get("Folder"),
            file_list: get("FileList"),
            flags: get("Flags"),
            last_access: get("LastAccess"),
            csidl: get("CSIDL"),
            display: get("Display"),
            description: get("Description"),
            key_name: name,
        });
    }
    out
}

/// Reads and interprets all handlers (D-13).
pub fn read_handlers(env: &DiskEnv) -> Vec<Handler> {
    read_raw_handlers(env)
        .iter()
        .filter_map(|raw| interpret(raw, env))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOps, Fixture, fixture};
    use super::super::{CategoryStatus, clean_category, scan_categories};
    use super::*;
    use crate::engine::testutil::{age, with_control, write_file};
    use crate::engine::win::registry::{REG_BINARY, REG_DWORD, encode_sz};

    fn handler_key(name: &str) -> String {
        format!(r"{VOLUME_CACHES_KEY}\{name}")
    }

    fn register(f: &Fixture, name: &str, folder: &str, file_list: &str, flags: u32) {
        let key = handler_key(name);
        f.registry.set_sz(
            &f.env.reg.hklm,
            &key,
            "",
            &DATA_DRIVEN_CLEANER.to_lowercase(),
        );
        f.registry.set_sz(&f.env.reg.hklm, &key, "Folder", folder);
        f.registry
            .set_sz(&f.env.reg.hklm, &key, "FileList", file_list);
        f.registry.set_dword(&f.env.reg.hklm, &key, "Flags", flags);
    }

    fn handler<'a>(handlers: &'a [Handler], name: &str) -> Option<&'a Handler> {
        handlers.iter().find(|h| h.key_name == name)
    }

    #[test]
    fn values_are_parsed_as_documented() {
        let mut f = fixture();
        let a = f.tmp.path().join("CacheA");
        let b = f.tmp.path().join("CacheB");
        std::fs::create_dir_all(&a).expect("dir");
        std::fs::create_dir_all(&b).expect("dir");

        // REG_SZ with two folders and masks separated by | and :
        register(
            &f,
            "Two folders",
            &format!("{}|{}", a.display(), b.display()),
            "*.tmp|*.log:~*.*",
            FLAG_RECURSE | FLAG_HIDDEN,
        );
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("Two folders"),
            "Display",
            "Shown name",
        );
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("Two folders"),
            "Description",
            "Tooltip",
        );
        f.registry.set_dword(
            &f.env.reg.hklm,
            &handler_key("Two folders"),
            "LastAccess",
            14,
        );
        // A command line that must never be run or even looked at.
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("Two folders"),
            "CleanupString",
            r"C:\never\run.exe",
        );

        // REG_MULTI_SZ folder and file list, Flags as REG_BINARY.
        let key = f
            .registry
            .create_key(&f.env.reg.hklm, &handler_key("Multi"));
        key.set_value("", REG_SZ, &encode_sz(DATA_DRIVEN_CLEANER))
            .expect("set");
        let multi = |items: &[&str]| -> Vec<u8> {
            items
                .iter()
                .flat_map(|s| s.encode_utf16().chain(std::iter::once(0)))
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect()
        };
        key.set_value("Folder", REG_MULTI_SZ, &multi(&[&a.to_string_lossy()]))
            .expect("set");
        key.set_value("FileList", REG_MULTI_SZ, &multi(&["*.bak", "*.old"]))
            .expect("set");
        key.set_value(
            "Flags",
            REG_BINARY,
            &(FLAG_MATCH_FOLDERS | FLAG_READ_ONLY).to_le_bytes(),
        )
        .expect("set");

        // Another COM handler: ignored.
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("Other COM object"),
            "",
            "{11111111-2222-3333-4444-555555555555}",
        );
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("Other COM object"),
            "Folder",
            &a.to_string_lossy(),
        );
        // Critically-low-space handler: ignored.
        register(
            &f,
            "Low space",
            &a.to_string_lossy(),
            "*.*",
            FLAG_ONLY_WHEN_SPACE_IS_LOW,
        );
        // No Folder value: ignored.
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("No folder"),
            "",
            DATA_DRIVEN_CLEANER,
        );
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("No folder"),
            "FileList",
            "*.tmp",
        );
        // Wildcard in the folder: that folder is ignored.
        register(
            &f,
            "Wildcard",
            &format!(r"{}\*\Cache", a.display()),
            "*.tmp",
            0,
        );
        // ?: stands for every fixed drive.
        f.env.fixed_drives = vec![String::from("C:\\"), String::from("D:\\")];
        register(&f, "Any drive", r"?:\CleanCraftNoSuchFolder", "*.chk", 0);
        // System and program folders are never a root.
        let program_files = f.env.system_and_program_folders[1].clone();
        register(
            &f,
            "Program folder",
            &program_files.to_string_lossy(),
            "*.tmp",
            0,
        );
        // The profile fails G-10.
        register(
            &f,
            "Profile",
            &f.env.profile.to_string_lossy(),
            "*.tmp",
            FLAG_RECURSE,
        );
        // An unexpandable reference.
        register(&f, "Unexpanded", r"%NOPE%\Cache", "*.tmp", 0);
        // A resource reference as display name falls back to the key name.
        register(&f, "Indirect", &b.to_string_lossy(), "*.tmp", 0);
        f.registry.set_sz(
            &f.env.reg.hklm,
            &handler_key("Indirect"),
            "Display",
            r"@%SystemRoot%\system32\some.dll,-100",
        );
        // CSIDL: exactly one folder, appended to the special folder.
        let special = f.tmp.path().join("Special");
        std::fs::create_dir_all(special.join("Cache")).expect("dir");
        let special_for_closure = special.clone();
        f.env.csidl = Box::new(move |id| (id == 28).then(|| special_for_closure.clone()));
        register(&f, "With CSIDL", "Cache", "*.dat", 0);
        f.registry
            .set_dword(&f.env.reg.hklm, &handler_key("With CSIDL"), "CSIDL", 28);
        register(&f, "CSIDL two folders", "Cache|Other", "*.dat", 0);
        f.registry.set_dword(
            &f.env.reg.hklm,
            &handler_key("CSIDL two folders"),
            "CSIDL",
            28,
        );
        register(&f, "CSIDL unknown", "Cache", "*.dat", 0);
        f.registry
            .set_dword(&f.env.reg.hklm, &handler_key("CSIDL unknown"), "CSIDL", 99);

        let handlers = read_handlers(&f.env);

        let two = handler(&handlers, "Two folders").expect("two folders");
        assert_eq!(two.title, "Shown name");
        assert_eq!(two.description.as_deref(), Some("Tooltip"));
        assert_eq!(two.rules.len(), 2);
        assert_eq!(two.rules[0].root, a);
        assert_eq!(two.rules[1].root, b);
        assert_eq!(two.rules[0].masks, ["*.tmp", "*.log", "~*.*"]);
        assert_eq!(two.rules[0].kind, RuleKind::Files { recursive: true });
        assert_eq!(two.rules[0].age, AgeRule::LastAccessDays(14));
        assert_eq!(
            two.rules[0].attributes,
            AttributeFilter {
                read_only: false,
                system: false,
                hidden: true
            }
        );
        assert!(!two.rules[0].remove_empty_dirs);

        let multi = handler(&handlers, "Multi").expect("multi");
        assert_eq!(multi.title, "Multi");
        assert_eq!(multi.rules[0].masks, ["*.bak", "*.old"]);
        assert_eq!(
            multi.rules[0].kind,
            RuleKind::FilesAndMatchingFolders { recursive: false }
        );
        assert_eq!(multi.rules[0].age, AgeRule::None);
        assert!(multi.rules[0].attributes.read_only);

        for ignored in [
            "Other COM object",
            "Low space",
            "No folder",
            "Wildcard",
            "Program folder",
            "Profile",
            "Unexpanded",
            "CSIDL two folders",
            "CSIDL unknown",
        ] {
            assert!(handler(&handlers, ignored).is_none(), "{ignored}");
        }
        let any = handler(&handlers, "Any drive").expect("any drive");
        let roots: Vec<String> = any
            .rules
            .iter()
            .map(|r| r.root.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            roots,
            [r"C:\CleanCraftNoSuchFolder", r"D:\CleanCraftNoSuchFolder"]
        );
        assert_eq!(
            handler(&handlers, "Indirect").expect("indirect").title,
            "Indirect"
        );
        assert_eq!(
            handler(&handlers, "With CSIDL").expect("csidl").rules[0].root,
            special.join("Cache")
        );
    }

    #[test]
    fn rows_respect_flags_and_do_not_count_files_twice() {
        let f = fixture();
        let now = f.env.now;
        let cache = f.tmp.path().join("VendorCache");
        write_file(&cache.join("a.tmp"), b"1234");
        write_file(&cache.join("keep.dat"), b"1");
        write_file(&cache.join("hidden.tmp"), b"12");
        write_file(&cache.join("sub").join("deep.tmp"), b"123");
        write_file(&cache.join("old.tmp").join("inside.bin"), b"12345");
        crate::engine::win::fs::set_attributes(
            &cache.join("hidden.tmp"),
            crate::engine::win::fs::ATTR_HIDDEN,
        )
        .expect("hide");
        register(
            &f,
            "Vendor",
            &cache.to_string_lossy(),
            "*.tmp",
            FLAG_MATCH_FOLDERS,
        );
        // A second handler that names the user's temporary folder, which
        // D-01 already covers.
        let temp = f.env.local_app_data.join("Temp");
        write_file(&temp.join("shared.tmp"), b"123456");
        age(&temp.join("shared.tmp"), now, 30);
        register(&f, "Duplicate of temp", &temp.to_string_lossy(), "*.tmp", 0);

        let ops = FakeOps::default();
        let scan = with_control(|c| scan_categories(&["D-01", "D-13"], &f.env, &ops, c));
        let vendor = scan
            .categories
            .iter()
            .find(|c| c.instance.as_deref() == Some("Vendor"))
            .expect("vendor row");
        assert_eq!(vendor.id, "D-13");
        assert_eq!(vendor.status, CategoryStatus::Ready);
        // a.tmp and the matching folder old.tmp; not the hidden file, not the
        // sub-folder (no recurse flag), not keep.dat.
        assert_eq!((vendor.items, vendor.size), (2, 9));
        let duplicate = scan
            .categories
            .iter()
            .find(|c| c.instance.as_deref() == Some("Duplicate of temp"))
            .expect("duplicate row");
        assert_eq!((duplicate.items, duplicate.size), (0, 0));

        let cleaned = with_control(|c| clean_category(vendor, &f.env, &ops, c));
        assert_eq!(cleaned.report.removed, 2);
        assert!(!cache.join("a.tmp").exists() && !cache.join("old.tmp").exists());
        assert!(cache.join("hidden.tmp").exists());
        assert!(cache.join("keep.dat").exists());
        assert!(cache.join("sub").join("deep.tmp").exists());
        assert!(cache.exists());
    }

    #[test]
    fn a_registered_folder_among_the_users_files_is_never_offered() {
        let f = fixture();
        // Folders that can hold the user's own files: directly in the
        // profile, deeper in it, reached through `..`, not yet existing,
        // and a folder that contains the profile.
        let downloads = f.env.profile.join("Downloads");
        write_file(&downloads.join("holiday.zip"), b"123");
        register(&f, "Personal", &downloads.to_string_lossy(), "*", 0);
        let deeper = f.env.profile.join("Documents").join("Work");
        write_file(&deeper.join("report.tmp"), b"12");
        register(&f, "Personal deeper", &deeper.to_string_lossy(), "*.tmp", 0);
        let dotted = f.env.local_app_data.join("..").join("..").join("Downloads");
        register(&f, "Personal by dots", &dotted.to_string_lossy(), "*", 0);
        let absent = f.env.profile.join("Not there yet");
        register(&f, "Personal absent", &absent.to_string_lossy(), "*", 0);
        let users = f.env.profile.parent().expect("parent").to_path_buf();
        register(
            &f,
            "Above the profile",
            &users.to_string_lossy(),
            "*.tmp",
            FLAG_RECURSE,
        );
        // One personal folder among several spoils the whole handler.
        let cache = f.env.local_app_data.join("Vendor").join("Cache");
        write_file(&cache.join("x.bin"), b"1");
        register(
            &f,
            "Mixed",
            &format!("{}|{}", cache.display(), downloads.display()),
            "*",
            0,
        );
        // As before: below the application-data folders and elsewhere.
        register(&f, "Local app data", &cache.to_string_lossy(), "*", 0);
        let roaming = f.env.roaming_app_data.join("Vendor").join("Logs");
        write_file(&roaming.join("old.log"), b"12345");
        register(
            &f,
            "Roaming app data",
            &roaming.to_string_lossy(),
            "*.log",
            0,
        );
        let elsewhere = f.tmp.path().join("VendorCache");
        write_file(&elsewhere.join("y.bin"), b"1");
        register(&f, "Elsewhere", &elsewhere.to_string_lossy(), "*", 0);

        let handlers = read_handlers(&f.env);
        for ignored in [
            "Personal",
            "Personal deeper",
            "Personal by dots",
            "Personal absent",
            "Above the profile",
            "Mixed",
        ] {
            assert!(handler(&handlers, ignored).is_none(), "{ignored}");
        }

        let ops = FakeOps::default();
        let scan = with_control(|c| scan_categories(&["D-13"], &f.env, &ops, c));
        let mut names: Vec<&str> = scan
            .categories
            .iter()
            .filter_map(|c| c.instance.as_deref())
            .collect();
        names.sort();
        assert_eq!(names, ["Elsewhere", "Local app data", "Roaming app data"]);
        let row = |name: &str| {
            scan.categories
                .iter()
                .find(|c| c.instance.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("row {name}"))
        };
        assert_eq!(
            (row("Local app data").items, row("Local app data").size),
            (1, 1)
        );
        assert_eq!(
            (row("Roaming app data").items, row("Roaming app data").size),
            (1, 5)
        );
        assert_eq!(row("Roaming app data").status, CategoryStatus::Ready);
        // Nothing of the personal folders is counted anywhere.
        assert_eq!(scan.total_size(), 1 + 5 + 1);
        // Registered locations are never ticked in advance.
        assert!(scan.categories.iter().all(|c| !c.preselected()));
        assert!(downloads.join("holiday.zip").is_file());
    }

    #[test]
    fn last_access_and_dword_parsing_of_raw_values() {
        let v = |kind: u32, data: &[u8]| RawValue {
            name: String::new(),
            kind,
            data: data.to_vec(),
        };
        assert_eq!(v(REG_DWORD, &7u32.to_le_bytes()).as_u32(), Some(7));
        assert_eq!(v(REG_BINARY, &[1, 0, 0, 0, 9, 9]).as_u32(), Some(1));
        assert_eq!(v(REG_BINARY, &[1, 0]).as_u32(), None);
        assert_eq!(v(REG_SZ, &encode_sz("7")).as_u32(), None);
        // A REG_SZ without terminating NUL and with an odd byte count.
        let mut data = encode_sz("abc");
        data.truncate(6);
        data.push(0x41);
        assert_eq!(v(REG_SZ, &data).as_string().as_deref(), Some("abc"));
        assert_eq!(v(REG_DWORD, &7u32.to_le_bytes()).as_string(), None);
    }
}
