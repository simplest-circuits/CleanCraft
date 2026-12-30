# CleanCraft engine API (0.4.0)

For the engineer who adds the interface. The engine is the library target `cleancraft` (`src/lib.rs`, modules under `src/engine/`). Rule ids (G-10, B-21, …) refer to `docs/spec.md`. What the engine does differently from the spec is in `docs/implementation-notes.md`.

## 1. Ground rules

- **A scan only reads; a clean is a separate call (G-02).** No scan function changes anything. Every function that removes, moves or overwrites something is listed under "changes the PC" below.
- **Roots are parameters.** Each feature takes an environment value (`DiskEnv`, `BrowserEnv`, `RegistryEnv`, `ShortcutEnv`, `ProgramsEnv`, `ShredEnv`). `engine::system::System` builds them from the real PC; the tests build them from fixtures. The interface should use `System` only.
- **No panics on data.** Engine functions return `Result`, an outcome enum or an empty result. `EngineError` implements `Display`; its text is meant for display.
- **`unsafe`** exists only under `src/engine/win/`. The interface does not need that module.
- **Text.** Every `&'static str` constant and every `Display`, `label()`, `note()`, `reason()`, `text()`, `title()`, `ui_name()` result named in this document is plain English meant for display. Paths, registry keys and host names in results are data of the user's PC: show them, never store them in statistics (ST-02) and log them only as section 12 describes.

## 2. Start-up

```rust
use cleancraft::engine::{system::System, settings::SettingsStore, stats::StatsStore, datafiles::Logger};

let system = System::detect()?;                       // once, at start (G-03)
let mut settings = SettingsStore::load(&system.data); // F-04
let mut stats = StatsStore::load(&system.data);       // F-05
let logger = Logger::new(&system.data);               // F-06
```

| Item | Meaning |
|---|---|
| `system.elevated` | Process token is elevated (G-03). Show in the header (G-04). CleanCraft never changes it: there is no "Restart as administrator" and no call that elevates (section 5). |
| `system.account` | Account whose data is cleaned (G-04). |
| `system.data` | `DataDir` at `FOLDERID_LocalAppData\CleanCraft` (F-01). `DataDir::delete_all()` is "Delete all CleanCraft data" (F-07). |
| `settings.origin` | `File`, `Defaults`, `UnknownVersion`, `Damaged(why)`. For `UnknownVersion` say that defaults are used; `save` then refuses to overwrite the file (F-03). |
| `stats.is_writable()` | False when `stats.json` has an unknown version; runs are then not recorded. |

`System` is `Send + Sync`: put it in an `Arc` and share it with worker threads.

The interface takes the Windows stores from the `System` instead of constructing them, so that demo mode (section 8) can replace them: `system.ops()` (`&dyn SystemOps`: recycle bin, internet cache, services), `system.restore_points()`, `system.launcher()` (starts uninstallers), `system.paths()`, `system.association_notifier()`. `system.accepts_user_path(path)` says whether a path the user picked or dropped may be used (always true in production; in demo mode only inside the fixture). `system.open_folder(dir)` opens a folder in File Explorer ("Open folder" in the undo centre): it starts `explorer.exe` from the Windows folder by its full path with the folder as its only argument, refuses a path that is not an existing folder or holds a quotation mark, and is refused in demo mode. It is also refused while CleanCraft runs elevated (`system::OPEN_FOLDER_ELEVATED`): ask `system.can_open_folders()` first and, when it is false, show the folder's path so that it can be copied instead of the button.

## 3. Worker threads, progress, cancel (G-21)

Every long call takes `&mut Control`. Build it on the worker thread:

```rust
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use cleancraft::engine::common::{Control, Progress};

let cancel = Arc::new(AtomicBool::new(false));       // the Cancel button sets it to true
let (tx, rx) = mpsc::channel();
let (system, settings, flag) = (system.clone(), settings.settings.clone(), cancel.clone());
std::thread::spawn(move || {
    let mut on_progress = |p: &Progress| { let _ = tx.send(Message::Progress(p.clone())); };
    let mut control = Control::new(&flag, &mut on_progress);
    let env = system.disk_env(&settings, chrono::Utc::now());
    let scan = cleancraft::engine::disk::scan_disk(&env, &cleancraft::engine::system::WindowsOps, &mut control);
    let _ = tx.send(Message::DiskScanned(scan));
});
```

- `Progress { stage, category, items_done, items_total, current_file, pass, passes, bytes_done, bytes_total }`. `stage` is `Scanning`, `Cleaning`, `Shredding` or `Restoring`. `category` is a rule id or a browser name. The shredder fills `current_file`, `pass`, `passes`, `bytes_done`, `bytes_total`.
- Cancel stops before the next item. What was removed stays removed and is in the report; reports carry `cancelled: bool`.
- All scan and result types are `Send + Serialize` (checked by a test). The environment types that borrow (`RegistryEnv`, `ShortcutEnv`, `ProgramsEnv`, `ShredEnv`, `RemovalContext`) are built on the worker thread from the shared `System`. `DiskEnv` and `BrowserEnv` are owned and `Send + Sync`.
- Build a new environment for each scan and reuse it (or one built the same way) for the clean that follows. `now` is fixed in the environment; the age rule (G-14) is evaluated against it.
- The shortcut functions initialise COM on the calling thread for the duration of the call. Call them from a worker thread, not from a thread that already uses COM in another mode.

## 4. Features

### 4.1 Quick clean and automatic clean-up (`engine::quick`, Q-01..Q-04, A-03, A-05)

| Call | Changes the PC | Elevation |
|---|---|---|
| `scan_quick(&disk_env, &WindowsOps, &browser_env, &mut control) -> QuickScan` | no | never |
| `clean_quick(&scan, &ticked, &disk_env, &WindowsOps, &browser_env, &mut control) -> QuickReport` | **yes** | never |
| `automatic_cleanup(&disk_env, &WindowsOps, &browser_env, &mut control) -> QuickReport` | **yes** | never |

- `QuickScan::groups` are the lines to show: `title`, `size`, `items`, `note` (shown instead of the size), `cleanable` (false: greyed out, no check box). `QuickScan::total_size()` is the number on "Clean now — 1.2 GB" (Q-02). `QuickScan::all_ticked()` is the initial selection; `QuickScan::items(group)` is the expandable file list.
- `ticked` holds indices into `groups`. There is no second confirmation (Q-02).
- Automatic clean-up: if `settings.settings.automatic_due(now)` (A-04), run `automatic_cleanup` in the background after the window is shown, then `settings.settings.record_automatic_run(Utc::now())`, `settings.save(..)`, and record the run with `report.record(time, RunKind::Automatic)`. The sentence of A-01 and the banner texts of A-05 are interface texts.

### 4.2 Disk clean-up (`engine::disk`, section 3)

| Call | Changes the PC | Elevation |
|---|---|---|
| `scan_disk(&env, &WindowsOps, &mut control) -> DiskScan` | no | not needed; rows that need it come back as `NeedsAdministrator` |
| `clean_category(&row, &env, &WindowsOps, &mut control) -> CategoryClean` | **yes** | needed for rows with `needs_elevation` (D-02, D-04, D-06, D-07, D-08); D-08 also stops and restarts the services `wuauserv` and `bits` (D-20) |

- This version has 15 categories: D-01..D-08, D-11..D-13, D-15..D-18 (D-09 and D-10 are left out). D-13 gives one row per registered handler and never a row for a folder among the user's own files.
- `DiskScan::categories` is one `CategoryScan` per row: `id` (rule id), `instance` (D-13 only), `name`, `description` (tooltip), `group` (`Windows`, `Programs`, `RecycleBin`), `rating` (`Rating::label()`), `status`, `items`, `size`, `confirm_note`, `parts`, `drives`.
- `status`: `Ready`; `NeedsAdministrator` (grey, `status.note()` = "needs administrator rights", not in totals, G-07); `LocationNotUsable` (G-10); `NotAvailable`; `NotPresent` (do not show the row). `CategoryScan::preselected()` tells whether the row starts ticked. `DiskScan::total_size()` counts `Ready` rows only.
- The file list of a row is `row.parts[i].scan.items` (`ScanItem { path, size, last_write, is_folder, files }`). To leave out items the user unticked, clone the row and remove them from `parts[i].scan.items` (for D-11: remove drives from `row.drives`) before `clean_category`.
- Before cleaning show the confirmation with "Deletion is permanent" (G-16), `undo::NO_UNDO_NOTE` (U-04) and `row.confirm_note` if present.
- `CategoryClean { id, instance, name, report, note }`. `report: CleanReport { results, bytes_freed, removed, skipped, cancelled }`; each `ItemResult { path, size, outcome }`; `outcome.to_string()` is the text of G-20. `note` says why a whole row was skipped or cut short.

### 4.3 Browser clean-up (`engine::browser`, section 4)

| Call | Changes the PC | Elevation |
|---|---|---|
| `scan_browsers(&env, &mut control) -> BrowserScan` | no (see note) | never |
| `cookie_sites(&env) -> CookieSites` | no (see note) | never |
| `clean_profile(&env, &browser, &profile, &kinds, &mut control) -> Vec<RowResult>` | **yes** | never |
| `keep::validate_keep_entry(text) -> Result<String, KeepEntryError>` | no | never |
| `is_chromium_user_data_folder(&path) -> bool` | no | never |

- `BrowserScan::browsers`: `BrowserInfo { name, family, folder, running, profiles }`. If `running` is `Some`, show `browser.running_note()` and disable the rows (B-04).
- `ProfileScan { name, path, local_path, rows }`; `BrowserRow { kind, rule, rating, status, size, count, cache, database }`. `kind.label()` is the row text. Cache rows: `size` bytes and `count` files. Database rows (cookies, history, downloads): `count` table rows that would be removed, `size` is 0. `status`: `Ready`, `BrowserRunning`, `InUse`. `BrowserRow::preselected()` is true for ready cache rows only.
- `kinds` are the `RowKind`s the user ticked for that profile. History and Downloads of one profile are cleaned in one transaction when both are passed in the same call (B-24), so pass them together.
- `RowResult { kind, rule, outcome, bytes_freed, removed, skipped, details, schema_version }`; `outcome.to_string()` is the text of B-45; `details` is the per-file `CleanReport` of a cache row.
- Show `browser::LIMITS` (B-02) on the page and `browser::COOKIE_WARNING` before cookies are removed. The confirmation also carries `undo::NO_UNDO_NOTE`.
- Keep list (B-50..B-52): store validated entries in `settings.settings.keep_sites`. `cookie_sites` gives `CookieSite { host, cookies, kept }` for the picker and the names of running browsers it had to skip.
- Extra folders (B-08): check a picked folder with `is_chromium_user_data_folder`, then store it in `settings.settings.extra_browser_folders`.
- Note: scanning opens the cookie and history databases read-only. For a database in write-ahead mode SQLite may create its `-wal`/`-shm` side files while reading.

### 4.4 Broken registry entries (`engine::registry`, section 5)

| Call | Changes the PC | Elevation |
|---|---|---|
| `scan_registry(&system.registry_env(), &mut control) -> RegistryScan` | no | never |
| `backup::begin_restore_point(&WindowsRestorePoints, system.elevated) -> Result<OpenRestorePoint, String>` | **yes** (creates a restore point) | **needed** |
| `backup::remove_entries(&env, &entries, &system.removal_context(now), &mut control) -> Result<RemovalReport, EngineError>` | **yes** | needed for entries with `needs_elevation` (HKLM, R-07); others never |
| `backup::end_restore_point(&WindowsRestorePoints, open)` | — | — |

- Show `registry::NOTICE` (R-01) on the page and `registry::RESTORE_LIMIT_NOTE` (R-24) in the undo centre.
- `RegistryScan::entries`: `RegEntry { category, action, hive, view, path, value_name, data, reason, warning, needs_elevation, snapshot }`. Display with `entry.key_display()`, `entry.value_display()`, `entry.reason`, `entry.warning`; group by `entry.category` (`category.title()`, `RegCategory::ALL`). Entries with `needs_elevation` while `!system.elevated` are greyed out with "needs administrator rights".
- Pass the ticked entries, unchanged, to `remove_entries`. It writes the backup first (R-08, R-20..R-22) and fails with `Err` before anything is removed if the backup cannot be written and read back. `reg.exe` is started hidden from the system directory for the `.reg` export.
- `RemovalReport { backup_id, backup_dir, results, removed, skipped, cancelled }`; `RegItemResult { n, category, key, value, outcome, note }` (`outcome` is `None` for entries after a cancel).
- Restore point (R-25) is optional and off by default. If the user ticked it: call `begin_restore_point` first; on `Err(text)` show the text and let the user continue or cancel; after the run call `end_restore_point`. Offer the option only when elevated.

### 4.5 Broken shortcuts (`engine::shortcuts`, section 6)

| Call | Changes the PC | Elevation |
|---|---|---|
| `scan_shortcuts(&system.shortcut_env(), &mut control) -> ShortcutScan` | no | never |
| `remove_shortcuts(&env, &items, &system.data, now, &mut control) -> Result<ShortcutRemoval, EngineError>` | **yes** (moves files into the undo store) | needed for items with `needs_elevation` (all-users folders) |

- `ShortcutScan { shortcuts, examined }`; `BrokenShortcut { path, name, folder, target, needs_elevation, size, last_write }`. Show `shortcuts::CONFIRM_TEXT` in the confirmation.
- `ShortcutRemoval { backup_id, backup_dir, results, moved, bytes, skipped, cancelled }`; `ShortcutResult::text()` is the result text.

### 4.5a Worktrees of AI coding tools (`engine::worktrees`, section 18)

| Call | Changes the PC | Elevation |
|---|---|---|
| `scan_worktrees(&system.worktree_env(&settings, now), &mut control) -> WorktreeScan` | no | never |
| `remove_worktrees(&env, &items, &mut control) -> CleanReport` | **yes** (deletes for good) | never |

- `WorktreeScan { worktrees, cancelled }`; `Worktree { path, tool, kind, repository, branch, head, last_used, size, files, ignored, blocker }`. Only entries with `removable()` may be ticked; `blocker` says why another one stays.
- Pass the ticked entries unchanged. Each is examined again; one that differs from the scan is `skipped: changed since scan`.
- Record a run with `records::worktrees_record` and `records::failed_in_worktrees`.

### 4.6 Programs (`engine::programs`, section 7)

| Call | Changes the PC | Elevation |
|---|---|---|
| `list_programs(&system.programs_env()) -> Vec<Program>` | no | never |
| `plan_uninstall(&env, &program) -> Result<UninstallPlan, UninstallError>` | no | never |
| `unavailable_reason(&env, &program) -> Option<String>` | no | never |
| `Uninstaller::start(&mut self, &env, &program, system.launcher()) -> Result<UninstallPlan, UninstallError>` | **starts the program's own uninstaller** | never: the uninstaller gets the rights CleanCraft has. If Windows reports that it needs elevation, nothing is started (`UninstallError::NeedsElevation`) |

- `Program { name, publisher, version, install_date, size_kb, uninstall }`. `program.can_uninstall()` is false when the action is disabled (P-04); the tooltip is the text in `UninstallMethod::Disabled(text)`. For the other rows call `unavailable_reason` when the list is shown: `Some(text)` means the action cannot be used; disable it and show the text on the row. Show `programs::NOTE` under the table.
- Reasons a row is disabled (`UninstallError`, all `Display`): `UninstallerMissing`, `CannotIdentify` (P-05); `ScriptHost(name)` when the program of the uninstall command is one of `programs::SCRIPT_HOSTS` (`powershell`, `pwsh`, `cmd`, `wscript`, `cscript`, `mshta`, `rundll32`, `regsvr32`, with or without `.exe`, at any path); `EncodedCommand` when its arguments carry an `-EncodedCommand` switch or a prefix of it; `RunningElevated` when `ProgramsEnv::elevated` is true and the program is not `msiexec.exe` in `FOLDERID_System`. The last three end with `programs::SETTINGS_HINT` ("To remove this program, use Windows Settings > Apps > Installed apps."). `Uninstaller::start` adds `NeedsElevation` (Windows answered `ERROR_ELEVATION_REQUIRED`; nothing was started), `AnotherRunning` and `StartFailed(code)`. `error.is_lasting()` is false only for the last two; a lasting reason stays on the row.
- `Launcher` has one method, `create_process(command_line)`; there is no elevated start. `msiexec.exe` is always planned by its full path in `FOLDERID_System`, for a Windows Installer entry (`/x {ProductCode}`) and for an uninstall command that names it.
- Keep one `Uninstaller` for the whole session. Ask "Start the uninstaller of <name>?" first, then call `start`. While `uninstaller.is_running()` show "uninstaller running" on the row; when it turns false, call `list_programs` again (P-06). `UninstallError` implements `Display`.

### 4.7 Shredder (`engine::shredder`, section 8)

| Call | Changes the PC | Elevation |
|---|---|---|
| `inspect(&system.shred_env(), &paths) -> Vec<ShredItem>` | no | never |
| `shred(&env, &paths, method, warnings_confirmed, &mut control) -> ShredReport` | **yes, cannot be undone** | never asked for; files the user cannot write fail |

- Methods: `Method::ALL`, `method.ui_name()`, `method.note()` (the line under M-4), `method.id()` / `Method::from_id(&settings.settings.shredder_method)`. When any item has `Warning::Flash`, mark methods with `method.not_useful_on_flash()` as "not useful on this drive" but keep them selectable (M-31).
- `ShredItem { path, is_folder, size, files, refusal, warnings }`. Show `refusal.reason()` for refused items and every `warning.text()` in the confirmation dialog. The dialog needs an "I understand" tick and shows `shredder::CONFIRM_TEXT`. Pass `warnings_confirmed = true` only if the dialog showed those warnings; otherwise files with a warning are refused.
- Show `shredder::LIMITS` (M-40..M-44) in the information box and in Help.
- `ShredReport { results, shredded, bytes, not_shredded, cancelled }`; `ShredResult { path, outcome, bytes, method_used }`; `outcome.to_string()` is `shredded`, `refused: <reason>` or `failed: <error>`. `method_used` is set when M-1 was replaced by M-2 (M-31).

### 4.7a Update on request (`engine::update`, section 19)

| Call | Changes the PC | Elevation |
|---|---|---|
| `update(&env, &GitHub, system.launcher(), &mut control) -> Result<UpdateOutcome, UpdateError>` | **yes** (stores and starts the installer, or replaces the program file) | Windows Installer asks for it |
| `clean_up(&env)` | deletes the files an earlier update left | never |

- `env` is `system.update_env()`; `None` in demo mode. Call `update` only on the user's press: it opens a connection.
- After `InstallerStarted` the window has to close at once. After `Replaced` the new version is used from the next start on.
- Progress: `Stage::Downloading` with `bytes_done` and `bytes_total`; before that nothing is reported.

### 4.8 Undo centre (`engine::undo`, section 9)

| Call | Changes the PC | Elevation |
|---|---|---|
| `list_backup_sets(&system.data) -> Vec<BackupSet>` | no | never |
| `restore_set(&set, only, &system.reg, system.elevated, &system::notify_associations_changed, &mut control) -> Result<RestoreReport, EngineError>` | **yes** | needed to restore HKLM entries and shortcuts in all-users folders |
| `delete_backup_set(&system.data, &set) -> Result<(), EngineError>` | **yes** (deletes the backup for good) | never |
| `apply_retention(&system.data, settings.settings.undo_retention_days, now) -> u64` | **yes** when the setting is on | never |

- `BackupSet { kind, id, dir, created_utc, state, entries }`; `kind.label()`, `state.label()` (`complete`, `partly restored`, `restored`, `damaged`). A damaged set has no entries; offer only "Open folder" (`set.dir`) and "Delete backup".
- `UndoEntry { n, label, result, can_restore, restored, restore_result }`. "Restore selected" passes `Some(&[n, …])`, "Restore all" passes `None`.
- `RestoreReport { items, restored, cancelled }`; `RestoreItem { n, label, restored, result }`.
- Call `apply_retention` once at start. With the default (`None`) it does nothing (U-03).

### 4.9 Statistics and log (`engine::stats`, `engine::records`, sections 10 and 12)

After every cleaning run (not after restores, ST-04):

```rust
let record = records::disk_record(Utc::now(), &results);      // or browser_record, registry_record,
stats.record(record.clone());                                   // shortcuts_record, shredder_record,
let _ = stats.save(&system.data);                               // QuickReport::record(time, kind)
records::log_run(&logger, Utc::now(), &record, &records::failed_in_disk(&results));
```

- `stats.summary(now) -> StatsSummary` gives the totals for all time and the last 30 days, the 12 month bars and the table per feature. `stats.reset()` then `save` is "Reset statistics".
- `log_run` writes numbers, and a path only for items whose result is `failed: …` (F-06).

### 4.10 Settings (`engine::settings`, section 11)

`SettingsStore { settings, origin }`; `Settings { language, theme, system_title_bar, age_days { temp, reports_logs, dumps }, shredder_method, keep_sites, extra_browser_folders, undo_retention_days, worktree_age_days, automatic { enabled, interval_days, last_run_utc } }`. Allowed values: `TEMP_AGE_CHOICES`, `REPORT_AGE_CHOICES`, `DUMP_AGE_CHOICES`, `WORKTREE_AGE_CHOICES`, `UNDO_RETENTION_CHOICES`, `AUTOMATIC_INTERVAL_CHOICES`, `SHREDDER_METHOD_CHOICES`. `save` writes atomically; `reset()` restores the defaults and touches neither statistics nor backups (A-06). `system_title_bar` (default `false`) is the interface's "Use system title bar"; it is written to `settings.json` only when it is `true`, so the file of F-04 keeps its documented shape otherwise, and a file without the field reads as `false`.

## 5. Calls that need elevation, in one place

The engine never elevates by itself. Without elevation these calls report "needs administrator rights" / `skipped: access denied` instead of failing:

- `disk::clean_category` for D-02, D-04, D-06, D-07, D-08 (D-08 also needs the right to stop services).
- `registry::backup::remove_entries` and `undo::restore_set` for entries under `HKEY_LOCAL_MACHINE`.
- `registry::backup::begin_restore_point`.
- `shortcuts::remove_shortcuts` and the restore of shortcuts in the public desktop and common start menu.

No call makes Windows show an elevation prompt. CleanCraft does not elevate itself and starts no program elevated (ArtCraft `standards/processes.md`, rules 1 to 5; see "Amendments decided by the spec owner for 0.2.0" at the end of the specification):

- There is no `ShellExecute`, no verb `runas`. The only process start is `win::process::spawn_command_line` (`CreateProcessW`, `lpApplicationName = NULL`), used for an uninstaller, for `explorer.exe` ("Open folder") and, with `CREATE_NO_WINDOW`, for `reg.exe export` (R-22).
- While `system.elevated` is true (the usual state of the installed version from 0.3.0 on: its Start menu entry asks Windows to start CleanCraft as administrator; the program itself asks for nothing), nothing is started except `msiexec.exe`: other uninstallers are refused (`RunningElevated`), `open_folder` is refused, and `remove_entries` does not start `reg.exe` — the entry gets the note `registry::backup::NO_REG_FILE_ELEVATED`, the JSON snapshot is written and read back as always, and restore works from it.
- Script hosts and program loaders are never started (`ScriptHost`), nor commands that carry an encoded command (`EncodedCommand`).
- System programs are started by full path: `msiexec.exe` and `reg.exe` from `FOLDERID_System`, `explorer.exe` from `FOLDERID_Windows`. `reg.exe` runs without a window; its result is shown in the registry result and in the undo centre.

## 6. Command line

`cleancraft --scan-report <file>` runs every scan and writes `engine::report::ScanReport` (numbers per rule id, no names) to `<file>`. Exit code 0 on success, 1 if the report could not be produced, 2 for a wrong command line.

Without an argument the program opens the window; `cleancraft --demo` opens it on invented data (section 8); `--help` prints the commands. The exe is built for the Windows GUI subsystem, so for `--scan-report` and `--help` it attaches to the console it was started from (`system::attach_parent_console()`); its messages then appear there. `src/main.rs` reads the command line only; the window is `cleancraft::ui` (`docs/ui-notes.md`).

## 7. Build notes

- `build.rs` embeds the `asInvoker` manifest (G-03) through linker options; `.cargo/config.toml` links the C runtime statically. Keep both when adding the interface.
- `wininet.dll` and `srclient.dll` are loaded at call time from the system directory and are not in the import table.
- `build.rs` also embeds the icon and the version information (`winresource`) and the translation catalogue (`craft-i18n-build`). The `windows` crate has the additional feature `Win32_System_Console` (for `AttachConsole`).

## 8. Additions made for the interface

Small additions to the engine that the interface needed. No rule of the spec changed its behaviour; all earlier tests pass unchanged.

| Addition | Purpose |
|---|---|
| `engine::demo` (new module): `DemoFixture::create(parent, now)`, `remove()`, `registry_exists()`, the folder accessors, and the stand-ins `DemoOps`, `DemoPaths`, `DemoShredSystem`, `DemoMsi`, `DemoRestorePoints`, `DemoLauncher`, `DemoSystem`. | `cleancraft --demo`: a synthetic PC in one temporary folder plus the throw-away registry subtree `HKCU\Software\CleanCraftDemo\<random>`. Every name is invented. `remove()` deletes only a folder with the fixture's marker file and only keys below `Software\CleanCraftDemo\`. |
| `System::demo(&DemoFixture)`, `is_demo()`, `demo_root()`, `demo_shredder_samples()`. | Builds the same environments as `System::detect`, from the fixture's roots. `elevated` is false and the account is an invented name. |
| `System::ops()`, `restore_points()`, `launcher()`, `paths()`, `association_notifier()`, `accepts_user_path()`, `open_folder()`, `can_open_folders()`. | One place that hands out the Windows stores, so that demo mode can replace all of them (see section 2). In demo mode the launcher starts nothing, no restore point is created, no association change is announced to Windows. |
| `ShredEnv::only_inside: Option<PathBuf>`. | Demo mode: everything outside the fixture is refused as a protected location. `None` in production; `System::shred_env` sets it only for a demo system. |
| `disk::category_name(rule_id)`, `disk::category_texts()`. | The category name for a progress report, and the list of all category names and notes for the translation test. |
| `win::shell::create_shortcut` is compiled outside tests too. | The demo fixture writes its invented shortcuts with it. It is called from nowhere else. |
| `win::sys::attach_parent_console()`, `system::attach_parent_console()`. | Console output of `--scan-report` and `--help` from a GUI-subsystem exe. |

Changes of the follow-up round (process rules, demo, registry reasons):

| Change | Purpose |
|---|---|
| Removed: `System::restart_as_administrator`, `system::restart_as_administrator`, `win::process::shell_execute_runas`, and the elevated start of the `Launcher` trait (it now has `create_process` only). | CleanCraft never elevates itself or another program. |
| `ProgramsEnv::elevated`; `UninstallError::{ScriptHost, EncodedCommand, NeedsElevation, RunningElevated}`, `UninstallError::is_lasting()`; `programs::SCRIPT_HOSTS`, `programs::SETTINGS_HINT`. | Section 4.6 and section 5. |
| `registry::backup::NO_REG_FILE_ELEVATED`; `system::OPEN_FOLDER_ELEVATED`, `System::can_open_folders()`. | Section 5. |
| `target::CommandTarget::executable` for a missing unquoted command: the shortest reading that ends like a file name (`.` and two to four letters or digits), with what follows as arguments; the whole command line when no reading does. | The reason of a registry entry names a path a person recognises ("Points to X:\Programs\Removed Player\player-helper.exe, which does not exist") instead of the shortest prefix. Which entries are reported did not change: an unquoted command is missing only when none of its readings exists (X-02). |
| `BrowserEnv::chromium_browsers: Vec<(String, PathBuf)>`, `browser::known_chromium_browsers(local_app_data)`. | The Chromium-family browsers that are looked for, as data. `System::browser_env` passes the built-in list of section 4.2; a demo system passes its two invented browsers ("Example Browser", "Sample Browser"), which therefore go through the same detection as the built-in ones. |
| `demo::remove_stale(parent) -> StaleSweep`; a fixture holds `cleancraft-demo-in-use.lock` open without sharing and writes its folder into the value `FixtureFolder` of its registry key. | `cleancraft --demo` first removes what a demo that was ended by force left behind: folders `cleancraft-demo-<16 hex digits>` with the marker file directly in the temporary folder, and keys `<16 hex digits>` below `HKCU\Software\CleanCraftDemo`. A fixture whose lock is held belongs to a running demo and stays. Nothing else is looked at. |
| `shredder::LIMITS_SUMMARY`. | The three sentences of the information box on the shredder page (section 8 of the spec); `LIMITS` stays the full text for Help. |

Changes of the icon and window-look round (the engine's behaviour is unchanged; both additions were required by the title bar and the theme of the interface):

| Change | Purpose |
|---|---|
| `Settings::system_title_bar: bool` (`#[serde(default, skip_serializing_if = …)]`). | The setting "Use system title bar" (`docs/ui-notes.md`, section 4). Read before the window opens, because it decides whether the window is created with or without Windows' frame. |
| `win::sys::high_contrast() -> bool` (`SystemParametersInfoW(SPI_GETHIGHCONTRAST)`). | Whether a contrast theme of Windows is on, so that the interface shows the high-contrast variant of the theme. A read of a system parameter; nothing is changed. |
| `win::sys::animation_effects() -> bool` (`SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`), added in 0.3.0. | Whether Windows' setting "Animation effects" is on, so that the interface moves nothing when it is off. A read of a system parameter, like `high_contrast()`; nothing is changed. If Windows does not answer, the result is `true`. |
| `demo::DEMO_PRODUCT_CODE` and one more invented program in the demo fixture ("Demo Planner" by "Example Works"), added in 0.3.0. `DemoMsi::is_known_product` answers `true` for this code and for nothing else. | The fixture's uninstall key of this program is named by the product code, so `programs::list_programs` reads it as a Windows Installer product: the one row of the demo whose uninstaller may be started while `system.elevated` is true (P-05 as amended). It exists only in the fixture's own registry subtree and in the in-memory stand-in; Windows Installer itself is never asked, a real scan or program list cannot see it, and the demo launcher starts nothing. |

The interface shows engine texts in the user's language (`docs/ui-notes.md`, section 5). The engine's texts stay English and are the keys of the catalogue, so a changed engine text needs a changed row in `i18n/de/cleancraft.tsv`; `cargo test` reports a text without a row.
