# Brief 3: interface implementer

Given on 2026-12-27. Folder paths of the PC are replaced by `<workspace>` and `<scratch>`; nothing else is changed.

---

You are the interface engineer for CleanCraft 0.2.0, a local Windows PC clean-up program written in Rust. The engine (a tested library, about 20,000 lines) exists. Your job: add the complete graphical interface on top of it, in English and German, so that the result is a finished desktop application that can be submitted to the ArtCraft community catalogue (github.com/storytold) as a community app. Work autonomously until it is done and verified; nobody will answer questions while you work, so make reasonable choices and record them.

## Where everything is

Project folder (the only place you work): `<workspace>\cleanroom\`
- `docs\spec.md` - the specification. It is the authority for behaviour and for every interface text it fixes. Read it completely first.
- `docs\sources.md` - the public sources behind the spec.
- `docs\engine-api.md` - written for you by the engine engineer: which calls each page makes, worker threads, progress, cancel, elevation, which strings are for display. Read it completely.
- `docs\implementation-notes.md` - where the engine departs from the spec and what is left out of 0.2.0 (D-09, D-10, Firefox history/downloads, Chromium Code Cache, no update mechanism).
- `src\lib.rs`, `src\main.rs`, `src\engine\...` - the engine. `src\main.rs` currently offers only `cleancraft --scan-report <file>`.
- `Cargo.toml`, `Cargo.lock`, `build.rs` (embeds the asInvoker manifest), `.cargo\config.toml` (static C runtime). Keep what these do.
Scratch folder for temporary files: `<scratch>\ui-work\` (create it; use nothing else in that scratchpad).

## Clean-room rules (strict; the submission depends on them)

This program is written under ArtCraft's clean-room standard. You are the implementer and must stay uncontaminated.
1. Work only inside `cleanroom\`. Do NOT open, list or search any other folder under `<workspace>\` (sibling folders hold material you must not see), and do not read `C:\Program Files\CleanCraft` or the real data folder `%LOCALAPPDATA%\CleanCraft` (they may hold an unrelated earlier build and its files).
2. Your sources are: the four documents above, the engine source, the official documentation and source of the Rust crates you use, ArtCraft's own public repositories (storytold/craft-libs, storytold/craft-i18n, storytold/craft-contrib, storytold/craft-launcher - read them with `gh api`, they are public), and Microsoft's documentation.
3. Never open, run, inspect, screenshot, or look up (not on the web either) any PC cleaner, tune-up, optimiser or antivirus product - not their programs, not their screenshots, not their web pages, not their code or strings. No GPL/LGPL/AGPL code. Do not imitate any other product's layout, wording, icons or colours. The design is your own, derived from the spec and from ArtCraft's own conventions.
4. Implement what the spec says. Where the spec fixes an interface text or behaviour (for example G-04, G-07, G-16, Q-02, A-01, A-05, the P-05 confirmation, the notices and limits texts the engine exposes), follow it. Where it is silent, choose the plain, conservative option and record it in `docs\ui-notes.md` as an own choice.
5. All wording is your own: plain descriptive words. No other company's trademarked feature names. Feature and page names come from the spec's own section titles and rule texts.

## Safety rules (strict; this is a real person's PC)

- Never run cleaning, removal, shredding, uninstall, restore or registry-removal code against the real PC. No exceptions, not even "small" ones.
- Build a demo mode and use only that for every run of the window: `cleancraft --demo` creates a synthetic fixture (a temporary folder tree with invented files, synthetic browser profiles and SQLite files, invented shortcuts, its own data folder; for registry and program lists a throw-away subtree such as `HKCU\Software\CleanCraftDemo\<random>` if the engine's environments allow it, otherwise an honest empty state) and runs the whole interface against it. In demo mode nothing outside the fixture is read for display or changed, the header says clearly that demo data is shown, and the fixture is removed on exit. The engine takes its roots as parameters and its tests already build such environments (`testutil`); add what is needed (for example a `System::demo(...)` constructor). All invented names must be obviously invented (no real person, company or product names).
- Do not start the window without `--demo`. Do not start any uninstaller, trigger an elevation prompt, stop a service, create a restore point or empty the recycle bin.
- Do not take screenshots of the real desktop. To look at your interface, render it off-screen to PNG files (egui_kittest with wgpu snapshots, or an equivalent off-screen render of the same UI code in demo mode) and read the PNGs. Do this for every page, in both languages and both themes, and fix what looks wrong - truncated or overlapping text, unreadable contrast, misaligned controls, empty states. German strings are longer; check them.
- No git commands. No global installs (`cargo install` etc.); crates.io and git dependencies in Cargo.toml are fine.
- No real file names, host names, program names or account names from this PC in any file you write or in your report.
- A hook on this PC may refuse a first shell command, a new file or an edit once and ask you to state facts (what reads the file, that it holds no secrets, how to undo, and the user's current instruction verbatim). State them and retry. The user's instruction, verbatim, is: "dann mach es so kompatibel, dass wir die anwendung ohne probleme einreichen können".

## Technical frame

- Rust edition 2024, `rust-version = "1.95"`, package `cleancraft` version 0.2.0, one binary `cleancraft.exe`. Without arguments it opens the window; `--scan-report <file>` keeps working; `--demo` as above. No console window for the GUI (`windows_subsystem = "windows"`).
- GUI: `eframe`/`egui` 0.37 (the version the ArtCraft apps use), wgpu renderer. An already accepted community app (AlienTechSoftware/notecraft) uses exactly plain egui 0.37 plus ArtCraft's translation library; do the same.
- Translations: ArtCraft's `craft-i18n` with `craft-i18n-build`, both as git dependencies on `https://github.com/storytold/craft-libs` at rev `a9949872bd91ecf6bcec4e86339e3f50ad007fb9`. Read `crates/i18n/README.md`, `crates/i18n-build/README.md` in that repository and `docs/integration.md` in storytold/craft-i18n for the wiring and the catalogue (TSV) format. English source text is the key; the app's own catalogue holds German (`de`). `CRAFT_I18N_DIR` will be unset in our builds, so only the app's own catalogue is embedded - the build must work that way, locally and on a GitHub Windows runner. Language setting: automatic (system), English, German - stored in `settings.language`. If, after a serious attempt, craft-i18n cannot be made to build in this setup, fall back to a small own lookup that reads the same catalogue format, and say so plainly in your report and in `docs\ui-notes.md`.
- Every text the user sees must go through the translation layer, including the engine's display texts (`&'static str` constants, `label()`, `note()`, `reason()`, `Display` outputs). Static texts can serve as keys directly. For composed texts, match on the engine's enums or extend the engine minimally so the interface gets structured data to format in the chosen language. Engine changes are allowed where the interface needs them; keep them small, keep `unsafe` only under `src\engine\win\` with `// SAFETY:` comments, no `unwrap`/`expect`/`panic!` in non-test code, and all existing tests must still pass.
- German: write each translation from the meaning of the English text, in natural, formal German ("Sie"). Paths, registry keys and file names stay untranslated. Use Windows' own German terms for Windows things (Papierkorb, Registrierung, Verknüpfung, Systemsteuerung).
- Threads: the window never blocks. Every scan and every changing action runs on a worker thread as `engine-api.md` section 3 describes, with progress shown and a working Cancel.
- Appearance: light and dark theme plus "follow system" (`settings.theme`). Choose your own restrained palette and one accent colour; record the values in `docs\ui-notes.md` (the catalogue entry needs an accent colour and ink colours for light and dark). You may take tokens from ArtCraft's `craft-theme` crate if that is cheap; it is optional. Readable contrast in both themes. Controls reachable by keyboard; keep egui's accessibility support on.
- Structure: one window, navigation on the left with one page per feature (quick clean, disk clean-up, browsers, registry, shortcuts, programs, shredder, undo centre, statistics, settings) plus an About/help place for version, licences, the limits texts and "Delete all CleanCraft data" (F-07). Header per G-04 (account, elevated or not, "Restart as administrator" where the spec wants it). Follow the spec for preselection, confirmations ("Deletion is permanent", no-undo note), greyed-out rows that need administrator rights, result lists and so on. A scan is always a separate, explicit step from a clean (G-02); nothing is ever removed without the confirmation the spec asks for.
- Program icon: design a new, simple icon of your own and generate it with code that is committed (for example `examples/make_icon.rs` or a small script): `assets\icon.png` at 512x512 (under 256 KiB) and `assets\icon.ico` with 16, 24, 32, 48, 64 and 256 px. Use it for the window and embed it in the exe together with version information (ProductName "CleanCraft", CompanyName "simplest-circuits", version from Cargo.toml, LegalCopyright "The CleanCraft authors. MIT OR Apache-2.0."). The licence of the package is `MIT OR Apache-2.0`; repository `https://github.com/simplest-circuits/CleanCraft`.
- Dependencies: only licences on ArtCraft's allowlist (read `standards/licences.md` in storytold/craft-contrib). Generate `THIRD-PARTY.md` (crate, version, licence for the whole resolved Windows graph) with a committed script or documented command, and check every entry against the allowlist; report anything that is not on it. No crate that opens network connections; the program makes no network connection at all.
- Tests: add tests for the interface logic that need no window and no GPU (for example: every translatable key used in the code has a German row, the catalogue has no problems, selection and confirmation logic, demo fixture creation and removal). The default `cargo test` must pass on a GitHub `windows-latest` runner without a GPU or desktop session, so anything that renders goes into an example, an ignored test or a feature that the default test run does not use.

## Deliverables

1. The working application in `cleanroom\`, all of: `cargo build --release`, `cargo test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` clean.
2. `docs\ui-notes.md`: page structure, own choices with reasons, palette values, how the icon is generated, how translations are wired, how demo mode works, how to produce the page renders, what you could not test.
3. `ATTRIBUTION.md`: every asset (icon, fonts shipped through egui, anything else) with origin and licence. `THIRD-PARTY.md` as above.
4. Page renders from demo mode, English, light theme, 1280x800, as PNG in `store\shots\` (one per page, sensible file names), plus a German set and a dark set in the scratch folder for review.
5. Update `docs\engine-api.md` and `docs\implementation-notes.md` if you changed the engine.

## Final report

Report: what each page does and anything from the spec you could not implement; the four check results with test counts; the list of DLLs the release exe imports (flag any that is not a standard Windows system DLL, and confirm that `srclient.dll`, `wininet.dll` and socket libraries are not imported); the dependency licence result; whether craft-i18n is used or the fallback; exactly which runs you made on this PC (demo only) and that the demo fixture and any demo registry subtree are gone afterwards; a statement on each clean-room and safety rule; and the absolute paths of the render folders. Say plainly what is unverified.