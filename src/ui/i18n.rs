//! The translation layer of the interface.
//!
//! Built on ArtCraft's `craft-i18n`: the English source text is the key, the
//! catalogue `i18n/de/cleancraft.tsv` holds the German text and is embedded
//! by `build.rs`. Every text the interface shows goes through one of the
//! functions below:
//!
//! - [`tr`] for a fixed text written in the interface code or a `&'static
//!   str` the engine exposes (a constant, `label()`, `note()`, `title()` …);
//! - [`trf`] for a fixed text with `{name}` placeholders;
//! - [`trn`] for a text with a count (plural forms);
//! - [`engine_text`] for a text the engine composed at run time (a result
//!   such as `failed: 5`, a reason that names a path). These are matched
//!   against the `@msg` rows of the catalogue.
//!
//! The current language is kept per thread; the interface runs on one
//! thread and worker threads never produce display text.

use std::cell::Cell;
use std::sync::LazyLock;

use chrono::{DateTime, NaiveDate, Utc};
use craft_i18n::{DateStyle, FileSize, I18n, Lang, TimeZone, strip_isolates};

use crate::engine::settings::Language;

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

static I18N: LazyLock<I18n> = LazyLock::new(|| I18n::new(CRAFT_I18N, CRAFT_I18N_OFFERED).0);

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::EN) };
}

/// The catalogue, for tests and tools.
pub fn catalogue() -> &'static I18n {
    &I18N
}

/// The problems `craft-i18n` found while reading the embedded catalogue.
pub fn catalogue_problems() -> Vec<String> {
    let (_, mut problems) = I18n::new(CRAFT_I18N, CRAFT_I18N_OFFERED);
    problems.extend(I18N.check_all());
    problems
}

fn lang_for(setting: Language) -> Lang {
    match setting {
        Language::System => I18N.system_lang(),
        Language::En => Lang::EN,
        Language::De => I18N.from_code("de").unwrap_or(Lang::EN),
    }
}

/// Switches the interface language of this thread (settings: language).
pub fn set_language(setting: Language) {
    CURRENT.with(|current| current.set(lang_for(setting)));
}

fn lang() -> Lang {
    CURRENT.with(Cell::get)
}

/// The code of the language in use, `en` or `de`.
pub fn language_code() -> String {
    I18N.code(lang()).to_owned()
}

/// A fixed text in the current language.
pub fn tr(text: &str) -> String {
    I18N.t(lang(), text).to_owned()
}

/// A fixed text with `{name}` placeholders, filled from `args`.
pub fn trf(template: &str, args: &[(&str, &str)]) -> String {
    strip_isolates(&craft_i18n::fmt(I18N.t(lang(), template), args))
}

/// A text with a count: `one` and `other` are the English forms with `{n}`.
pub fn trn(n: u64, one: &str, other: &str) -> String {
    strip_isolates(&I18N.trn(lang(), n, one, other))
}

/// A text the engine composed at run time. A plain row of the catalogue
/// wins, then an `@msg` row or template; a text without a row stays English.
pub fn engine_text(text: &str) -> String {
    let lang = lang();
    match I18N.get(lang, "", text) {
        Some(translated) => translated.to_owned(),
        None => strip_isolates(&I18N.message(lang, text)),
    }
}

/// True if the catalogue of `code` translates this engine text (a plain row,
/// an exact `@msg` row or a matching template). For the tests.
pub fn has_engine_text(code: &str, text: &str) -> bool {
    let Some(lang) = I18N.from_code(code) else {
        return false;
    };
    I18N.get(lang, "", text).is_some() || strip_isolates(&I18N.message(lang, text)) != text
}

/// A whole number with the grouping of the user's region (`1,234`).
pub fn count(n: u64) -> String {
    strip_isolates(&I18N.format().integer(n))
}

/// A size in bytes (`1.2 GB`, `310 MB`, `512 bytes`); steps of 1024.
pub fn size(bytes: u64) -> String {
    strip_isolates(&I18N.file_size(lang(), bytes, FileSize::BINARY))
}

/// A moment as date and time on the user's clock.
pub fn date_time(time: DateTime<Utc>) -> String {
    let at = craft_i18n::DateTime::from_unix(time.timestamp(), TimeZone::Local);
    strip_isolates(&I18N.dates().format(at, DateStyle::DATE_TIME))
}

/// A moment as a date on the user's clock.
pub fn date(time: DateTime<Utc>) -> String {
    let at = craft_i18n::DateTime::from_unix(time.timestamp(), TimeZone::Local);
    strip_isolates(&I18N.dates().format(at, DateStyle::DATE))
}

/// A calendar day (the install date of a program).
pub fn calendar_date(day: NaiveDate) -> String {
    use chrono::Datelike;
    let Some(date) =
        craft_i18n::CalendarDate::new(i64::from(day.year()), day.month() as u8, day.day() as u8)
    else {
        return day.to_string();
    };
    let at = craft_i18n::DateTime {
        date,
        hour: 0,
        minute: 0,
        second: 0,
    };
    strip_isolates(&I18N.dates().format(at, DateStyle::DATE))
}

/// Writes numbers and dates the way the language `code` does, instead of
/// the way the system region does. Used for the page renders, so that a
/// picture does not depend on the PC it was made on.
pub fn use_region_of(code: &str) {
    I18N.set_format(craft_i18n::Format::from_tag(code));
    I18N.set_dates(craft_i18n::DateFormat::from_tag(code));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_has_no_problems() {
        assert_eq!(catalogue_problems(), Vec::<String>::new());
    }

    #[test]
    fn german_is_offered_and_named() {
        let de = I18N.from_code("de").expect("German is embedded");
        assert_eq!(I18N.name(de), "Deutsch");
        assert_eq!(I18N.languages().len(), 2);
    }

    #[test]
    fn the_language_setting_switches_the_text() {
        set_language(Language::En);
        assert_eq!(tr("Scan"), "Scan");
        assert_eq!(language_code(), "en");
        set_language(Language::De);
        assert_eq!(tr("Scan"), "Scannen");
        assert_eq!(language_code(), "de");
        assert_eq!(trn(1, "{n} item", "{n} items"), "1 Element");
        assert!(trn(3, "{n} item", "{n} items").ends_with("Elemente"));
        set_language(Language::En);
    }

    #[test]
    fn composed_engine_texts_are_translated_and_unknown_ones_stay() {
        set_language(Language::De);
        assert_eq!(engine_text("removed"), "entfernt");
        assert_eq!(engine_text("failed: 5"), "fehlgeschlagen: 5");
        assert_eq!(
            engine_text(r"Points to C:\Tools\old.exe, which does not exist"),
            r"Verweist auf C:\Tools\old.exe; das Ziel ist nicht vorhanden"
        );
        assert_eq!(
            engine_text("a text nobody wrote a row for"),
            "a text nobody wrote a row for"
        );
        set_language(Language::En);
        assert_eq!(engine_text("failed: 5"), "failed: 5");
    }

    #[test]
    fn sizes_and_placeholders() {
        set_language(Language::En);
        use_region_of("en");
        assert_eq!(size(1536 * 1024), "1.5 MB");
        assert_eq!(size(512), "512 bytes");
        assert_eq!(
            trf("Clean now — {size}", &[("size", "1.2 GB")]),
            "Clean now — 1.2 GB"
        );
        set_language(Language::De);
        use_region_of("de");
        assert_eq!(size(1536 * 1024), "1,5 MB");
        assert_eq!(size(512), "512 Bytes");
        assert_eq!(size(1), "1 Byte");
        assert_eq!(
            trf("Clean now — {size}", &[("size", "1,2 GB")]),
            "Jetzt bereinigen — 1,2 GB"
        );
        set_language(Language::En);
        use_region_of("en");
    }
}
