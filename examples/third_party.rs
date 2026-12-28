//! Writes `THIRD-PARTY.md`: every crate of the resolved Windows dependency
//! graph with its version and licence, checked against ArtCraft's licence
//! allowlist (`standards/licences.md` in storytold/craft-contrib).
//!
//! ```text
//! cargo run --example third_party
//! ```
//!
//! The list comes from `cargo metadata --locked --filter-platform
//! x86_64-pc-windows-msvc`, so it is exactly what `Cargo.lock` resolves
//! for the Windows build. Each crate is marked by how it is used:
//! `program` (linked into `cleancraft.exe`), `build` (runs while building:
//! build scripts and procedural macros) or `tools` (only the tests, the
//! icon generator and the page renders). The run fails if a licence is
//! not on the allowlist.

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, ExitCode};

use serde_json::Value;

const TARGET: &str = "x86_64-pc-windows-msvc";

/// ArtCraft's allowlist. MPL-2.0 is allowed for unmodified dependencies.
const ALLOWED: [&str; 24] = [
    "ISC",
    "MIT",
    "MIT-0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Zlib",
    "BSL-1.0",
    "0BSD",
    "Unlicense",
    "IJG",
    "NCSA",
    "CDLA-Permissive-2.0",
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-SA-4.0",
    "OFL-1.1",
    "Ubuntu-font-1.0",
    "Bitstream-Vera",
    "LicenseRef-Public-Domain",
    "MPL-2.0",
];

/// True if one alternative of an SPDX expression is made of allowed
/// licences only. `A OR B` passes if either does; `A AND B` needs both.
fn allowed(expression: &str) -> bool {
    let plain = expression.replace(['(', ')'], "").replace('/', " OR ");
    plain.split(" OR ").any(|alternative| {
        alternative
            .split(" AND ")
            .all(|term| ALLOWED.contains(&term.trim()))
    })
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Program,
    Build,
    Tools,
}

impl Use {
    fn word(self) -> &'static str {
        match self {
            Use::Program => "program",
            Use::Build => "build",
            Use::Tools => "tools",
        }
    }
}

struct Package {
    name: String,
    version: String,
    licence: String,
    source: String,
    proc_macro: bool,
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn metadata() -> Result<Value, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--filter-platform",
            TARGET,
        ])
        .output()
        .map_err(|e| format!("cargo metadata could not be started: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("cargo metadata wrote no JSON: {e}"))
}

/// Walks the graph from `start`. A crate reached through a build edge or
/// through a procedural macro is used while building; one reached only
/// through a dev edge of the root is a tool.
fn classify(
    start: &str,
    edges: &BTreeMap<String, Vec<(String, Vec<String>)>>,
    packages: &BTreeMap<String, Package>,
) -> BTreeMap<String, Use> {
    let mut found: BTreeMap<String, Use> = BTreeMap::new();
    let mut queue: Vec<(String, Use)> = vec![(start.to_owned(), Use::Program)];
    while let Some((id, how)) = queue.pop() {
        let how = match packages.get(&id) {
            Some(package) if package.proc_macro && how == Use::Program => Use::Build,
            _ => how,
        };
        match found.get(&id) {
            Some(known) if *known <= how => continue,
            _ => {}
        }
        found.insert(id.clone(), how);
        for (dependency, kinds) in edges.get(&id).map(Vec::as_slice).unwrap_or_default() {
            let mut uses: BTreeSet<Use> = BTreeSet::new();
            for kind in kinds {
                uses.insert(match kind.as_str() {
                    "dev" if id == start => Use::Tools,
                    // The dev edges of other crates are not part of any build of this one.
                    "dev" => continue,
                    "build" => how.max(Use::Build),
                    _ => how,
                });
            }
            for next in uses {
                queue.push((dependency.clone(), next));
            }
        }
    }
    found
}

fn run() -> Result<String, String> {
    let meta = metadata()?;
    let root = meta
        .pointer("/resolve/root")
        .and_then(Value::as_str)
        .ok_or("cargo metadata named no root package")?
        .to_owned();

    let mut packages: BTreeMap<String, Package> = BTreeMap::new();
    for package in meta
        .get("packages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let proc_macro = package
            .get("targets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|target| {
                target
                    .get("kind")
                    .and_then(Value::as_array)
                    .is_some_and(|kinds| kinds.iter().any(|kind| kind == "proc-macro"))
            });
        let source = text(package, "source");
        packages.insert(
            text(package, "id"),
            Package {
                name: text(package, "name"),
                version: text(package, "version"),
                licence: text(package, "license"),
                source: if source.starts_with("git+") {
                    // Without the query and the commit: the revision is in Cargo.toml.
                    source
                        .trim_start_matches("git+")
                        .split(['?', '#'])
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    String::from("crates.io")
                },
                proc_macro,
            },
        );
    }

    let mut edges: BTreeMap<String, Vec<(String, Vec<String>)>> = BTreeMap::new();
    for node in meta
        .pointer("/resolve/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let mut out = Vec::new();
        for dependency in node
            .get("deps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let kinds: Vec<String> = dependency
                .get("dep_kinds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|kind| {
                    kind.get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("normal")
                        .to_owned()
                })
                .collect();
            out.push((text(dependency, "pkg"), kinds));
        }
        edges.insert(text(node, "id"), out);
    }

    let uses = classify(&root, &edges, &packages);
    let mut rows: Vec<(&Package, Use)> = uses
        .iter()
        .filter(|(id, _)| **id != root)
        .filter_map(|(id, how)| packages.get(id).map(|package| (package, *how)))
        .collect();
    rows.sort_by(|a, b| (a.1, &a.0.name, &a.0.version).cmp(&(b.1, &b.0.name, &b.0.version)));

    let mut refused: Vec<String> = Vec::new();
    let mut page = String::new();
    page.push_str("# Third-party components\n\n");
    page.push_str(
        "CleanCraft is built from the crates below. This list is generated from `Cargo.lock` \
         for the target `x86_64-pc-windows-msvc`; do not edit it by hand:\n\n\
         ```text\ncargo run --example third_party\n```\n\n\
         Every licence is on ArtCraft's allowlist (`standards/licences.md` in \
         storytold/craft-contrib); the generator fails otherwise. Where a crate offers a choice \
         (`OR`), CleanCraft uses it under an allowed alternative.\n\n",
    );
    let sections = [
        (Use::Program, "Linked into cleancraft.exe"),
        (
            Use::Build,
            "Used while building (build scripts and procedural macros; not part of the exe)",
        ),
        (
            Use::Tools,
            "Used only by the tests, the icon generator and the page renders (not part of the exe)",
        ),
    ];
    for (section, title) in sections {
        let of_section: Vec<&(&Package, Use)> =
            rows.iter().filter(|(_, how)| *how == section).collect();
        page.push_str(&format!("## {title}\n\n{} crates.\n\n", of_section.len()));
        page.push_str("| Crate | Version | Licence | Source |\n|---|---|---|---|\n");
        for (package, how) in of_section {
            let licence = if package.licence.is_empty() {
                "(none stated)"
            } else {
                package.licence.as_str()
            };
            if !allowed(&package.licence) {
                refused.push(format!(
                    "{} {} ({}): {licence}",
                    package.name,
                    package.version,
                    how.word()
                ));
            }
            page.push_str(&format!(
                "| {} | {} | {licence} | {} |\n",
                package.name, package.version, package.source
            ));
        }
        page.push('\n');
    }
    // The allowlist asks a package that ships MPL-2.0 code to say where that
    // code's source is.
    let weak_copyleft: Vec<&Package> = rows
        .iter()
        .filter(|(package, how)| {
            *how == Use::Program
                && package.licence.contains("MPL-2.0")
                && !package.licence.contains(" OR ")
        })
        .map(|(package, _)| *package)
        .collect();
    if !weak_copyleft.is_empty() {
        page.push_str(
            "## MPL-2.0 crates in cleancraft.exe\n\n\
             These crates are under the Mozilla Public License 2.0 and are used unmodified, as \
             published. Their source code, with its licence and notice files, is the published \
             crate:\n\n",
        );
        for package in weak_copyleft {
            page.push_str(&format!(
                "- `{name}` {version}: <https://crates.io/crates/{name}/{version}>\n",
                name = package.name,
                version = package.version
            ));
        }
        page.push('\n');
    }
    page.push_str(
        "The fonts and other assets that come with these crates are listed in `ATTRIBUTION.md`.\n",
    );

    if !refused.is_empty() {
        return Err(format!(
            "{} crates have a licence that is not on the allowlist:\n{}",
            refused.len(),
            refused.join("\n")
        ));
    }
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("THIRD-PARTY.md");
    std::fs::write(&file, &page).map_err(|e| format!("{}: {e}", file.display()))?;
    let count = |how: Use| rows.iter().filter(|(_, used)| *used == how).count();
    Ok(format!(
        "THIRD-PARTY.md written: {} crates in the program, {} for building, {} for tools; every licence is on the allowlist",
        count(Use::Program),
        count(Use::Build),
        count(Use::Tools)
    ))
}

fn main() -> ExitCode {
    match run() {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("third_party: {message}");
            ExitCode::FAILURE
        }
    }
}
