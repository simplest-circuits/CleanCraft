//! Display texts that come from the engine, put through the translation
//! layer, and the lists the tests use to check that each has a German row.

use super::i18n::{engine_text, tr, trf};
use crate::engine::browser::keep::KeepEntryError;
use crate::engine::browser::{self, RowKind};
use crate::engine::common::EngineError;
use crate::engine::disk::{self, CategoryStatus, Rating};
use crate::engine::registry::{self, RegCategory};
use crate::engine::shredder::{self, Method, Refusal, Warning};
use crate::engine::undo::{self, BackupKind, BackupState};
use crate::engine::{programs, shortcuts};

/// An engine error in the interface language.
pub fn error_text(error: &EngineError) -> String {
    match error {
        EngineError::Windows { context, code } => trf(
            "{context}: Windows error {code}",
            &[
                ("context", &engine_text(context)),
                ("code", &code.to_string()),
            ],
        ),
        // The message comes from Windows, in the language of Windows.
        EngineError::Io { context, message } => trf(
            "{context}: {message}",
            &[("context", &engine_text(context)), ("message", message)],
        ),
        EngineError::Format(text) | EngineError::Refused(text) => engine_text(text),
    }
}

/// True for a rule id such as `D-01` or `R-12`.
fn is_rule_id(text: &str) -> bool {
    let mut parts = text.splitn(2, '-');
    let (Some(letter), Some(number)) = (parts.next(), parts.next()) else {
        return false;
    };
    letter.len() == 1
        && letter.chars().all(|c| c.is_ascii_uppercase())
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
}

/// What a progress report is about, for the progress line. The engine
/// sends a rule id, a browser name or a fixed word.
pub fn progress_category(category: &str) -> String {
    if let Some(name) = disk::category_name(category) {
        return tr(name);
    }
    if let Some(found) = RegCategory::ALL.iter().find(|c| c.rule() == category) {
        return tr(found.title());
    }
    if category.is_empty()
        || is_rule_id(category)
        || category == "registry"
        || category == "shortcuts"
        || category == crate::engine::worktrees::FEATURE
        || category == crate::engine::update::FEATURE
    {
        return String::new();
    }
    browser_name(category)
}

const CUSTOM_BROWSER: &str = "Browser in ";
const CACHE_SUFFIX: &str = " cache";
const CACHE_OF_PROFILE: &str = " cache — ";
const CLOSE_PREFIX: &str = "skipped — close ";
const CLOSE_SUFFIX: &str = " and scan again";
const RUNNING_SUFFIX: &str = " is running — close it and scan again";

/// A browser's name. A browser that was added by its data folder has no
/// name of its own; the engine calls it "Browser in <folder>".
pub fn browser_name(name: &str) -> String {
    match name.strip_prefix(CUSTOM_BROWSER) {
        Some(folder) => trf("Browser in {folder}", &[("folder", folder)]),
        None => name.to_owned(),
    }
}

/// The title of a line of the quick clean: a disk category, or the cache
/// of a browser ("<browser> cache", "<browser> cache — <profile>").
pub fn quick_title(title: &str) -> String {
    if disk::category_texts().contains(&title) {
        return tr(title);
    }
    if let Some((name, profile)) = title.rsplit_once(CACHE_OF_PROFILE) {
        return trf(
            "{name} cache — {profile}",
            &[("name", &browser_name(name)), ("profile", profile)],
        );
    }
    match title.strip_suffix(CACHE_SUFFIX) {
        Some(name) => trf("{name} cache", &[("name", &browser_name(name))]),
        None => engine_text(title),
    }
}

/// The note of a line of the quick clean that cannot be cleaned.
pub fn quick_note(note: &str) -> String {
    let name = note
        .strip_prefix(CLOSE_PREFIX)
        .and_then(|rest| rest.strip_suffix(CLOSE_SUFFIX));
    match name {
        Some(name) => trf(
            "skipped — close {name} and scan again",
            &[("name", &browser_name(name))],
        ),
        None => engine_text(note),
    }
}

/// The line the browser page shows for a running browser.
pub fn running_note(note: &str) -> String {
    match note.strip_suffix(RUNNING_SUFFIX) {
        Some(name) => trf(
            "{name} is running — close it and scan again",
            &[("name", &browser_name(name))],
        ),
        None => engine_text(note),
    }
}

const VIEW_SUFFIX: &str = " (32-bit view)";
const DEFAULT_VALUE: &str = "(Default)";

/// A registry key as the engine shows it; the note about the 32-bit view
/// is translated, the key is not.
pub fn reg_key_text(key: &str) -> String {
    match key.strip_suffix(VIEW_SUFFIX) {
        Some(plain) => format!("{plain} {}", tr("(32-bit view)")),
        None => key.to_owned(),
    }
}

/// A registry value name; the unnamed value gets the name Windows shows
/// for it.
pub fn reg_value_text(value: &str) -> String {
    if value == DEFAULT_VALUE {
        tr("(Default)")
    } else {
        value.to_owned()
    }
}

/// The label of an entry in an undo backup.
pub fn undo_label(label: &str) -> String {
    match label.strip_suffix(" — (Default)") {
        Some(key) => format!("{key} — {}", tr("(Default)")),
        None => label.to_owned(),
    }
}

/// Every fixed English text the engine hands to the interface. The key
/// test checks that each has a German row.
pub fn static_engine_texts() -> Vec<&'static str> {
    let mut texts: Vec<&'static str> = Vec::new();
    texts.extend(disk::category_texts());
    texts.extend([Rating::Safe.label(), Rating::ReviewFirst.label()]);
    texts.extend(
        [
            CategoryStatus::NeedsAdministrator,
            CategoryStatus::LocationNotUsable,
            CategoryStatus::NotAvailable,
        ]
        .iter()
        .filter_map(|status| status.note()),
    );
    texts.extend(browser::LIMITS);
    texts.push(browser::COOKIE_WARNING);
    texts.extend(
        [
            RowKind::Cache,
            RowKind::Cookies,
            RowKind::History,
            RowKind::Downloads,
        ]
        .iter()
        .map(|kind| kind.label()),
    );
    texts.push(registry::NOTICE);
    texts.push(registry::RESTORE_LIMIT_NOTE);
    texts.extend(RegCategory::ALL.iter().map(|category| category.title()));
    texts.extend([
        registry::backup::RESULT_PENDING,
        registry::backup::RESULT_REMOVED,
        registry::backup::RESULT_NOT_REMOVED,
        registry::backup::RESTORE_DONE,
        registry::backup::RESTORE_EXISTS,
        registry::backup::RESTORE_NEEDS_ADMIN,
        registry::backup::NO_REG_FILE_ELEVATED,
    ]);
    texts.extend([
        shortcuts::CONFIRM_TEXT,
        shortcuts::RESULT_MOVED,
        shortcuts::RESULT_PENDING,
    ]);
    texts.push(programs::NOTE);
    texts.push(programs::SETTINGS_HINT);
    texts.push(crate::engine::system::OPEN_FOLDER_ELEVATED);
    texts.extend(shredder::LIMITS);
    texts.extend(shredder::LIMITS_SUMMARY);
    texts.push(shredder::CONFIRM_TEXT);
    for method in Method::ALL {
        texts.push(method.ui_name());
        texts.extend(method.note());
    }
    texts.extend(
        [
            Refusal::InUse,
            Refusal::Link,
            Refusal::HardLinks,
            Refusal::DriveType,
            Refusal::Protected,
            Refusal::CloudPlaceholder,
            Refusal::ReadOnlyVolume,
            Refusal::WarningNotConfirmed,
        ]
        .iter()
        .map(|refusal| refusal.reason()),
    );
    texts.extend(
        [
            Warning::SpecialStorage,
            Warning::CopyOnWrite,
            Warning::Flash,
        ]
        .iter()
        .map(|warning| warning.text()),
    );
    texts.push(undo::NO_UNDO_NOTE);
    texts.extend([BackupKind::Registry.label(), BackupKind::Shortcuts.label()]);
    texts.extend(
        [
            BackupState::Complete,
            BackupState::PartlyRestored,
            BackupState::Restored,
            BackupState::Damaged,
        ]
        .iter()
        .map(|state| state.label()),
    );
    texts
}

/// Composed engine texts, filled in with invented values: results, notes
/// and errors. The key test checks that each is shown in German (through
/// an exact row or a template).
pub fn sample_engine_texts() -> Vec<String> {
    use crate::engine::browser::db::DbOutcome;
    use crate::engine::common::ItemOutcome;
    use crate::engine::programs::UninstallError;
    use crate::engine::shredder::ShredOutcome;

    let mut texts: Vec<String> = Vec::new();
    for outcome in [
        ItemOutcome::Removed,
        ItemOutcome::SkippedInUse,
        ItemOutcome::SkippedAccessDenied,
        ItemOutcome::SkippedChanged,
        ItemOutcome::Failed(1224),
    ] {
        texts.push(outcome.to_string());
    }
    for outcome in [
        DbOutcome::Cleaned,
        DbOutcome::CleanedNotCompacted,
        DbOutcome::SkippedInUse,
        DbOutcome::SkippedUnknownFormat,
        DbOutcome::FailedCheck,
    ] {
        texts.push(outcome.to_string());
    }
    for error in [
        KeepEntryError::Empty,
        KeepEntryError::InvalidCharacter,
        KeepEntryError::NoDot,
        KeepEntryError::EmptyLabel,
    ] {
        texts.push(error.to_string());
    }
    for error in [
        UninstallError::UninstallerMissing,
        UninstallError::CannotIdentify,
        UninstallError::AnotherRunning,
        UninstallError::StartFailed(5),
        UninstallError::ScriptHost(String::from("rundll32.exe")),
        UninstallError::EncodedCommand,
        UninstallError::NeedsElevation,
        UninstallError::RunningElevated,
    ] {
        texts.push(error.to_string());
    }
    texts.push(ShredOutcome::Shredded.to_string());
    for refusal in [
        Refusal::InUse,
        Refusal::Protected,
        Refusal::WarningNotConfirmed,
    ] {
        texts.push(ShredOutcome::Refused(refusal).to_string());
    }
    for inner in [
        "access denied",
        "Windows error 87",
        "not a file",
        "the folder still holds items that were not shredded",
    ] {
        texts.push(ShredOutcome::Failed(inner.to_owned()).to_string());
    }
    let fixed = [
        // Disk clean-up.
        "Skipped: Microsoft Teams is running. Quit Teams and scan again.",
        "The internet cache could not be read (Windows error 5).",
        "The service wuauserv could not be started again (Windows error 5).",
        "Not cleaned: the state of the service bits could not be read (Windows error 5).",
        "Not cleaned: the service wuauserv could not be stopped (other running services depend on it).",
        "Not cleaned: the service wuauserv could not be stopped (it did not stop within 30 seconds).",
        "Not cleaned: the service bits could not be stopped (Windows error 5).",
        // Programs.
        "The author of this program has disabled its removal.",
        "This entry names no uninstaller.",
        // Registry.
        r"Points to X:\Example\gone.exe, which does not exist",
        r#"The uninstaller of "Example Tool" (X:\Example\remove.exe) does not exist"#,
        "The program will disappear from the list of installed programs.",
        "Linked to the program identifier Example.Document, which is not registered",
        "No .reg file was written: the key name contains a quotation mark.",
        "No .reg file was written: reg.exe ended with code 1.",
        "No .reg file was written: reg.exe could not be started (Windows error 2).",
        "No .reg file was written: reg.exe did not finish in time.",
        "No .reg file was written: Windows error 5.",
        "No registry entry was selected.",
        "The backup could not be read back, so nothing was removed.",
        "No restore point was created: administrator rights are needed.",
        "No restore point was created: System Restore is not available on this edition of Windows.",
        "No restore point was created: access was denied.",
        "No restore point was created: System Restore is turned off.",
        "No restore point was created: Windows error 1058.",
        "no backup folder could be created",
        "This backup has no backup.json file.",
        "This backup has no manifest.json file.",
        "This backup was written by another version of CleanCraft.",
        "failed: access denied",
        "failed: 1224",
        // Shortcuts.
        "not moved",
        "No shortcut was selected.",
        "restored as Example (restored).lnk",
        "failed: the backup entry is damaged",
        "failed: the stored shortcut is missing",
        "failed: a shortcut of that name exists already",
        // Undo centre, settings, statistics.
        "This folder is not a backup set of CleanCraft.",
        "The settings file was written by another version of CleanCraft and is left unchanged.",
        "The statistics file was written by another version of CleanCraft and is left unchanged.",
        "Demo mode does not open folders.",
        "The folder does not exist.",
        // Error contexts.
        "deleting CleanCraft data: Windows error 5",
        r"writing X:\Example\settings.json: Windows error 5",
        "creating a backup id: Windows error 5",
        "creating the undo folder: Windows error 5",
        "creating the backup folder: Windows error 5",
        "deleting the backup: Windows error 5",
        "finding the local application data folder: Windows error 5",
        "finding the program data folder: Windows error 5",
        "finding the roaming application data folder: Windows error 5",
        "finding the Windows folder: Windows error 5",
        "opening the folder: Windows error 2",
    ];
    texts.extend(fixed.iter().map(|text| (*text).to_owned()));
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_ids_are_told_from_browser_names() {
        assert!(is_rule_id("D-01"));
        assert!(is_rule_id("B-20"));
        assert!(!is_rule_id("Example Browser"));
        assert!(!is_rule_id("D-"));
        assert!(!is_rule_id("Web-1"));
        assert_eq!(progress_category("B-20"), "");
        assert_eq!(progress_category("shortcuts"), "");
        assert_eq!(progress_category("worktrees"), "");
        assert_eq!(progress_category("Example Browser"), "Example Browser");
    }

    #[test]
    fn browser_lines_of_the_engine_are_taken_apart() {
        use crate::engine::settings::Language;
        crate::ui::i18n::set_language(Language::En);
        // In English the parts are put together again unchanged.
        for text in [
            "Example Browser cache",
            "Example Browser cache — Default",
            r"Browser in X:\Example\User Data cache — Profile 1",
            "Legacy Windows internet cache",
        ] {
            assert_eq!(quick_title(text), text);
        }
        assert_eq!(
            quick_note("skipped — close Example Browser and scan again"),
            "skipped — close Example Browser and scan again"
        );
        assert_eq!(quick_note("skipped: in use"), "skipped: in use");
        assert_eq!(
            running_note("Example Browser is running — close it and scan again"),
            "Example Browser is running — close it and scan again"
        );
        crate::ui::i18n::set_language(Language::De);
        assert_eq!(browser_name("Example Browser"), "Example Browser");
        assert_eq!(
            browser_name(r"Browser in X:\Example\User Data"),
            r"Browser in X:\Example\User Data"
        );
        assert_eq!(
            quick_title(r"Browser in X:\Example\User Data cache — Profile 1"),
            r"Cache von Browser in X:\Example\User Data — Profile 1"
        );
        assert_eq!(
            quick_title("Example Browser cache"),
            "Cache von Example Browser"
        );
        assert_eq!(
            quick_note("skipped — close Example Browser and scan again"),
            "übersprungen — schließen Sie Example Browser und scannen Sie erneut"
        );
        assert_eq!(
            running_note("Example Browser is running — close it and scan again"),
            "Example Browser wird ausgeführt — schließen Sie den Browser und scannen Sie erneut"
        );
        crate::ui::i18n::set_language(Language::En);
    }

    #[test]
    fn registry_texts_keep_the_key_and_mark_the_view() {
        crate::ui::i18n::set_language(crate::engine::settings::Language::En);
        assert_eq!(
            reg_key_text(r"HKLM\SOFTWARE\Example (32-bit view)"),
            r"HKLM\SOFTWARE\Example (32-bit view)"
        );
        assert_eq!(
            reg_key_text(r"HKCU\Software\Example"),
            r"HKCU\Software\Example"
        );
        assert_eq!(reg_value_text("(Default)"), "(Default)");
        assert_eq!(reg_value_text("Path"), "Path");
        assert_eq!(
            undo_label(r"HKCU\Software\Example — (Default)"),
            r"HKCU\Software\Example — (Default)"
        );
    }
}
