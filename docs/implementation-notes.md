# CleanCraft engine 0.4.0 — implementation notes

Version 0.3.0 changes the interface (symbols, design, administrator rights as the usual state of the installed version); the engine got two small additions for it (section 9). The scope and the departures below were decided for 0.2.0 and hold unchanged.

What this version implements, where it departs from `docs/spec.md` and why, what the spec left open and how it was decided, and what is missing or untested. Rule ids refer to the spec. Wherever the spec was ambiguous or could not be implemented as written, the more conservative behaviour was chosen (do less, offer less).

## 1. Scope of 0.2.0

Spec sections 1 to 12 are implemented in the engine (library target, `src/engine/`), with these scope decisions:

| Decision | Effect in the code |
|---|---|
| Firefox history and download history (B-42, B-43) are left out because of OQ-6. | Firefox gets cache (B-40) and cookies (B-41) only. No code opens `places.sqlite`. |
| Chromium `Code Cache` is left out (OQ-4). | B-20 covers `Cache` and `Media Cache` only. |
| D-09 (Delivery Optimization) is left out. | No category D-09. The engine never starts PowerShell. |
| D-10 (thumbnail cache of File Explorer) is left out. Decided by the spec owner for 0.2.0. | No category D-10: no row, nothing scanned, nothing in the scan report. Reason: D-10 names `FOLDERID_LocalAppData` as its search root, and G-10 forbids exactly that folder as a root. Resolving the conflict needs a change of the spec with a source. |
| OQ-12: no upper schema-version limits. | Database rules rely on the structure checks of B-06 only. The stated schema version is returned for the log. |
| OQ-1, OQ-2, OQ-3: the limits are accepted as the spec states them. | No per-user non-Installer programs, no hidden system components, no font category. |
| No in-app update mechanism. | None exists. No dependency opens sockets (G-01); `wininet.dll` is used only for its local cache index and is loaded at call time. |

The graphical interface was added on top of this engine afterwards; it is described in `docs/ui-notes.md`, and section 6 below lists what changed in the engine for it. The binary opens the window, and still offers the read-only command `cleancraft --scan-report <file>`.

## 2. Departures from the spec

Each item names the rule, what the code does and why.

### Section 1 — general rules

- **G-03, G-04 (does less; decided by the spec owner for 0.2.0).** There is no "Restart as administrator": CleanCraft never elevates itself, and nothing in the program uses `ShellExecuteExW` or the verb `runas`. Reason: ArtCraft's `standards/processes.md`, rule 3 ("an app or launcher MUST NOT elevate itself"), wins over the spec. The header still shows the account and whether the program runs with standard or administrator rights; rows that need administrator rights stay grey (G-07) with one hint that the user can close CleanCraft and start it from the Start menu entry of the installed version (which, from 0.3.0 on, asks Windows to start it as administrator) or with "Run as administrator" from the right-click menu. The executable itself stays `asInvoker`.
- **G-03.** If Windows cannot report the elevation state, the process is treated as not elevated. The `asInvoker` manifest is embedded by `build.rs` through linker options (no resource compiler, no build dependency).
- **G-07.** A category that needs elevation is not scanned at all without it; it is returned as "needs administrator rights" with size 0. A category root that a non-elevated process cannot read is shown the same way.
- **G-10 (stricter).** A root must be an absolute drive-letter path; `C:`, relative paths and UNC paths are rejected, because Windows would resolve them against the current directory or a server. A root that *contains* one of the forbidden folders is rejected as well.
- **G-12 (stricter).** Before each deletion the folders between the root and the item are checked again to be plain directories, so a folder replaced by a junction after the scan is not followed. An item path must be in canonical absolute form.
- **G-18.** A folder's age is judged at removal time on the folder's own times. Deleting files changes the last-write time of their folder, so with an age limit a folder emptied in this run is removed in a later run. With no age limit it is removed at once.
- **G-19.** The times of a folder item are read from the folder itself, not from its parent's listing, because the listing can lag behind. (Found by a test that failed intermittently.)

### Section 1.3 — target test and command lines

- **X-02, reason text.** An unquoted command line is `missing` only when none of its readings exists (unchanged). The path named in the reason is then the shortest reading that ends like a file name (a dot and two to four letters or digits), for example `…\Removed Player\player-helper.exe` instead of `…\Removed`; if no reading ends like that, the whole command line is named. Tests: `x02_unquoted_path_with_spaces_that_exists_is_never_missing`, `x02_missing_unquoted_command_names_a_recognisable_reading`, and `unquoted_command_lines_with_spaces` for the registry scan.
- **X-03.** The host rule is applied to every candidate of an unquoted command line. A text that still holds two percent signs after expansion counts as unexpanded (T-01).

### Section 3 — disk clean-up

- **D-03, D-04.** A sub-folder is offered as a whole only if the folder's times *and every file in it* pass the age rule, and nothing in it is a reparse point or placeholder. D-04 = `ReportQueue` (whole sub-folders plus loose files) and `WER\Temp` (recursive).
- **D-05.** The default folder `%LOCALAPPDATA%\CrashDumps` is used only when the machine-wide `LocalDumps\DumpFolder` value is absent.
- **D-06.** (a) The single-file rule accepts only a file whose name matches `*.dmp`; it is a file, so the folder guard does not apply to it. (c) The category is off if `LiveKernelReportsPath` exists in either documented key.
- **D-13.**
  - Matching is plain wildcard matching of file names; the attribute filter also applies inside matched folders.
  - "E if the folder needs it" is not predicted: a folder the process cannot read yields no items.
  - `CSIDL` is resolved with `SHGetFolderPathW`; numbers above 0xFF (which could carry flag bits such as "create") are refused.
  - A `Display` or `Description` value that starts with `@` (a resource reference) is not resolved: the title falls back to the sub-key name and no tooltip is shown.
  - A handler is ignored if any resolved folder fails G-10 or is a system or program folder. A folder that does not exist is not a failure.
  - **Personal locations are never offered (D-13; decided by the spec owner for 0.2.0).** A registered handler is ignored as a whole (no row, nothing counted, nothing cleanable) if any of its resolved folders is the user's profile folder, contains it, or lies inside it but outside `FOLDERID_LocalAppData` and `FOLDERID_RoamingAppData`. The test is made on the full path text (`..` resolved), whether or not the folder exists. Reason: CleanCraft must never offer a folder that can hold the user's own files, even unticked and rated "review first". Background: on the development PC one registered handler has a catch-all mask on a folder directly inside the profile (about 70,000 items, about 100 GB).
- **D-18.** The in-use probe runs when cleaning starts, not during the scan.
- **D-20.** A service that does not exist counts as not running. "Already running" on restart counts as success.
- **D-23.** `wininet.dll` is loaded at call time.

### Section 4 — browsers

- **B-04.** Firefox is treated as one browser: a running check that is positive for any profile disables all. A Restart Manager call that fails counts as "not positive". Check 3 for cache rows probes the profile's database files.
- **B-07.** The databases and caches of a running browser are not opened during the scan; its rows are returned as "browser running". Reading a database in write-ahead mode can make SQLite create its `-wal`/`-shm` side files.
- **B-08.** A folder added by hand is shown as "Browser in <path>".
- **B-09.** Profile names are matched exactly: `Default` or a name starting with `Profile ` (with the space).
- **B-21, B-41.** A cookie whose host is not text is left in place.
- **B-22, B-23.** The row count shown is the total number of rows in the tables the rule clears. Table-name exclusions are compared without regard to case. If both rows are ticked, both structure checks must pass or neither runs (B-24).
- **B-31.** A relative profile path with `..`, a colon or an empty part is rejected. Only `IsRelative=1` means relative. The profile is shown under its folder name.
- **B-45.** `bytes_freed` of a database row is how much smaller the file became; for the shared History file it is counted once.
- **B-51.** Only ASCII letters count as letters.
- **Keep-list picker.** `cookie_sites` skips running browsers and reports their names.
- **Quick clean.** The quick scan asks for cache rows only, so no database is opened for it.

### Section 5 — registry

- **R-06.** A result from the 32-bit view is dropped when the 64-bit view holds the same key or value with identical content; the 64-bit verdict stands and the entry acts on the 64-bit view. A different 32-bit twin shows up as its own entry.
- **R-08.** The backup holds the snapshot taken by the scan. An entry is removed only if a fresh read equals that snapshot and the test of R-04 still says "missing"; otherwise it is "skipped: changed since scan". Entries not reached because of a cancel are recorded as "not removed".
- **R-09.** The key is opened with the rights `RegDeleteTreeW` documents (delete, enumerate, query, set value).
- **R-10.** A quoted default value is not judged (T-02 requires the text to start with a drive letter), so it is never offered.
- **R-11.** The unnamed default value of a `Run` key is ignored.
- **R-12.** Only `REG_DWORD` values are considered.
- **R-13.** An `InstallLocation` that is not a string is not judged.
- **R-14 A.** Program identifiers that contain a backslash or surrounding spaces are skipped. Only `ERROR_FILE_NOT_FOUND` counts as "not registered".
- **Tree limits.** A key whose tree is deeper than 32 levels, holds more than 5,000 keys or cannot be read completely is not offered (no complete backup is possible).
- **R-22 while elevated (does less; decided by the spec owner for 0.2.0).** When CleanCraft runs with administrator rights, `reg.exe` is not started, because a program started by an elevated process is elevated too and only `msiexec.exe` may be (ArtCraft `standards/processes.md`, rule 3). The entry gets the note "No .reg file was written: CleanCraft is running with administrator rights and then starts no other program. The backup itself is complete." The JSON snapshot is written and read back before anything is deleted, exactly as without elevation, and restore works from it.
- **R-22.** The `.reg` export is skipped, with a note on the entry, if the key path contains a quotation mark. `reg.exe` is started hidden by its full path in the system directory and given 60 seconds. The JSON snapshot is always written and is what restore uses.
- **R-25.** `srclient.dll` is loaded at call time. Windows does not report when it skips the creation because of the 24-hour rule; the call then looks successful. Error 1058 is reported as "System Restore is turned off", a missing library or function as "not available on this edition of Windows".

### Section 6 — shortcuts

- **S-01.** A root folder that is itself a reparse point is not searched.
- **S-08.** A shortcut is moved only if it lies in a searched folder, is still broken and has the size and last-write time the scan saw; otherwise "skipped: changed since scan".
- **S-09.** If `<name> (restored).lnk` exists as well, the restore of that entry fails. A manifest whose `stored_as` is not `files/<n>.lnk` is refused.

### Section 7 — programs

- **P-01.** A per-user Installer product without a name is not shown (P-03). Its size is unknown.
- **P-05 (does less; accepted by the spec owner for 0.2.0).** An uninstaller is started only when its executable was found as an existing file on a drive-letter path. If the test gives `unknown` (bare file name, network path, drive that is not fixed, unexpanded variable), nothing is started. `programs::unavailable_reason` gives the text for the row: "Not available: the uninstall command of this entry does not name a program file on a local drive, so CleanCraft cannot tell which program it would start and does not start it". Reason: starting such a string would let Windows search for the program by name. The Windows Installer path is taken when the sub-key name is a product code that `MsiEnumProductsExW` reports for the user or the machine.
- **P-05, elevation (does less; decided by the spec owner for 0.2.0).** The fallback to `ShellExecuteExW` with `runas` does not exist. If `CreateProcessW` answers that the uninstaller requires elevation (`ERROR_ELEVATION_REQUIRED`), nothing is started and the row says so and points to Windows Settings > Apps > Installed apps. While CleanCraft itself runs with administrator rights, no uninstaller is started except Windows Installer: a Windows Installer product (`msiexec.exe /x {ProductCode}`), or an uninstall command whose program is exactly `msiexec.exe` in `FOLDERID_System`. A file named `msiexec.exe` anywhere else is an ordinary program and is refused. Reason: `standards/processes.md`, rule 3.
- **P-05, script hosts and encoded commands (does less; decided by the spec owner for 0.2.0).** An uninstall command whose program is `powershell.exe`, `pwsh.exe`, `cmd.exe`, `wscript.exe`, `cscript.exe`, `mshta.exe`, `rundll32.exe` or `regsvr32.exe` (compared by file name without regard to case, with or without `.exe`, at any path, whether the file exists or not) is never started; the row is disabled with the reason and the pointer to Windows Settings. The same holds for a command whose arguments carry PowerShell's `-EncodedCommand` switch or one of its prefixes (`-e`, `-ec`, `-enc`, …); with the script hosts refused this can only be met through another program, and it is checked all the same. Reason: `standards/processes.md`, rules 1 and 2.
- **P-05, full path.** `msiexec.exe` is always started as `"<FOLDERID_System>\msiexec.exe" <arguments>`, also when the uninstall command wrote the path differently (rule 4).
- **P-06.** The process is always started with `CreateProcessW`, so there is always a process to follow.

### Section 8 — shredder

- **M-22.** The named streams are opened while the handle of M-20 is held. That handle has delete access, so the stream handles are opened with `FILE_SHARE_DELETE` (and nothing else); with share mode 0 Windows refuses them.
- **M-24.** After a pattern pass the read-back is compared byte for byte in addition to the SHA-256 comparison.
- **M-25.** If the rename fails (for example the random name is taken; four attempts), the file is still truncated and deleted.
- **M-30.**
  - A folder that *contains* a protected folder is refused as well.
  - Known-folder roots protected as a whole: Profile, ProgramData, LocalAppData, RoamingAppData, Desktop, Documents, Downloads, Pictures, Music, Videos, Public Desktop, Start Menu, Common Start Menu. The spec says "such as"; this is the list used.
  - A drive that does not answer the volume query is refused like a drive of the wrong type.
- **M-31.** A file that carries a warning is refused ("the warning for this file was not confirmed") unless the caller states that the dialog showed the warnings. A drive that does not answer the seek-penalty query gets no flash warning.
- **Cancel** takes effect between files, never inside a file.
- **Partial result.** If overwriting fails after a named stream was already overwritten, the file stays, is reported as `failed`, and is partly overwritten.
- **M-26.** A folder that still holds something after the run (a link, a refused file) stays and gets its own `failed` line.

### Section 9 — undo centre

- **U-01.** State: "complete" while no entry is restored; "restored" when no restorable entry is left; otherwise "partly restored". Entries that were never removed do not count.
- **U-03.** Retention never deletes a damaged set. "Delete backup" only deletes a folder directly inside `undo\registry` or `undo\shortcuts` of the data folder.

### Sections 10 to 12 — statistics, settings, files

- **ST-01.** Category ids used: disk and browser rule ids; `R-10`..`R-14` for registry entries (bytes 0); `S-08` for shortcuts; `M-1`..`M-4` for the shredder (the method actually used). All D-13 rows are added up under `D-13`.
- **ST-03.** Old records are merged per month *and kind*, so the table per feature stays correct.
- **F-03.** A file whose `format` field is wrong is treated like an unknown version: not overwritten.
- **F-06.** A path is logged only for an item whose result is `failed: …`, not for skipped items.

## 3. Things the spec left open

- **Result texts** not fixed by the spec (refusal reasons, notes, limits texts) are worded here in plain English.
- **Scan report.** `cleancraft --scan-report` writes `{"format": "cleancraft-scan-report", "version": 1, …}` with counts and sizes per rule id only.
- **C runtime.** Linked statically (`.cargo/config.toml`), so the program does not depend on the Visual C++ redistributable.
- **Optional libraries.** Only `wininet.dll` and `srclient.dll` are loaded at call time (`LoadLibraryExW` with `LOAD_LIBRARY_SEARCH_SYSTEM32`). The Win32 functions the engine calls directly come from `kernel32.dll`, `advapi32.dll`, `bcrypt.dll`, `combase.dll`, `ole32.dll`, `shell32.dll`, `shlwapi.dll`, `secur32.dll`, `msi.dll` and `rstrtmgr.dll`; the Rust runtime adds `ntdll.dll`, `bcryptprimitives.dll`, `oleaut32.dll` and `api-ms-win-core-synch-l1-2-0.dll`. The window adds system libraries of the tool kit (`user32.dll`, `gdi32.dll`, `dwmapi.dll`, `dxgi.dll`, `imm32.dll`, `opengl32.dll`, `setupapi.dll`, `uiautomationcore.dll`, `uxtheme.dll`); the full list of the release exe is in `docs/ui-notes.md`, section 9. No networking library (`ws2_32.dll`, `winhttp.dll`, `wininet.dll`) is imported.

## 4. Known gaps

- **D-09 and D-10** are not offered (see section 1).
- **D-13** does not offer a registered location among the user's own folders, although Windows' own tool may (see section 2).
- **P-05** does not start uninstallers given as a bare program name, uninstallers that need elevation, uninstall commands that run through a script host or program loader, and — while CleanCraft runs with administrator rights — any uninstaller except Windows Installer; the row says why and points to Windows Settings.
- **G-03/G-04.** No "Restart as administrator". What needs administrator rights is cleaned when CleanCraft was started with them: from 0.3.0 on that is the usual case for the installed version, whose Start menu entry asks Windows for it (packaging; the program asks for nothing). Started from the ArtCraft Launcher or as the portable copy, CleanCraft has standard rights and leaves those rows alone.
- **R-22** writes no `.reg` file while CleanCraft runs with administrator rights.
- **Undo centre.** "Open folder" is not offered while CleanCraft runs with administrator rights; the folder's path is shown and can be copied.
- **Shredder cancel** cannot interrupt a pass over one very large file.
- **Interface texts.** Texts of dialogs that the spec quotes for the interface (A-01, A-05, G-16, P-05 confirmation) are not in the engine; the interface holds them (`src/ui`).
- **Languages.** The engine's texts are English only. The interface translates them through its catalogue (`docs/ui-notes.md`, section 5); `settings.language` selects automatic, English or German.

## 5. Not tested, and why

These need real system locations, services or elevation, which the tests must not touch:

- D-20 with the real services, D-22 emptying a real recycle bin, D-23 deleting real cache entries (tested with a scripted `SystemOps`).
- R-25 against real System Restore (tested with a scripted `RestorePoints`).
- Starting an uninstaller (tested with a scripted `Launcher`; no process is ever started by a test). What Windows answers for a real uninstaller that needs elevation was not tried; the code relies on the documented `ERROR_ELEVATION_REQUIRED` (740).
- Real differences between the 32-bit and 64-bit registry views (the test subtree under `HKCU\Software\CleanCraftTests` is one key in both views).
- Removable, network and optical drives; read-only volumes; compressed, sparse and cloud files (the rules are tested through injected drive facts and attribute values).
- The production wiring in `engine::system` has no unit tests. It was exercised by one read-only run of `cleancraft --scan-report` on the development PC, where only the totals were looked at.
- The `asInvoker` manifest was checked by looking for it in the built file, not by a Windows tool.

## 6. Changes made when the interface was added

The engine was changed only where the interface needed it. `docs/engine-api.md`, section 8, lists every addition. In short:

- **Demo mode.** New module `engine::demo` and `System::demo`: a synthetic PC in a temporary folder and a throw-away registry subtree under `HKCU\Software\CleanCraftDemo`, with in-memory stand-ins for the recycle bin, the internet cache, services, Windows Installer data, restore points and the launcher of uninstallers. Its tests create and remove such fixtures; they never touch real user data.
- **Windows stores through `System`.** `System::ops()`, `restore_points()`, `launcher()`, `paths()`, `association_notifier()`, `accepts_user_path()` and `open_folder()` hand out the production objects, or the demo stand-ins for a demo system. Production behaviour is unchanged.
- **`ShredEnv::only_inside`.** `None` in production. In demo mode the shredder refuses everything outside the fixture.
- **`System::open_folder`.** New, for "Open folder" in the undo centre. It starts `explorer.exe` by its full path in the Windows folder (`win::process::spawn_command_line`) and nothing else. Not covered by a test, because a test must not start a program.
- **`disk::category_name`, `disk::category_texts`.** Read-only accessors for the interface and its translation test.
- **`win::shell::create_shortcut`** is no longer test-only (the demo fixture uses it). **`win::sys::attach_parent_console`** is new (`AttachConsole(ATTACH_PARENT_PROCESS)`), for console output of the GUI-subsystem exe.
- **Lints.** The library and the binary now deny `clippy::unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo` and `unimplemented` outside tests; the engine needed no change for that.
- **Dependencies.** `eframe`/`egui` 0.37 (wgpu), `rfd` (Windows file pickers, no default features), `craft-i18n` and `craft-i18n-build` (git, one revision), `winresource` (build), and for tools only `egui_kittest` and `image`. The `windows` crate gained the feature `Win32_System_Console`. `THIRD-PARTY.md` lists the resolved graph.

Not tested for the same reason as in section 5: `System::open_folder` when it starts File Explorer (its refusals are tested), and the production objects behind `System::ops()`, `restore_points()` and `launcher()` when reached through the window.

## 7. Changes of the follow-up round

Decisions of the spec owner after the review of the interface; the specification lists them by rule id in its last section, "Amendments decided by the spec owner for 0.2.0".

- **Process rules (ArtCraft `standards/processes.md`).** Rule 1: script hosts and program loaders are never started (section 7 above). Rule 2: nothing encoded is passed on. Rule 3: CleanCraft never elevates itself and starts nothing elevated except `msiexec.exe`; `System::restart_as_administrator`, `win::process::shell_execute_runas` and the elevated start of the `Launcher` are deleted, not disabled. Rule 4: the three system programs CleanCraft starts are named by full path from the folder API — `msiexec.exe` and `reg.exe` in `FOLDERID_System`, `explorer.exe` in `FOLDERID_Windows`. Rule 5: only `reg.exe export` runs with `CREATE_NO_WINDOW`; its result is shown in the registry result and in the undo centre. Rules 4 and 5 were already met before this round.
- **Order of the checks in `plan_uninstall`.** Script host (by name, before any look at the disk), then X-01/X-02 (`missing`, `unknown`), then encoded command, then "running elevated". The reason a row shows is therefore the most lasting one.
- **Demo mode.** `demo::remove_stale` (run at every `--demo` start) removes fixtures that an earlier demo left behind after being ended by force. It deletes only: a folder directly in the temporary folder whose name is `cleancraft-demo-` plus 16 hex digits, that is a plain folder (no reparse point), holds the marker file `cleancraft-demo-fixture.txt`, and whose lock file `cleancraft-demo-in-use.lock` can be opened without sharing (a running demo holds it); and a key directly below `HKCU\Software\CleanCraftDemo` whose name is 16 hex digits and whose folder is not in use. The parent key is removed when it is empty. Tests: `stale_fixtures_are_removed_and_nothing_else`, `a_fixture_holds_its_lock_until_it_is_removed`.
- **Demo browsers.** The list of Chromium-family browsers is data in `BrowserEnv` (`chromium_browsers`); production passes the built-in list of section 4.2 of the spec, the demo passes "Example Browser" and "Sample Browser". Detection, profiles, rows and cleaning are the same code for both. The demo no longer uses the "added by folder" path for its browsers.
- **Demo programs.** A sixth invented program, "Sample Archiver", has an uninstall command that runs through `rundll32.exe`, so the demo shows a row that is refused for rule 1.
- **Shredder.** `shredder::LIMITS_SUMMARY` holds the three sentences that section 8 of the spec asks for in the information box; the full limits (`LIMITS`) are in "About and help".
- **Registry result.** The note of R-22 while elevated is the same for every deleted key; the interface shows it once above the result list.

## 8. Changes of the icon and window-look round

The round gave the program its icon (a broom and a dustpan) and the look of the ArtCraft apps (`docs/ui-notes.md`, section 4). The engine changed in two places, both because the interface needed them; no rule of the spec changed its behaviour and every earlier engine test passes unchanged.

- **`settings.system_title_bar`.** A new field of `settings.json` for the interface's "Use system title bar". Section 11 of the spec (F-04) lists the fields of the file and does not know this one. It is therefore written only when it is `true`: a file of a user who never touches the setting is exactly the file of F-04, a file without the field reads as `false`, and `reset()` turns it off with the rest. The test `default_file_matches_the_documented_shape` is unchanged.
- **`win::sys::high_contrast`.** Reads whether a contrast theme of Windows is on (`SPI_GETHIGHCONTRAST`). Read-only.
- **Dependencies.** `craft-theme`, `craft-theme-store` and `craft-window` (feature `ui`) of ArtCraft's `craft-libs`, at the revision already used for `craft-i18n`, came in with what they need (`THIRD-PARTY.md`). None of them opens a network connection. `craft-theme-store` reads one file outside CleanCraft's data folder: the suite's theme choice, `%LOCALAPPDATA%\ArtCraft\themes\selection.json`. CleanCraft never writes there, and demo mode does not read it.

## 9. Changes of the symbols and design round (0.3.0)

The round gave the window its symbols and a friendlier design, and made "running with administrator rights" the state the interface is designed for (`docs/ui-notes.md`, sections 4 and 10). No rule of the spec changed its behaviour, the order of confirmations and warnings and what is ticked at the start are as before, and every earlier engine test passes; one engine test was adapted (the demo fixture now holds seven programs).

- **`win::sys::animation_effects`.** Reads whether Windows' setting "Animation effects" is on (`SPI_GETCLIENTAREAANIMATION`), so that the interface moves nothing when it is off. Read-only, documented like `high_contrast`; if Windows does not answer, effects count as on.
- **Demo fixture: one invented Windows Installer product.** "Demo Planner" by "Example Works", under an uninstall key named by the invented product code `demo::DEMO_PRODUCT_CODE`; the stand-in `DemoMsi` knows this code and nothing else. Reason: while CleanCraft runs with administrator rights only Windows Installer uninstallers may be started (P-05 as amended), so without such a row the demo and the page renders could not show a row that can be started in the usual state. It is demo data only: the key lies in the fixture's throw-away subtree `HKCU\Software\CleanCraftDemo\<random>`, Windows Installer itself is never asked, and the demo launcher starts no program.
- **Administrator rights.** Nothing in the engine changed for it. The executable keeps the `asInvoker` manifest, there is no "Restart as administrator", nothing is started with `runas`, and the process rules of section 7 stand. That the installed version usually runs with administrator rights comes from its Start menu entry (packaging, outside this crate).
- **No new dependency.** The symbols are SVG files compiled into the program and drawn by CleanCraft's own code (`src/ui/icons.rs`); no SVG, image or icon-font crate was added.

## 10. Worktrees of AI coding tools (0.4.0)

New module `engine::worktrees` for section 18 of the spec, with a page of its own.

- **`gix` instead of `git.exe`.** CleanCraft usually runs with administrator rights and may then start no other program (`standards/processes.md`, rule 3), and Git runs programs that a repository names. `gix` is a Git implementation in Rust; the features turned on are `dirwalk`, `index`, `parallel`, `revision`, `sha1` and `status`. No network feature is on.
- **Nothing is started by it either.** `gix` would ask `git.exe` for the place of Git's installation-wide settings, and would run the filter drivers of a repository. The first is avoided by naming the files (`Program Files\Git\etc\gitconfig`, `%LOCALAPPDATA%\Programs\Git\etc\gitconfig`, `%ProgramData%\Git\config`) and allowing a source only if its file exists; the second by removing every `filter` section from the settings in memory. The test `no_program_named_by_a_repository_is_started` covers the drivers; it fails without that step. Settings files pulled in with `include` are not read.
- **Why the installation-wide settings matter.** Git for Windows sets `core.autocrlf` there. Without it every text file whose time differs from the index would look changed.
- **`status.showUntrackedFiles`.** With `no`, `gix` makes no directory walk at all and calls to change it have no effect. The walk is therefore set explicitly.
- **Deleting.** `std::fs::remove_dir_all` with a `\\?\` path is used here and not `fsclean::delete_tree`: it works through handles, never follows a link and removes links as links, where G-12 of the other features leaves them and with them the folder.
- **"In use".** Renaming a folder with an open file in it fails with "access denied" on Windows, so both that code and "sharing violation" are shown as "in use".
- **Size.** Files that are hard links (pnpm, uv) are counted in full, although their space is freed only when the last link goes. The number can be too high there.
- **`settings.worktree_age_days`.** Like `system_title_bar` it is written only when it is not the default, so that the file of F-04 keeps its documented shape.
- **Statistics.** A new kind of run, `worktrees`, with the category id `W-10`. A version of CleanCraft that does not know it cannot read a `stats.json` that contains it.
- **Not covered.** Worktrees in a place the user chose in a tool's settings; entries in `.git/worktrees` whose folder is gone (`git worktree prune` removes them); worktrees on network drives and inside WSL. The scan report of the command line does not contain the feature.
- **Panics in `gix`.** CleanCraft's own code does not panic, but the release build ends the process if a library does. The scan writes nothing, so nothing is lost by it.

## 11. Update on request (0.4.0)

New modules `engine::update` (section 19 of the spec) and `win::http` (one GET request with WinHTTP).

- **No crate for HTTP.** Windows brings everything needed. A crate would have added a TLS library or several hundred thousand lines, and a second list of trusted certificates.
- **`winhttp.dll` at call time.** It is not one of the libraries Windows always takes from the system directory. With an ordinary import, a file of that name beside a portable copy would be loaded at every start, possibly with administrator rights.
- **A connection that ends early** is reported by WinHTTP as the normal end of the content. Size and checksum find it.
- **Where the installer is stored.** Section 19, UP-04. Without administrator rights it lies in the user's data folder, where another program of the same user could exchange it before Windows Installer opens it; such a program could as well exchange any other installer the user starts.
- **After the installation** the package starts the new version (custom action `RestartCleanCraft` in `wix/main.wxs`, only with the property `CLEANCRAFT_RESTART`). If the user declines Windows' prompt, the old version stays and CleanCraft remains closed.
- **Portable copy.** Only the program file is replaced, not the text files that were unpacked with it.
- **If the repository is created again** on GitHub, it gets a new number, and copies up to then find no update any more. `REPOSITORY_ID` in `src/engine/update.rs` has to follow.
- **Tests.** Everything runs against a stand-in for GitHub and Windows Installer; `win::http` against a server on this PC. `github_answers_as_expected` asks the real GitHub and is run by hand. That the package starts the program again is tested by the release workflow.

## 12. Paths named by a repository (0.4.0)

A review of section 10 found three weaknesses, corrected before the feature was released (W-13): the folders above a worktree could have been exchanged for a link between the check and the deletion, and the `.git` file, the settings and the borrowed object folders of a repository could have made Windows contact a server and sign in there. `hold_parents`, `local_path` and `names_only_local_paths` in `engine::worktrees` prevent this.

A second review found two gaps in that correction, closed before the release as well: a held folder that had become empty could still be turned into a link in place (now the temporary file of `hold_parents` keeps it from getting empty; Windows deletes the file with its handle, also if CleanCraft ends unexpectedly), and Git's own abbreviations at the start of a path were not judged as Git expands them. It also named the installer in the data folder (section 11, "Where the installer is stored"): with administrator rights the file lies in the program folder, which only administrators can change; without them only a program of the same user could exchange it, and that program could change the running CleanCraft as well. This was left as it is.
