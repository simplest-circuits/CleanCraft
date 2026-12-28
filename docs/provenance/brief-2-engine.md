# Brief 2: engine implementer

Given on 2026-12-27. Folder paths of the PC are replaced by `<workspace>` and `<scratch>`; nothing else is changed.

---

You are implementing the engine (everything except the graphical interface) of "CleanCraft", an open-source PC cleaner for Windows 10/11 x64, in Rust. You work from a written specification only. A second engineer will add the egui interface on top of your code afterwards, so your public API and its documentation matter.

The app will be proposed as a community app for the ArtCraft Launcher, whose clean-room standard applies. This is a from-scratch implementation: an earlier version exists in a neighbouring folder and must not influence your work in any way.

## Hard rules (clean room) — these override everything else

1. Work only inside `<workspace>\cleanroom\`. Do NOT open, list, search or read anything else under `<workspace>\` (no `app\`, no notes, no logs, no other files there). If you see such content by accident, stop reading it and say so in your report.
2. Your sources are: `cleanroom\docs\spec.md` and `cleanroom\docs\sources.md` (read both fully first), official API documentation (Microsoft Learn for Win32, docs.rs / crate docs for Rust crates, sqlite.org) and the sources that sources.md lists. Nothing else.
3. Do not open, run or inspect the install folder or files of any cleaner, tune-up or antivirus product. Do not read the source code or rule files of other cleaners (BleachBit, CCleaner, winapp2.ini and so on). Do not read GPL, LGPL or AGPL code. Do not disassemble or decompile anything.
4. Implement what the spec says and nothing more. Do not add locations, lists, thresholds or behaviours from memory. If the spec is wrong, ambiguous or cannot be implemented as written, choose the more conservative behaviour (do less, offer less) and record it in `cleanroom\docs\implementation-notes.md` with the rule id.
5. All user-visible strings you introduce (result texts, reasons) are your own wording in plain English.

## Safety on this machine — equally binding

This is a real person's PC. The code you write deletes files, edits browser databases and removes registry entries.

- Never run cleaning, removal, shredding, uninstalling or restore code against real locations on this PC. Run such code only against fixtures you create yourself: folders under a fresh temporary directory, synthetic SQLite files you build in tests, and registry keys under `HKCU\Software\CleanCraftTests\<random>` that the test creates and deletes.
- Design the engine so this is possible: every function that walks folders, opens databases or touches the registry takes its roots as parameters (folder paths, a registry root key and sub-path), and the production wiring that passes the real roots is a thin, separate layer.
- You may run the read-only scan against the real PC once or twice to check that it does not crash, but look only at totals. Never print or write real file names, cookie hosts, registry data or program names of this PC into your report or into files in the repository.
- Never start an uninstaller, never trigger an elevation prompt, never stop a service, never create a restore point, never empty the recycle bin on this PC.
- Do not run any git command. Do not create a repository, commit or push.

## Scope decisions for this version (0.2.0), already made

Implement spec sections 1 to 12, with these changes:

- Firefox: leave out B-42 and B-43 (history and download history) entirely, because of OQ-6. Firefox gets cache (B-40) and cookies (B-41) only.
- Chromium cache: leave out `Code Cache` (OQ-4). `Cache` and `Media Cache` stay.
- Leave out D-09 (Delivery Optimization) entirely: the engine never starts PowerShell.
- OQ-12: no upper schema-version limits; rely on the structure checks.
- OQ-1, OQ-2, OQ-3: accept the limits as the spec states them.
- No in-app update mechanism of any kind.

Record these in `cleanroom\docs\implementation-notes.md` under "Scope of 0.2.0".

## Technical requirements

- One Cargo package at `cleanroom\` named `cleancraft`, version `0.2.0`, edition 2024, `rust-version = "1.95"`, licence `MIT OR Apache-2.0`, repository `https://github.com/simplest-circuits/CleanCraft`. A library target with the engine (`src/lib.rs`, modules under `src/engine/`), and a binary `cleancraft` (`src/main.rs`) that for now offers only a read-only command line: `cleancraft --scan-report <file>` runs every scan and writes totals per category (counts and sizes, no names) as JSON. The interface engineer will replace the window part of `main.rs` later.
- The local toolchain is rustc/cargo 1.100.1 on Windows. Commit `Cargo.lock`.
- Dependencies: as few as possible, and only under MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, 0BSD, Unlicense, CC0 or BSL-1.0 (MPL-2.0 only unmodified, and avoid it). No crate that opens sockets (rule G-01). Expected: `windows` (Win32 bindings), `rusqlite` with the `bundled` feature, `serde`, `serde_json`, `sha2`, `chrono` (all calendar and UTC handling goes through chrono; no hand-rolled date maths). Do not add egui/eframe yet.
- `unsafe` is needed for Win32 calls. Confine it to modules under `src/engine/win/` (safe wrappers), put `#![deny(unsafe_code)]`-style discipline everywhere else (`#[forbid(unsafe_code)]` on the other modules or an equivalent arrangement), and give every unsafe block a `// SAFETY:` comment.
- Non-test code must not panic: no `unwrap`, `expect`, `panic!`, indexing that can go out of bounds, or `unreachable!` on data that comes from disk or the registry. Return errors.
- Optional system libraries: the release build and the tests run on GitHub's Windows Server runners. A Win32 function that lives in a DLL which Windows Server editions may lack (System Restore's `srclient.dll` in particular, rule R-25) must be loaded at call time (`LoadLibraryExW` with `LOAD_LIBRARY_SEARCH_SYSTEM32`, `GetProcAddress`), not imported statically, or the program will not start there. After building, check the import table of the binary if you can, and say in your report which DLLs it imports.
- External programs the spec names (`reg.exe`, `msiexec.exe`) are started by full path inside the system directory, never through `PATH`.
- Long operations take a progress callback and a cancellation flag (`&AtomicBool`), per rule G-21. All result types derive `Serialize` and are `Send`, so the interface can run them on a worker thread.
- Data files (settings, statistics, undo backups, log) follow spec section 12 exactly, with the data folder passed in as a parameter.
- Module documentation cites the spec rule ids it implements (for example `//! Implements D-01..D-07, G-10..G-22`), so a reviewer can trace code to spec to source.

## Tests

- `cargo test` must pass on this PC and on a Windows Server CI runner: tests must not depend on elevation, on installed browsers or programs, on the real contents of any folder, or on optional DLLs.
- Cover at least: the root guard (G-10), reparse points not followed (G-12, create a junction in a fixture if you can without elevation), the age rule (G-14), re-check before delete (G-19), the target-exists test (T-01..T-05) and command-line parsing (X-01..X-04), the VolumeCaches value parsing (D-13) against a private registry subtree, cookie cleaning with the keep list on synthetic Chromium and Firefox databases (B-21, B-41, B-50), Chromium history and download tables on a synthetic database (B-22, B-23) including the structure-check refusals, each registry category's broken test and its backup/restore round trip against a private subtree (R-10..R-14, R-20..R-23), shortcut scan with a real `.lnk` created in a fixture (S-04..S-09), every shredder method's pass sequence and the refusals (8.1 to 8.3) on fixture files, and the settings/statistics/undo file formats.
- Tests assert behaviour and relations, not incidental values.
- Finish with `cargo build --release`, `cargo test`, `cargo fmt --check` and, if clippy is installed, `cargo clippy --all-targets -- -D warnings`, all clean. Fix what a lint reports; do not silence it.

## Deliverables

1. The code and tests as described, building and passing.
2. `cleanroom\docs\engine-api.md`: for the interface engineer. The public types and functions per feature, how to wire scan and clean on a worker thread, which calls need elevation, which strings are meant for display. Short and exact.
3. `cleanroom\docs\implementation-notes.md`: scope of 0.2.0, every place you departed from the spec and why, anything the spec left open that you decided, and known gaps.

A hook on this machine may refuse a file edit or command once and ask you to state facts first (what the change affects, the user's instruction). Answer truthfully and retry. The user's instruction, verbatim, is: "dann mach es so kompatibel, dass wir die anwendung ohne probleme einreichen können" (make the app compatible so that it can be submitted to ArtCraft without problems).

## Report back

Reply with: what is implemented per spec section and what is not; the output of the final build, test, fmt and clippy runs (counts, not full logs); the list of dependencies with licences; the DLLs the binary imports; every departure from the spec; anything you could not test; and confirmation that you followed the clean-room rules 1 to 5 and the safety rules, or exactly where you did not.