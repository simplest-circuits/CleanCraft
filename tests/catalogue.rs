//! Checks the German catalogue against the interface code: every text the
//! interface can show has a German row. Needs no window and no GPU.
//!
//! The texts are found by reading the interface sources for the literal
//! arguments of `tr("…")`, `trf("…", …)` and `trn(n, "…", "…")`, and by
//! asking the interface for the list of the engine's display texts.
//!
//! When a text is missing the failure message lists the rows to add to
//! `i18n/de/cleancraft.tsv`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use cleancraft::ui::{i18n, texts};

/// What the interface code asks the catalogue for.
#[derive(Default)]
struct Keys {
    /// `tr` and `trf`: one English text.
    plain: BTreeSet<String>,
    /// `trn`: the English singular and plural.
    plural: BTreeSet<(String, String)>,
}

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// Reads a Rust string literal that starts at `chars[at]` (a `"` or an
/// `r"`/`r#"`). Returns the text and the index after the literal.
fn string_literal(chars: &[char], at: usize) -> Option<(String, usize)> {
    let mut i = at;
    if chars.get(i) == Some(&'r') {
        let mut hashes = 0;
        i += 1;
        while chars.get(i) == Some(&'#') {
            hashes += 1;
            i += 1;
        }
        if chars.get(i) != Some(&'"') {
            return None;
        }
        i += 1;
        let mut text = String::new();
        loop {
            let c = *chars.get(i)?;
            if c == '"' && (0..hashes).all(|k| chars.get(i + 1 + k) == Some(&'#')) {
                return Some((text, i + 1 + hashes));
            }
            text.push(c);
            i += 1;
        }
    }
    if chars.get(i) != Some(&'"') {
        return None;
    }
    i += 1;
    let mut text = String::new();
    loop {
        let c = *chars.get(i)?;
        i += 1;
        match c {
            '"' => return Some((text, i)),
            '\\' => {
                let escaped = *chars.get(i)?;
                i += 1;
                match escaped {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    '\n' => {
                        // A line continuation: the following white space
                        // is not part of the text.
                        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                            i += 1;
                        }
                    }
                    'u' => {
                        // \u{XXXX}
                        let mut code = String::new();
                        i += 1;
                        while let Some(&c) = chars.get(i) {
                            i += 1;
                            if c == '}' {
                                break;
                            }
                            code.push(c);
                        }
                        text.push(
                            u32::from_str_radix(&code, 16)
                                .ok()
                                .and_then(char::from_u32)?,
                        );
                    }
                    other => text.push(other),
                }
            }
            other => text.push(other),
        }
    }
}

fn skip_space(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// Skips one argument: up to the comma that ends it.
fn skip_argument(chars: &[char], mut i: usize) -> Option<usize> {
    let mut depth = 0_i32;
    loop {
        match *chars.get(i)? {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return Some(i + 1),
            '"' => {
                let (_, after) = string_literal(chars, i)?;
                i = after;
                continue;
            }
            _ => {}
        }
        if depth < 0 {
            return None;
        }
        i += 1;
    }
}

fn scan(source: &str, keys: &mut Keys) {
    let chars: Vec<char> = source.chars().collect();
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = 0;
    while i < chars.len() {
        let starts_name = i == 0 || !is_name(chars[i - 1]);
        let call = ["trn(", "trf(", "tr("]
            .into_iter()
            .find(|name| starts_name && chars[i..].starts_with(&name.chars().collect::<Vec<_>>()));
        let Some(call) = call else {
            i += 1;
            continue;
        };
        i += call.len();
        let mut at = skip_space(&chars, i);
        if call == "trn(" {
            let Some(after_count) = skip_argument(&chars, at) else {
                continue;
            };
            at = skip_space(&chars, after_count);
            let Some((one, after_one)) = string_literal(&chars, at) else {
                continue;
            };
            at = skip_space(&chars, after_one);
            if chars.get(at) != Some(&',') {
                continue;
            }
            at = skip_space(&chars, at + 1);
            if let Some((other, _)) = string_literal(&chars, at) {
                keys.plural.insert((one, other));
            }
        } else if let Some((text, _)) = string_literal(&chars, at) {
            keys.plain.insert(text);
        }
    }
}

fn interface_keys() -> Keys {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    assert!(
        files.len() > 10,
        "the interface sources were not found in {}",
        root.display()
    );
    let mut keys = Keys::default();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap_or_default();
        // The unit tests at the end of a file use made-up texts.
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        scan(code, &mut keys);
    }
    keys
}

/// A catalogue cell: tab, line break and backslash are written as escapes.
fn cell(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

#[test]
fn the_scanner_reads_the_three_kinds_of_call() {
    let mut keys = Keys::default();
    scan(
        r#"
        let a = tr("Scan");
        let b = trf("Clean now — {size}", &[("size", &size(1))]);
        let c = trn(list.len() as u64, "{n} item", "{n} items");
        let d = tr(refusal.reason());
        let e = str("not a key");
        let f = tr("two \
                    lines");
        "#,
        &mut keys,
    );
    let plain: Vec<&str> = keys.plain.iter().map(String::as_str).collect();
    assert_eq!(plain, ["Clean now — {size}", "Scan", "two lines"]);
    assert_eq!(keys.plural.len(), 1);
    assert!(
        keys.plural
            .contains(&(String::from("{n} item"), String::from("{n} items")))
    );
}

#[test]
fn the_catalogue_has_no_problems() {
    assert_eq!(i18n::catalogue_problems(), Vec::<String>::new());
}

#[test]
fn every_text_of_the_interface_has_a_german_row() {
    let catalogue = i18n::catalogue();
    let german = catalogue.from_code("de").expect("German is embedded");
    let keys = interface_keys();
    assert!(
        keys.plain.len() > 200,
        "only {} texts were found",
        keys.plain.len()
    );

    let mut missing: Vec<String> = Vec::new();
    for text in &keys.plain {
        if catalogue.get(german, "", text).is_none() {
            missing.push(format!("\t{}\t", cell(text)));
        }
    }
    for (one, other) in &keys.plural {
        let source = format!("{one}|{other}");
        if catalogue.get(german, "@plural", &source).is_none() {
            missing.push(format!("@plural\t{}\t", cell(&source)));
        }
    }
    for text in texts::static_engine_texts() {
        if catalogue.get(german, "", text).is_none() {
            missing.push(format!("\t{}\t", cell(text)));
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} texts have no German row in i18n/de/cleancraft.tsv:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

#[test]
fn every_composed_engine_text_is_shown_in_german() {
    let mut missing: Vec<String> = Vec::new();
    for text in texts::sample_engine_texts() {
        if !i18n::has_engine_text("de", &text) {
            missing.push(text);
        }
    }
    assert!(
        missing.is_empty(),
        "{} engine texts have no @msg row or template in i18n/de/cleancraft.tsv:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

/// Prints every composed engine text with its German form, for reading
/// (`cargo test --test catalogue -- --ignored --nocapture`).
#[test]
#[ignore = "prints texts for a reader; checks nothing"]
fn show_the_composed_engine_texts_in_german() {
    i18n::set_language(cleancraft::engine::settings::Language::De);
    for text in texts::sample_engine_texts() {
        println!("{text}\n    {}", i18n::engine_text(&text));
    }
}
