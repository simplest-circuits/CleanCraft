# CleanCraft — behaviour and rules specification

Version 1 of the clean-room specification. Date: 2026-12-27.
Product: CleanCraft, an open-source PC cleaner for Windows 10 and 11 (x64), written in Rust.
Catalogue identity: publisher `simplest-circuits`, bundle id `io.github.simplest-circuits.cleancraft`.

## 0. How to read this document

- Every rule has an id (for example `D-03`) and ends with one or more source ids in square brackets. The ids resolve in `sources.md`.
- **Own choice (OC-n)** marks a value or design decision that no public source settles. Section 15 lists every own choice with its one-line reason; where the reason is short it is also given in place. These may be changed without research. Screens, wording, file formats and processing order are CleanCraft's own design throughout; the marker is used where a value, threshold, default, list or safety limit had to be chosen.
- **From source (FS-n)** marks a fact that is stated only in a browser's open-source code, because no documentation exists. No code was copied; only names and behaviour are described. Section 16 lists every such rule with the file it rests on.
- **OQ-n** refers to an entry in section 14, "Open questions".
- A rule that has neither a source id nor a marker describes only CleanCraft's own screens, wording, file formats or processing order; it rests on no outside fact.
- "Elevated" means the process token is elevated (rule G-03). "Current user" means the account the process runs as.
- Known folders are written `FOLDERID_Name` and are resolved with `SHGetKnownFolderPath` with `KF_FLAG_DEFAULT`; the returned string is freed with `CoTaskMemFree` [MS-SHGKFP] [MS-KNOWNFOLDER].
- Feature and category names in this document are plain descriptions. They are the names to use in the user interface.

## 1. Product-wide rules

### 1.1 Principles

- **G-01** The program contains no network code: no telemetry, no account, no update check, no download. No dependency that opens sockets may be linked. (own choice OC-01: fixed product decision.) **Changed for 0.4.0 by the project owner: the update on request of section 19 is the one exception.**
- **G-02** A scan only reads. It produces a list of items with sizes. Removal is a separate step that the user starts. The one exception is the optional automatic clean-up (section 11), which the user turns on in advance. (own choice OC-02: fixed product decision.)
- **G-03** Elevation is detected once at start: `OpenProcessToken`, then `GetTokenInformation` with class `TokenElevation`; `TOKEN_ELEVATION.TokenIsElevated` non-zero means elevated [MS-ELEVATION]. The program is built `asInvoker` and never elevates on its own. A button "Restart as administrator" starts the same executable with `ShellExecuteExW` and verb `runas` [MS-SHELLEXECUTEEX], then exits.
- **G-04** The header of the main window always shows the account whose data is being cleaned and whether the program is elevated. Reason: when a standard user elevates with another account's credentials, per-user folders and `HKEY_CURRENT_USER` belong to that other account. (own choice OC-03: avoids cleaning the wrong profile unnoticed.)
- **G-05** Only the current user's profile and machine-wide locations are handled. Other users' profiles are never read or changed. (own choice OC-04: conservative.)
- **G-06** Every category has a rating:
  - **safe**: pre-selected, part of quick clean. Only data that the owning program rebuilds by itself and that holds no settings, sign-ins or user documents.
  - **review first**: listed with size, never pre-selected, never part of quick clean or automatic clean-up.
  (own choice OC-05: two levels are enough; anything in doubt is "review first" or left out.)
- **G-07** An item that needs elevation while the program is not elevated is shown greyed out with the note "needs administrator rights". It is not counted in totals.

### 1.2 File enumeration and deletion

- **G-10** A category root is the folder a rule names. A root is rejected (category shows "location not usable") if, after resolving, it is empty, does not exist, is not a directory, is a reparse point, or equals a drive root, `FOLDERID_Windows`, `FOLDERID_Profile`, `FOLDERID_ProgramData`, `FOLDERID_LocalAppData` or `FOLDERID_RoamingAppData`. (own choice OC-06: a mis-set environment variable or registry value must never make a whole profile or drive a clean-up target.) [MS-KNOWNFOLDER]
- **G-11** Enumeration uses `FindFirstFileExW`/`FindNextFileW` with `\\?\`-prefixed paths so that paths longer than `MAX_PATH` work [MS-MAXPATH].
- **G-12** A directory entry with `FILE_ATTRIBUTE_REPARSE_POINT` (0x400) is never entered and never deleted; a file with that attribute is never deleted [MS-FILEATTR]. (own choice OC-07: junctions and links can point outside the root; `RemoveDirectoryW` would remove a junction itself [MS-REMOVEDIR], which is also not wanted.)
- **G-13** Entries with `FILE_ATTRIBUTE_OFFLINE` (0x1000), `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` (0x400000) or `FILE_ATTRIBUTE_RECALL_ON_OPEN` (0x40000) are skipped [MS-FILEATTR]. (own choice OC-08: their data is not on this disk, so deleting frees nothing and opening may trigger a download.)
- **G-14** "Older than N days" means: creation time and last-write time are both earlier than (now − N × 24 h). Last-access time is not used, because Windows can be configured not to update it [MS-LASTACCESS]. (own choice OC-09.) Exception: procedure D-13 follows its own documented definition.
- **G-15** Files are deleted with `DeleteFileW`. It fails with `ERROR_ACCESS_DENIED` for a read-only file and fails when another process has the file open without `FILE_SHARE_DELETE` [MS-DELETEFILE]. For a read-only file CleanCraft clears the attribute with `SetFileAttributesW` and retries once. (own choice OC-10: read-only leftovers in temp and cache folders are common; the retry stays inside the category root.)
- **G-16** Deletion is permanent. Items are not moved to the recycle bin, because the purpose is to free space. The confirmation dialog says so. (own choice OC-11.)
- **G-17** `MoveFileExW` with `MOVEFILE_DELAY_UNTIL_REBOOT` is never used [MS-MOVEFILEEX]. A file that cannot be deleted now is skipped. (own choice OC-12: no changes that take effect later, out of the user's sight.)
- **G-18** After files are removed, sub-directories that are now empty and themselves older than the category's age limit are removed bottom-up with `RemoveDirectoryW`. The category root itself is never removed [MS-REMOVEDIR]. (own choice OC-13.)
- **G-19** Immediately before deleting an item, CleanCraft checks again that it exists, that its size and last-write time equal the values recorded by the scan, and that it still passes the category's conditions. Otherwise it is skipped with result "changed since scan". (own choice OC-14.)
- **G-20** Each item gets one result: `removed`, `skipped: in use`, `skipped: access denied`, `skipped: changed since scan`, `failed: <Windows error code>`. A failure never stops the run. At the end a summary shows bytes freed, items removed and items skipped per category, with a "details" list. Nothing is retried later. (own choice OC-15.)
- **G-21** Scan and clean both run off the UI thread, show progress (current category, items done) and can be cancelled. Cancel stops before the next item; items already removed stay removed and are reported.
- **G-22** Sizes are the sum of the file sizes reported by enumeration. "Freed" counts only items with result `removed`.

### 1.3 Shared test: does a target exist?

Used by the registry (section 5) and shortcut (section 6) features. Input: a path string. Result: `exists`, `missing` or `unknown`. Only `missing` can ever lead to an item being offered.

- **T-01** Expand environment references with `ExpandEnvironmentStringsW`. A reference to an undefined variable is left unexpanded by Windows [MS-EXPANDENV]; if the result still contains a `%name%` pair, the result is `unknown`.
- **T-02** The path must start with a drive letter, a colon and a backslash. Paths starting with `\\` (UNC) and paths for which `PathIsNetworkPathW` returns TRUE are `unknown` [MS-PATHISNET]. Relative paths and bare file names are `unknown`, because Windows may find them through its search order [MS-CREATEPROCESS].
- **T-03** If the drive letter's bit in `GetLogicalDrives` is clear, the result is `unknown` [MS-GETLOGICALDRIVES]. Otherwise call `GetDriveTypeW` on the root: only `DRIVE_FIXED` (3) continues; `DRIVE_UNKNOWN` (0), `DRIVE_NO_ROOT_DIR` (1), `DRIVE_REMOVABLE` (2), `DRIVE_REMOTE` (4), `DRIVE_CDROM` (5) and `DRIVE_RAMDISK` (6) give `unknown` [MS-GETDRIVETYPE]. (own choice OC-16: a missing or non-fixed drive may simply be unplugged or disconnected.)
- **T-04** Call `GetFileAttributesW`. Success gives `exists`. On failure, `GetLastError` of `ERROR_FILE_NOT_FOUND` (2) or `ERROR_PATH_NOT_FOUND` (3) gives `missing`; every other error (access denied, network errors, device not ready) gives `unknown` [MS-GETFILEATTR] [MS-ERRCODES].
- **T-05** For entries read from the 32-bit registry view (section 5.2): if the path lies under `%windir%\System32`, also test the same relative path under the directory returned by `GetSystemWow64DirectoryW`. The result is `missing` only if both are missing. Reason: for 32-bit programs `%windir%\System32` is redirected to `%windir%\SysWOW64` [MS-FSREDIR] [MS-WOW64DIR].

### 1.4 Shared test: which executable does a command line start?

Used for registry values that hold a command line. Result: an executable path for rule T-01..T-05, or `unknown`.

- **X-01** Trim leading white space. If the string starts with a quotation mark, the executable is the text up to the next quotation mark.
- **X-02** Otherwise apply the order Windows documents for an unquoted command line: take the text up to the first space, then up to the second space, and so on, up to the whole string; for each candidate without an extension also try it with `.exe` appended [MS-CREATEPROCESS]. If any candidate `exists`, the command `exists`. If every candidate is `missing`, the command is `missing`. In all other cases it is `unknown`.
- **X-03** If the executable's file name (case-insensitive) is one of `rundll32.exe`, `msiexec.exe`, `cmd.exe`, `powershell.exe`, `pwsh.exe`, `wscript.exe`, `cscript.exe`, `regsvr32.exe`, `mshta.exe`, `explorer.exe`, `dllhost.exe`, `conhost.exe`, the result is `unknown`. (own choice OC-17: these are hosts; the real target is in the arguments, which CleanCraft does not interpret.)
- **X-04** An empty string, or a string that does not begin with a quoted or unquoted drive-letter path (after T-01 expansion), is `unknown`.

## 2. Quick clean

**What the user sees.** The start page has one large button, "Scan". After the scan it shows the total that can be freed, one line per group with its size, and two controls: "Clean now" and "Review details". "Review details" opens the group list with a check box per group and an expandable file list; "Clean now" removes everything that is ticked. All groups start ticked. After cleaning, the summary of rule G-20 is shown.

- **Q-01** Quick clean covers exactly the categories rated safe: D-01, D-03, and the cache category of every detected browser profile (B-20, B-40). (own choice OC-18: smallest set that is regenerated by its owner.)
- **Q-02** "Clean now" is the one click the product description promises; there is no second confirmation dialog. The button label carries the size ("Clean now — 1.2 GB"). (own choice OC-19.)
- **Q-03** A browser that is running (B-04) is shown as "skipped — close <browser name> and scan again" and contributes nothing.
- **Q-04** Quick clean never asks for elevation. Locations that need it (D-03 when not readable) are shown as in G-07.

## 3. Disk clean-up

**What the user sees.** A page with a "Scan" button. The result is a list of categories grouped as "Windows", "Programs" and "Recycle bin". Each row has a check box, the category name, a rating badge ("safe" or "review first"), item count and size. A row expands to show its files (path, size, last-write date; the first 1,000 entries, then "and N more" — OC-20: keeps the list responsive). Safe rows start ticked; review-first rows start unticked. "Clean selected" opens a confirmation dialog that lists the ticked categories, the total size and the sentence "These files are deleted permanently. They are not moved to the recycle bin." Categories with a "confirm" note in the table show an extra sentence in that dialog.

### 3.1 Category table

Age limits use rule G-14. "E" in the last column means elevation is required.

| Id | Category (UI name) | Location and mask | Conditions | Rating | Sources |
|---|---|---|---|---|---|
| D-01 | Temporary files of the current user | The user's temporary folder. Windows picks it in this order: `TMP`, `TEMP`, `USERPROFILE`, Windows directory. CleanCraft reads the environment variables `TMP`, then `TEMP`, itself and uses the first that is set. All files, recursive. | Not offered if neither variable is set (the documented fall-backs are the profile and the Windows folder, which must never be a target) or if the folder fails G-10. Files older than 7 days (own choice OC-21: installers and running programs keep working files for days; Windows documents no age). | safe | MS-GETTEMPPATH, MS-GETTEMPPATH2, MS-STORAGECSP |
| D-02 | Temporary files of Windows and services | (a) Expanded `TEMP` and `TMP` values of `HKLM\System\CurrentControlSet\Control\Session Manager\Environment`; (b) `FOLDERID_Windows\SystemTemp`, the path Windows gives SYSTEM processes. All files, recursive. | Older than 7 days (own choice OC-21). Roots pass G-10. | review first, E | MS-ENVVARS, MS-GETTEMPPATH2 |
| D-03 | Archived Windows error reports | `FOLDERID_ProgramData\Microsoft\Windows\WER\ReportArchive\*` (reports already uploaded). Whole report sub-folders. | Sub-folder older than 30 days (own choice OC-22: keeps recent reports for troubleshooting). Skipped silently if not readable. | safe | MS-WER-STORE, MS-VDI |
| D-04 | Queued Windows error reports | `FOLDERID_ProgramData\Microsoft\Windows\WER\ReportQueue\*` (waiting for upload) and `...\WER\Temp\*`. | Older than 30 days (own choice OC-22). | review first, E | MS-WER-STORE, MS-VDI |
| D-05 | Crash dumps of programs | Value `DumpFolder` (REG_EXPAND_SZ) under `HKLM\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps` and under each of its per-application sub-keys; default when absent: `%LOCALAPPDATA%\CrashDumps`. Mask `*.dmp`, not recursive. | Older than 7 days (own choice OC-23: a fresh dump is usually still wanted). | review first | MS-WER-DUMPS, MS-WER-SETTINGS |
| D-06 | Memory dumps of Windows | (a) File named by `DumpFile`, default `%SystemRoot%\Memory.dmp`; (b) folder named by `MinidumpDir`, default `%SystemRoot%\Minidump`, mask `*.dmp`; both values under `HKLM\System\CurrentControlSet\Control\CrashControl`; (c) `%SystemRoot%\LiveKernelReports`, mask `*.dmp`, recursive, only when no `LiveKernelReportsPath` value redirects it. | Older than 7 days (own choice OC-23). | review first, E | MS-MEMDUMP, MS-WER-SETTINGS, MS-SETUP-LOGS |
| D-07 | Old Windows servicing and update logs | (a) `%windir%\Logs\CBS`: every file except `CBS.log`; (b) `%windir%\Logs\WindowsUpdate`: `*.etl`; (c) `FOLDERID_ProgramData\USOShared\Logs`: `*.etl`. Not recursive. | Older than 30 days (own choice OC-24: logs are needed to diagnose update failures). The active `CBS.log` is never touched. | review first, E | MS-CBSLOG, MS-WU-LOGS, MS-VDI |
| D-08 | Windows Update download cache | `%systemroot%\SoftwareDistribution\Download\*`, recursive. | Procedure D-20. "Confirm" note: "Windows Update downloads these files again if it still needs them." | review first, E | MS-WU-RESET |
| D-09 | Delivery Optimization cache | No path rule; uses Windows' own command, rule D-21. | "Confirm" note as D-08. | review first, E | MS-DO-REF, MS-DO-MON |
| D-10 | Thumbnail cache of File Explorer | Files named `thumbcache*.db` below `FOLDERID_LocalAppData`, recursive. | No age limit; Windows rebuilds the files. Usually in use while Explorer runs; then skipped (G-20). The search scope is OC-25: Microsoft's guidance names only the file mask, so the search is limited to the user's local application data. | review first | MS-VDI |
| D-11 | Recycle bin | Per fixed drive (T-03): `SHQueryRecycleBinW` gives size and item count; emptied with `SHEmptyRecycleBinW`. | Rule D-22. "Confirm" note: "Everything in the recycle bin of the selected drives is deleted for good." Rated review first because it holds user files (own choice OC-26). | review first | MS-RECYCLE, MS-STORAGECSP |
| D-12 | Legacy Windows internet cache | Entries of the WinINet cache (`FOLDERID_InternetCache`), through the cache API, rule D-23. | Entries in use are skipped. | review first | MS-WININET-CACHE, MS-KNOWNFOLDER |
| D-13 | Clean-up locations registered with Windows | One row per data-driven clean-up handler in the registry, procedure D-13 in 3.2. | As registered. | review first (E if the folder needs it) | MS-DISKCLEANUP |
| D-15 | Cache of pip (Python packages) | `%LocalAppData%\pip\Cache\*`, recursive. | Present only if the folder exists. Holds HTTP responses and built wheels; pip's own command clears the same data. | review first | PIP-CACHE |
| D-16 | Cache of npm (Node.js packages) | `%LocalAppData%\npm-cache\_cacache\*`, recursive. | Default location only (own choice OC-27: a relocated cache is not followed, to avoid reading tool configuration). Vendor calls the cache self-healing. | review first | NPM-CACHE |
| D-17 | Caches of NuGet (.NET packages) | http-cache: `NUGET_HTTP_CACHE_PATH` or `%localappdata%\NuGet\v3-cache`; temp: `NUGET_SCRATCH` or `%temp%\NuGetScratch`; plugins-cache: `NUGET_PLUGINS_CACHE_PATH` or `%localappdata%\NuGet\plugins-cache`. Recursive. | The global-packages folder is never touched (own choice OC-28: projects must be restored again after it is cleared). | review first | NUGET-FOLDERS |
| D-18 | Cache of Microsoft Teams | New Teams: `%userprofile%\appdata\local\Packages\MSTeams_8wekyb3d8bbwe\LocalCache\Microsoft\MSTeams\*`. Classic Teams: `%appdata%\Microsoft\Teams\*`. All files and folders. | Vendor requires Teams to be quit first: if any file in the folder cannot be opened with share mode 0 (`ERROR_SHARING_VIOLATION`), the whole category is skipped as "in use" (own choice OC-29). "Confirm" note: "Teams starts more slowly next time and its diagnostic logs are deleted." | review first | MS-TEAMS-CACHE, MS-CREATEFILE |

Notes to the table:

- D-01: Storage Sense, the clean-up built into Windows, also deletes "the user's temporary files that aren't in use" by default [MS-STORAGECSP]; this is the precedent for rating the category safe.
- D-03/D-04: Microsoft documents the base folder `%ProgramData%\Microsoft\Windows\WER`, that `ReportQueue` holds reports waiting for upload and `ReportArchive` holds uploaded ones [MS-WER-STORE]; Microsoft's own image-preparation guidance deletes the contents of all three folders [MS-VDI].
- No third-party location is included unless its vendor documents it. Gradle and Go caches were examined and left out: their vendor pages do not state a Windows path or that manual deletion is supported [see sources.md, "examined, not used"].

### 3.2 Procedures

- **D-13** (registered clean-up locations) Enumerate the sub-keys of `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches`. Use a sub-key only if its default value equals the data-driven cleaner's class id `{C0E13E61-0CC6-11d1-BBB6-0060978B2AE6}` (case-insensitive). Other handlers are COM objects and are ignored. Interpret the documented values [MS-DISKCLEANUP]:
  - `Folder` (REG_SZ, REG_MULTI_SZ or REG_EXPAND_SZ): one or more folders; in a REG_SZ several are separated by `|`. Expand environment references. If `CSIDL` (REG_DWORD) is present, exactly one folder is allowed and the special folder's path is put in front of it. A leading `?:` is replaced by each fixed drive in turn (own choice OC-30: Windows substitutes "the current drive"; CleanCraft has none). If `Folder` is absent, the handler is ignored, as Windows does since Vista SP1. Folders that contain `*` or `?` elsewhere are ignored (own choice OC-31: keeps matching simple and predictable).
  - `FileList` (REG_SZ or REG_MULTI_SZ): masks with `*` and `?`; in a REG_SZ separated by `|` or `:`.
  - `Flags` (REG_DWORD or REG_BINARY): `0x1` search sub-folders; `0x4`, `0x8`, `0x10` also remove read-only, system, hidden files respectively (without the flag such files are left); `0x40` match the masks against directories and remove matches with their content. `0x80` (run only when disk space is critically low): the handler is ignored. `0x2` (remove registration after one run) and `0x100` (remove the parent directory) are not acted on (own choice OC-32: CleanCraft never edits the registration and never removes a root).
  - `LastAccess` (REG_DWORD or REG_BINARY): number of days that must have passed since a file was last accessed or a directory was created.
  - `CleanupString`: never executed (own choice OC-33: running registered command lines is outside a cleaner's remit).
  - Row title: the `Display` value, or the sub-key name if absent; `Description` is shown as a tooltip.
  - Every resolved folder must pass G-10 and must not equal `FOLDERID_System`, `FOLDERID_ProgramFiles` or `FOLDERID_ProgramFilesX86`; otherwise the handler is ignored (own choice OC-34).
  - Files already counted by another category in the same scan are not counted twice (compare by full path).
- **D-20** (Windows Update download cache) Follows Microsoft's troubleshooting procedure [MS-WU-RESET], restricted to the `Download` folder (own choice OC-35: the `DataStore` folder holds the update history and is left alone). Steps: (1) note whether services `wuauserv` and `bits` are running; (2) stop those that are, with `ControlService(SERVICE_CONTROL_STOP)`, which needs the `SERVICE_STOP` right [MS-CONTROLSERVICE]; wait up to 30 s each (own choice OC-36); if a service does not stop or reports dependent services running, abort the category and report; (3) delete the contents of `Download` under rules G-12..G-20; (4) start again exactly the services that were running in step 1. Step 4 runs even if step 3 fails or is cancelled.
- **D-21** (Delivery Optimization cache) Size: run `powershell.exe -NoProfile -NonInteractive -Command "(Get-DeliveryOptimizationPerfSnap).CacheSizeBytes"` and parse the integer. Clean: run `powershell.exe -NoProfile -NonInteractive -Command "Delete-DeliveryOptimizationCache -Force"`, which "lets you clear files from the cache and remove all persisted data related to them" [MS-DO-MON]. `-NoProfile` stops profile scripts from loading, `-NonInteractive` makes prompts fail instead of waiting, and with `-Command` the exit code is 0 on success and 1 on failure [MS-POWERSHELL-EXE]. `powershell.exe` is started by full path from inside `FOLDERID_System`, never through the `PATH` variable (own choice OC-98: a program of the same name elsewhere must not be run; the exact sub-folder is OQ-13). Non-zero exit code or unparsable output: category shows "not available". The cache folder is not touched directly, because Microsoft states only that it lives on the system drive and can be relocated by policy [MS-DO-REF]. (own choice OC-37: use the vendor's command instead of guessing the folder.)
- **D-22** (recycle bin) Scan: for each fixed drive call `SHQueryRecycleBinW` with the drive root; `SHQUERYRBINFO.i64Size` and `i64NumItems` give the row's numbers; `cbSize` must be set before the call. Drives with zero items are not listed. Clean: after CleanCraft's own confirmation, call `SHEmptyRecycleBinW(NULL, <drive root>, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)` for each ticked drive. A failure HRESULT is reported per drive. There is no age filter: the API empties the whole bin of a drive [MS-RECYCLE].
- **D-23** (legacy internet cache) Enumerate with `FindFirstUrlCacheEntryW` (search pattern NULL, which returns content entries only, not cookies or history) and `FindNextUrlCacheEntryW`; sum the sizes in the returned entry information; close with `FindCloseUrlCache`. Clean: call `DeleteUrlCacheEntryW` with each entry's source name. `ERROR_ACCESS_DENIED` means the entry is in use; count it as "skipped: in use" [MS-WININET-CACHE].

### 3.3 Never touched by disk clean-up

- **D-30** The component store (`%windir%\WinSxS`): Microsoft warns that deleting from it "may severely damage your system" [MS-WINSXS].
- **D-31** A previous Windows installation (`Windows.old`): Windows removes it itself after ten days and offers removal in Settings [MS-WINOLD].
- **D-32** Event logs (`*.evtx`), the paging and hibernation files, `%windir%\Installer`, `%windir%\Inf`, the driver store, `%windir%\Prefetch`, user document folders including Downloads. (own choice OC-38: either needed by Windows or user data. Storage Sense itself does not clean Downloads unless the user opts in [MS-STORAGECSP].)
- **D-33** Anything matched only by a file extension somewhere on a drive. Every rule starts from a named folder. (own choice OC-39.)

## 4. Browser clean-up

**What the user sees.** A page that lists each detected browser, and under it each profile (folder name). For each profile four rows: "Cache", "Cookies", "Browsing history", "Download history", each with a size or row count. Cache is rated safe and starts ticked; the other three are review first and start unticked (own choice OC-40: removing them signs the user out of sites or removes data they may look for). A browser that is running shows one line, "<name> is running — close it and scan again", and its rows are disabled. A button "Sites to keep" opens the keep list (4.5). Bookmarks and saved passwords are not shown anywhere, because they are never touched. "Clean selected" opens a confirmation dialog as in section 3; when Cookies is ticked it adds "You will be signed out of websites that are not on your keep list."

### 4.1 Rules for all browsers

- **B-01** Never touched: bookmarks, saved passwords, form/autofill data, extensions, settings, open-tab session files, site permissions, site storage other than cookies. In Chromium profiles this means in particular `Bookmarks`, `Login Data`, `Web Data`, `Preferences`, `Secure Preferences`, `Favicons`, `Extension Cookies`, `Local State`; in Firefox profiles every file except `cookies.sqlite`, `places.sqlite` and the `cache2` folder. (own choice OC-41 for the scope; names from [CR-CONST], [CR-HISTCONST], [MOZ-PROFILE-KB].)
- **B-02** Limits shown in the page's help text: (a) only cookies are removed, other site data stays; (b) page icons of visited sites stay, because the icon store is shared with bookmarks; (c) data stored in a sync account is not removed and may come back; (d) removed rows are overwritten and the database compacted (B-06), but copies may remain elsewhere on disk (see 8.4).
- **B-03** A running browser is never cleaned and never closed by CleanCraft. (own choice OC-42.)
- **B-04** Three checks decide "running" for a profile; any positive result disables all rows of that browser:
  1. The browser's own lock file (B-10 or B-30).
  2. Restart Manager: `RmStartSession` (flags 0), `RmRegisterResources` with the full paths of the profile's existing database files, `RmGetList`; if it reports one or more processes, the browser is running, and the first `strAppName` is shown. `RmEndSession` afterwards [MS-RSTMGR].
  3. Immediately before each database or cache operation: `CreateFileW` on the database file with share mode 0, which fails with `ERROR_SHARING_VIOLATION` if any other handle is open [MS-CREATEFILE]. On failure the row's result is "skipped: in use".
- **B-05** All database work uses SQLite through a statically linked, bundled SQLite (public domain). A database file is never deleted, renamed or copied apart from its `-journal`, `-wal` and `-shm` companion files, and those are never removed by hand: separating a database from a hot journal corrupts it [SQLITE-FILES].
- **B-06** Standard database procedure, used by every row-level rule below:
  1. Open read-write without create. Set busy timeout 0. `SQLITE_BUSY` or `SQLITE_LOCKED` at any point: stop, result "skipped: in use".
  2. Run the rule's structure check (tables and columns via `PRAGMA table_info`). If it fails: stop, result "skipped: unknown format", nothing changed.
  3. `PRAGMA secure_delete = ON` (SQLite then "overwrites deleted content with zeros").
  4. `BEGIN IMMEDIATE`; run the rule's statements.
  5. `PRAGMA quick_check`; anything other than a single row `ok`: `ROLLBACK`, result "failed: check", nothing changed.
  6. `COMMIT`; then `PRAGMA wal_checkpoint(TRUNCATE)`; then `VACUUM` (rebuilds the file so that freed pages are dropped; needs free disk space of up to twice the database size — if it fails, report "cleaned, not compacted"). `VACUUM` is not run on Firefox's `places.sqlite` (own choice OC-92: that file holds the bookmarks; it is changed as little as possible, and step 3 already zeroes the removed content).
  7. Never change `journal_mode`, `user_version`, the schema, or any table the rule does not name.
  Any SQL error inside step 4 (for example an unknown function used by a stored trigger): `ROLLBACK`, result "skipped: unknown format". [SQLITE-PRAGMA] [SQLITE-VACUUM] (own choice OC-43: all-or-nothing edits with a check before commit.)
- **B-07** Row counts shown by the scan are read with the database opened read-only; if that fails with `SQLITE_BUSY`, the row shows "in use".

### 4.2 Chromium-family browsers

Built-in list (own choice OC-44: only browsers whose vendor documents the folder):

| Browser | User data folder | Source |
|---|---|---|
| Google Chrome (stable, Beta, Dev, Canary) | `%LOCALAPPDATA%\Google\Chrome\User Data`, `...\Chrome Beta\User Data`, `...\Chrome Dev\User Data`, `...\Chrome SxS\User Data` | CR-USERDATADIR |
| Chromium | `%LOCALAPPDATA%\Chromium\User Data` | CR-USERDATADIR |
| Microsoft Edge | `%LOCALAPPDATA%\Microsoft\Edge\User Data` (Microsoft gives the default profile as `C:\Users\<user>\AppData\Local\Microsoft\Edge\User Data\Default`) | MS-EDGE-UDD |
| Vivaldi | `%LOCALAPPDATA%\Vivaldi\User Data` (vendor gives `C:\Users\<user>\AppData\Local\Vivaldi\User Data\Default`) | VIV-PROFILE |

- **B-08** "Add a browser folder": the user may pick a folder by hand; it is accepted as a Chromium user data folder if it contains a file `Local State` and at least one profile folder as defined in B-09. This is how browsers without a vendor-documented folder (see OQ-3) can be cleaned. The browser's own "about" page shows the profile path, whose parent is the user data folder [CR-USERDATADIR]. (own choice OC-45.)
- **B-09** Profiles are the sub-folders of the user data folder named `Default` or starting with `Profile ` (with the space) that contain a file `Preferences`. `Guest Profile` and `System Profile` are ignored. (from source FS-01: names are constants in Chromium's code; the documentation only says a profile is a sub-directory, "often Default".) [CR-CONST] [CR-USERDATADIR]
- **B-10** Lock file: a file named `lockfile` directly in the user data folder. While Chromium runs it holds this file open for writing and lets others only read it; the file is created delete-on-close. Test: if the file exists, `CreateFileW(lockfile, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, OPEN_EXISTING)`; `ERROR_SHARING_VIOLATION` (32) means running. If the open succeeds, close the handle at once without writing (a left-over file; not running by this check). (from source FS-02: the lock file is described only in code.) [CR-SINGLETON] [MS-CREATEFILE] [MS-ERRCODES]
- **B-11** Edge and Vivaldi do not document their profile layout. CleanCraft applies the Chromium layout to them only because each rule checks that the named file exists and has the expected structure (B-06 step 2); a missing or different file means the row is not offered. (own choice OC-46.)
- **B-20** Cache (safe). Remove the contents of these folders inside each profile, leaving the folders themselves:
  - `Cache` — the HTTP cache. On Windows the cache directory is the profile directory [CR-USERDATADIR]; the folder name is a code constant (from source FS-03) [CR-CONST]. Chromium's design document says every file in the cache folder is part of the cache and that the whole set is recreated if a file is missing or corrupt [CR-DISKCACHE].
  - `Code Cache` — compiled script cache (from source FS-04: name appears only in code; read through a summary of a truncated file, see OQ-4) [CR-CODECACHE].
  - `Media Cache` — a second cache folder name defined in the same constants file; cleaned only if the folder exists (from source FS-05: name appears only in code) [CR-CONST].
  No other folder is treated as a cache (graphics shader caches are OQ-4).
- **B-21** Cookies (review first). File: `<profile>\Network\Cookies`; if that does not exist, `<profile>\Cookies`. (from source FS-06: the cookie database is named `Cookies` and is placed in the `Network` sub-folder of the profile; older profiles may still have it in the profile root.) [CR-CONST] [CR-NETCTX]
  - Structure check: table `cookies` with a column `host_key`; table `meta`. (from source FS-07) [CR-COOKIESTORE] [CR-META]
  - `host_key` is plain text even when cookie values are encrypted, so no decryption is needed or attempted. (from source FS-07)
  - Statements: `SELECT DISTINCT host_key FROM cookies;` — for each host that is not kept by rule B-50: `DELETE FROM cookies WHERE host_key = ?1;`
- **B-22** Browsing history (review first). File: `<profile>\History` (from source FS-08: file name constant) [CR-HISTCONST].
  - Structure check: tables `urls`, `visits` and `meta` exist; no entry of type `table` in `sqlite_master` whose SQL starts with `CREATE VIRTUAL TABLE`. (from source FS-09: table names from code.) [CR-HISTDB] [CR-META]
  - Statements: for every name returned by `SELECT name FROM sqlite_master WHERE type = 'table'`, except names starting with `sqlite_`, the table `meta`, and tables named `downloads` or starting with `downloads_`: `DELETE FROM "<name>";`
  - Reason for clearing all remaining tables rather than a fixed list: the history database holds only history-derived data besides `meta` and the download tables (bookmarks are not stored in it), and clearing every such table leaves the same state as a new profile, whichever Chromium version created it. (own choice OC-47; table inventory FS-09.) The schema version in `meta` (key `version`; 70 at the revision read) is logged, not changed.
- **B-23** Download history (review first). Same file. Structure check: table `downloads` exists. Statements: `DELETE FROM "<name>";` for the table `downloads` and every table whose name starts with `downloads_` (at the revision read: `downloads_url_chains`, `downloads_slices`). (from source FS-10) [CR-HISTDB] Downloaded files themselves are not touched; Chrome's own feature behaves the same way [GOOG-CLEAR].
- **B-24** If both B-22 and B-23 are ticked they run in one transaction on the one file.

### 4.3 Firefox

- **B-30** Lock file: `parent.lock` in the profile folder. Firefox keeps it open with share mode 0 while the profile is in use and never deletes it. Test: `CreateFileW(parent.lock, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, OPEN_EXISTING)`; `ERROR_SHARING_VIOLATION` means running; success (close the handle at once) or file-not-found means not running by this check. (from source FS-11: documented only in code.) [FX-LOCK-SRC] [MS-CREATEFILE]
- **B-31** Profile discovery. Mozilla documents `%APPDATA%\Mozilla\Firefox\Profiles\` as the place of profile folders [MOZ-PROFILE-KB]. Read `%APPDATA%\Mozilla\Firefox\profiles.ini`: each section named `Profile<number>` has keys `Name`, `IsRelative` (`1` or `0`) and `Path`; with `IsRelative=1` the path is relative to the folder that holds `profiles.ini`; accept `/` or `\` as separator. (from source FS-12: file format appears only in code.) [FX-PROFILE-SRC] If `profiles.ini` is missing or unreadable, fall back to every sub-folder of `%APPDATA%\Mozilla\Firefox\Profiles` that contains `places.sqlite` or `cookies.sqlite` (own choice OC-48). A profile folder is used only if it exists and passes G-10.
- **B-32** Local folder of a profile. For a relative profile it is the same relative path under `%LOCALAPPDATA%\Mozilla\Firefox`; the code builds the local data directory from `FOLDERID_LocalAppData` in parallel to the roaming one. For an absolute-path profile, look in the profile folder itself. (from source FS-13; see OQ-5.) [FX-PROFILE-SRC]
- **B-40** Cache (safe). Remove the contents of the folder `cache2` in the profile's local folder (B-32), and of a `cache2` folder in the profile folder if one exists; keep the `cache2` folder. Firefox's cache documentation describes one file per entry under `<profile>/cache2/entries/` and index files in `cache2`, and that a missing index is rebuilt [FX-CACHE2]. A folder is treated as this cache only if it is named `cache2` and contains a sub-folder `entries` or a file `index` (own choice OC-49).
- **B-41** Cookies (review first). File `cookies.sqlite` in the profile folder [MOZ-PROFILE-KB]. Structure check: table `moz_cookies` with a column `host`. (from source FS-14) [FX-COOKIES-SRC] Statements: `SELECT DISTINCT host FROM moz_cookies;` — for each host not kept by rule B-50: `DELETE FROM moz_cookies WHERE host = ?1;`
- **B-42** Browsing history (review first). File `places.sqlite` in the profile folder; it also holds bookmarks and the download list [MOZ-PROFILE-KB] [FX-PLACES-DOC]. Bookmarked pages are the rows of `moz_places` with `foreign_count` greater than 0; they are kept. The statements below are CleanCraft's own; they reach the same end state as Firefox's own "clear all history" routine, and do by hand what Firefox's per-connection (temporary) triggers would do, because those triggers do not exist for an outside connection. (from source FS-15: the table layout and the clearing routine exist only in code.) [FX-PLACES-SRC] Removing all visits also removes the download visits (type 7), so this rule removes the download annotations as well and no half-records stay (own choice OC-93: browsing history therefore includes download history in Firefox; the row says so).
  - Structure check: tables `moz_places` (columns `id`, `foreign_count`, `visit_count`, `last_visit_date`, `frecency`, `origin_id`), `moz_historyvisits` (columns `id`, `place_id`, `visit_date`, `visit_type`), `moz_annos` (columns `place_id`, `anno_attribute_id`), `moz_anno_attributes` (columns `id`, `name`), `moz_origins` (column `id`), `moz_bookmarks` (column `fk`, the page a bookmark points to). `PRAGMA user_version` is logged (89 at the revision read).
  - Before `BEGIN`: `PRAGMA foreign_keys = ON` (it cannot be changed inside a transaction).
  - Statements, in this order:
    1. `CREATE TEMP TABLE cc_gone AS SELECT id FROM moz_places WHERE foreign_count = 0 AND id NOT IN (SELECT fk FROM moz_bookmarks WHERE fk IS NOT NULL) AND id NOT IN (SELECT place_id FROM moz_keywords WHERE place_id IS NOT NULL);` — the pages that are history only. The last two conditions are a guard in case the counter is wrong (own choice OC-91: a page that a bookmark or keyword points to must survive even if the counter is stale); the keyword condition is left out if `moz_keywords` does not exist.
    2. `DELETE FROM moz_historyvisits;`
    3. For each table other than `moz_historyvisits` that has a column `visit_id`: `DELETE FROM "<t>" WHERE visit_id NOT IN (SELECT id FROM moz_historyvisits);`
    4. `DELETE FROM moz_annos WHERE anno_attribute_id IN (SELECT id FROM moz_anno_attributes WHERE name IN ('downloads/destinationFileURI', 'downloads/metaData'));`
    5. For each table other than `moz_places`, `moz_bookmarks` and `moz_keywords` that has a column `place_id` (at the revision read: `moz_annos`, `moz_inputhistory`, `moz_places_extra`, `moz_places_metadata`, `moz_newtab_shortcuts_interaction`): `DELETE FROM "<t>" WHERE place_id IN (SELECT id FROM cc_gone);`
    6. If present: `DELETE FROM moz_places_metadata;` and `DELETE FROM moz_places_metadata_search_queries;`
    7. `DELETE FROM moz_places WHERE id IN (SELECT id FROM cc_gone);`
    8. `UPDATE moz_places SET visit_count = 0, last_visit_date = NULL;` and, if the column `recalc_frecency` exists, in the same statement `recalc_frecency = CASE WHEN frecency <> 0 THEN 1 ELSE 0 END` (likewise `recalc_alt_frecency` if it exists).
    9. `DELETE FROM moz_origins WHERE id NOT IN (SELECT origin_id FROM moz_places WHERE origin_id IS NOT NULL);`
    10. `DROP TABLE cc_gone;`
  - `favicons.sqlite` is not opened (B-02 b).
- **B-43** Download history (review first), when ticked without B-42. Same file and structure check. Downloads are stored as two page annotations (names in statement 4 above) and as visits of type 7. (from source FS-16) [FX-DOWNLOADS-SRC] [FX-PLACES-SRC] Statements:
  1. `CREATE TEMP TABLE cc_dl AS SELECT DISTINCT place_id FROM moz_historyvisits WHERE visit_type = 7;`
  2. Statement 4 of B-42.
  3. `DELETE FROM moz_historyvisits WHERE visit_type = 7;`
  4. `UPDATE moz_places SET last_visit_date = (SELECT MAX(visit_date) FROM moz_historyvisits WHERE place_id = moz_places.id) WHERE id IN (SELECT place_id FROM cc_dl);`
  5. `DROP TABLE cc_dl;`
  Visits of type 7 are not included in `visit_count`, so the count is not changed. Downloaded files are not touched.
- **B-44** Because B-42 and B-43 edit a database that also holds bookmarks, both rows carry the note "Edits the Firefox history database directly. Bookmarks are kept." and both are covered by OQ-6 (must be verified on copies of real profiles before release).

### 4.4 Results

- **B-45** Per row the result is one of: `cleaned` (with rows or bytes removed), `cleaned, not compacted`, `skipped: in use`, `skipped: unknown format`, `failed: check`, `failed: <error>`.

### 4.5 Sites to keep

- **B-50** The keep list is a list of host names (for example `example.com`), stored in settings. A cookie host is kept if, after removing one leading dot and lower-casing, it equals a list entry or ends with `.` followed by a list entry. (own choice OC-50: simple suffix rule; no public-suffix data is bundled.)
- **B-51** The dialog shows two panes: "Sites with cookies" (hosts found in all detected profiles, with cookie counts, read under B-07) and "Sites to keep". The user moves entries between them or types a host. Entries are validated: letters, digits, hyphens and dots only, at least one dot, no scheme, no path (own choice OC-51).
- **B-52** The list is empty after installation. No preset list is shipped. (own choice OC-52: avoids copying anyone's list and avoids silently keeping cookies.)

## 5. Broken registry entries

**What the user sees.** A page that opens with a notice (5.1) and a "Scan" button. Results are grouped by category (R-10..R-14). Each row shows the key, the value name, the stored data and the reason in plain words, for example "Points to C:\Tools\old.exe, which does not exist". Nothing is ticked after a scan (own choice OC-53: the user must choose every entry or group on purpose). "Remove selected" opens a confirmation dialog that repeats the notice, names the backup that will be written, and offers a check box "Create a Windows restore point first" (only when elevated; unticked by default). After removal the page shows what was removed and a button "Open undo centre".

### 5.1 What the app tells the user

- **R-01** The notice, shown on the page and again in the confirmation dialog, in the app's own words: "Windows does not need registry cleaning to work well, and Microsoft does not support the use of registry cleaners. Removing a wrong entry can stop a program from working, and such damage is not always repairable. CleanCraft only lists entries that point to a file that no longer exists on a fixed drive of this PC, removes nothing you have not ticked, and writes a backup first that you can restore in the undo centre." [MS-REGCLEAN-POLICY]
- **R-02** The app makes no claim that removing entries speeds up the PC or frees noticeable space. (own choice OC-54.)

### 5.2 General rules

- **R-03** Only the categories R-10..R-14 exist. Each is a key whose meaning Microsoft documents. COM registrations (`CLSID`, `Interface`, `TypeLib`), services, drivers, fonts (see OQ-2), machine-wide file associations, `RunOnce` keys and everything under `HKLM\SYSTEM` are never scanned. (own choice OC-55.)
- **R-04** An entry is offered only if rule T-01..T-05 (with X-01..X-04 for command lines) gives `missing`. `unknown` never leads to an entry. This excludes network paths, removable and absent drives, unexpanded environment references and unreadable locations.
- **R-05** Values are read only if their type is `REG_SZ` or `REG_EXPAND_SZ` (R-12: `REG_DWORD` data is ignored, only the value name is used). A string may lack its terminating null; the reader must cope [MS-REGTYPES]. Empty strings are ignored.
- **R-06** Registry views. `HKLM\SOFTWARE` exists in a 64-bit and a 32-bit view; a key is opened in a chosen view with `KEY_WOW64_64KEY` or `KEY_WOW64_32KEY`. Literal `Wow6432Node` paths are not used, because Microsoft reserves that name. `App Paths` and `HKCU\Software` are shared between the views; the other keys below are scanned in both views, and identical results are merged. Entries from the 32-bit view carry the flag used by rule T-05. [MS-WOW64REG]
- **R-07** Entries under `HKEY_LOCAL_MACHINE` can be removed only when elevated (G-07). Entries under `HKEY_CURRENT_USER` never need elevation.
- **R-08** Removal order for one run (own choice OC-94: backup first, and no removal without a verified backup): (1) write the backup (R-20) and read it back; if that fails, remove nothing; (2) optional restore point (R-25); (3) for each ticked entry, re-read it and compare with the scan; if it changed, skip it; re-run the test of R-04; (4) delete; (5) record the result in the backup file.
- **R-09** Deleting: a value with `RegDeleteValueW`; a key with `RegDeleteTreeW` on the key followed by `RegDeleteKeyExW` with the view flag (`RegDeleteKeyExW` alone cannot delete a key that has sub-keys) [MS-REGDELETE]. Handles are opened with only the rights needed: `KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS` for scanning; `KEY_SET_VALUE` to delete a value; `DELETE` plus the scanning rights to delete a key [MS-REGRIGHTS].

### 5.3 Categories

- **R-10 Application paths.** Keys: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\<file.exe>` and `HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\<file.exe>`. Documented meaning: the default value "is the fully qualified path to the application"; Windows uses it to find the program when it is started by name [MS-APPREG].
  - Broken test: the sub-key has a default value and its path is `missing`.
  - Never flagged: sub-keys without a default value; sub-keys that have a `DropTarget` value (own choice OC-95: the documented `DropTarget` value names a handler object, so such an entry may work without a path).
  - Fix: delete the sub-key.
- **R-11 Programs started at sign-in.** Keys: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` (both views). Documented meaning: each value is "description-string=commandline" and the command runs every time the user logs on [MS-RUNKEYS].
  - Broken test: the executable of the command line (X-01..X-04) is `missing`.
  - Never flagged: `RunOnce` keys (Windows deletes their values itself); host programs (X-03).
  - Fix: delete the value.
- **R-12 Shared file counters.** Key: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs` (both views). Documented meaning: one value per shared file; the value name is the file's full path and the `REG_DWORD` data is the number of installed products that use it; installers increment and decrement it and remove the value at zero [MS-SHAREDDLL-ODBC] [MS-SHAREDDLL-MSI].
  - Broken test: the value name is a path that is `missing` (rule T-05 applies to the 32-bit view).
  - Never flagged: value names that are not a drive-letter path.
  - Fix: delete the value.
- **R-13 Uninstall entries.** Key: `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\<sub-key>` (both views). Documented meaning: the data behind the Windows list of installed programs; documented values include `DisplayName`, `InstallLocation` and `UninstallString` [MS-UNINSTALLKEY].
  - Broken test (own choice OC-96: two independent signs must agree before an installed-program entry is called broken), all of: (a) `DisplayName` is present; (b) `UninstallString` is present and its executable is `missing`; (c) `InstallLocation` is absent, empty, or `missing` — if it is `exists` or `unknown` the entry is not flagged.
  - Never flagged: sub-keys whose name is a product code in braces (`{…}`), because Windows Installer owns those entries [MS-UNINSTALLKEY]; entries without `UninstallString`.
  - Fix: delete the sub-key. The row text warns: "The program will disappear from the list of installed programs."
- **R-14 File associations of the current user.** Keys under `HKCU\Software\Classes` only. Documented meaning: the default value of an extension key (`.ext`) names the program identifier it is linked to; `Applications\<file.exe>\shell\<verb>\command` holds the command line that opens a file with that program; `HKEY_CLASSES_ROOT` is the merged view of the per-user and the machine keys, where the per-user key wins [MS-FILETYPES] [MS-APPREG] [MS-HKCR].
  - Broken test A: an extension key `HKCU\Software\Classes\.ext` whose default value names a program identifier for which opening `HKEY_CLASSES_ROOT\<identifier>` fails with "not found". Fix: delete only the default value of the extension key; the key and its other values and sub-keys (for example `OpenWithProgids`) stay.
  - Broken test B: a key `HKCU\Software\Classes\Applications\<file.exe>` that has at least one `shell\<verb>\command` default value, where the executable of every such command is `missing`. Fix: delete the `Applications\<file.exe>` sub-key.
  - Never flagged: anything under `HKLM\SOFTWARE\Classes`; program identifier keys themselves; verbs that have no `command` default value.
  - After a fix in this category call `SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, NULL, NULL)`, the documented notice that "a file type association has changed" [MS-SHCHANGENOTIFY].

### 5.4 Backup and restore

- **R-20** Backup set: a folder `undo\registry\<id>\` in the data folder (section 12), where `<id>` is the UTC time `YYYYMMDD-HHMMSS` plus four random hex digits. It contains `backup.json` and, for deleted keys in the default view, `keys\<n>.reg`. (own choice OC-56: own format, so that restore does not depend on the .reg text syntax; see OQ-7.)
- **R-21** `backup.json` (UTF-8):
  ```json
  { "format": "cleancraft-registry-backup", "version": 1,
    "id": "20261227-101500-3fa2", "created_utc": "2026-12-27T10:15:00Z",
    "account": "PC\\name", "elevated": true,
    "entries": [
      { "n": 1, "rule": "R-10", "action": "delete_key", "hive": "HKLM", "view": 64,
        "path": "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\old.exe",
        "reg_file": "keys/1.reg",
        "tree": { "values": [ { "name": "", "type": 1, "data_hex": "43003a00…" } ],
                  "subkeys": [ { "name": "sub", "values": [], "subkeys": [] } ] },
        "result": "removed", "restored": false },
      { "n": 2, "rule": "R-11", "action": "delete_value", "hive": "HKCU", "view": 64,
        "path": "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "value": { "name": "Old tool", "type": 1, "data_hex": "…" },
        "result": "removed", "restored": false } ] }
  ```
  `type` is the numeric type exactly as returned by `RegQueryValueExW` and `data_hex` the raw bytes; both are written back unchanged, so no type needs interpreting. `name` `""` is the default value. `view` is 64 or 32.
- **R-22** For every deleted key in the 64-bit or shared view CleanCraft also runs `FOLDERID_System\reg.exe export "<HIVE\path>" "<file>.reg" /y` before deleting; exit code 0 means success [MS-REGCMD]. This gives the user a file they can import with Windows' own `reg import` even without CleanCraft. If the export fails, the JSON backup alone is used and the row notes it. Not done for 32-bit-view keys (the documented syntax has no view switch for export) or for single values.
- **R-23** Restore (from the undo centre), per entry: a deleted value is written back with `RegSetValueExW` if the key exists (the key is created if missing) and no value of that name exists now. A deleted key is recreated with `RegCreateKeyExW` and all values and sub-keys from `tree`, if the key does not exist now. If the value or key exists now, the entry is skipped and reported as "exists again — not overwritten". (own choice OC-57: never overwrite something a program has written since.) Restoring `HKLM` entries needs elevation.
- **R-24** Limits, stated in the undo centre: access-control lists of a deleted key are not saved; a restored key inherits its parent's. (own choice OC-58.)
- **R-25** Optional restore point: `SRSetRestorePointW` with `dwEventType = BEGIN_SYSTEM_CHANGE (100)`, `dwRestorePtType = MODIFY_SETTINGS (12)` and description "CleanCraft registry clean-up", then after the run `END_SYSTEM_CHANGE (101)`. The call fails if System Restore is disabled, and Windows 8 and later skip the creation if a restore point was made in the last 24 hours (unless `SystemRestorePointCreationFrequency` says otherwise) [MS-SRSETRESTOREPOINT]. A failure or skip is shown ("No restore point was created: <reason>") and the user may continue or cancel. (own choice OC-59: off by default because each call snapshots the whole registry and is slow.)

## 6. Broken shortcuts

**What the user sees.** A page with a "Scan" button. Results list each broken shortcut with its name, folder and the missing target. Nothing is ticked after a scan (own choice OC-60). "Remove selected" asks for confirmation ("The shortcuts are moved to CleanCraft's undo store and can be put back from the undo centre") and then shows what was moved.

- **S-01** Folders searched, recursively, with rules G-11..G-13 and a depth limit of 8 (own choice OC-61): `FOLDERID_Desktop`, `FOLDERID_PublicDesktop`, `FOLDERID_StartMenu`, `FOLDERID_CommonStartMenu`, `FOLDERID_QuickLaunch`, `FOLDERID_SendTo` [MS-KNOWNFOLDER]. The start-menu folders include the Programs and Startup folders.
- **S-02** Excluded sub-trees: `FOLDERID_UserPinned` and `FOLDERID_ImplicitAppShortcuts` (taskbar and start pins) and `FOLDERID_Recent` [MS-KNOWNFOLDER]. (own choice OC-62: Windows keeps its own records about pins and recent items; removing files there by hand can leave them inconsistent.)
- **S-03** Only files with the extension `.lnk` (any case) are examined.
- **S-04** Reading a shortcut: create the object with `CoCreateInstance(CLSID_ShellLink)`, get `IPersistFile`, call `Load(path, STGM_READ)`. `IShellLinkW::Resolve` is never called. (own choice OC-63: Resolve searches for moved targets, may show a dialog and may rewrite the shortcut; a scan must not change files.) [MS-SHELLLINKS] [MS-ISL-RESOLVE]
- **S-05** Skip (not broken) when any of these holds:
  - `IShellLinkDataList::GetFlags` has `SLDF_HAS_DARWINID` (0x1000): "a special Windows Installer link", whose target Windows Installer supplies [MS-SLDF] [MS-MSISHORTCUT].
  - `IShellLinkW::GetPath` with `SLGP_RAWPATH` returns `S_FALSE` or an empty string: the target is not a file-system path (for example a settings page or a store app) [MS-ISL-GETPATH].
  - The shortcut file cannot be loaded.
- **S-06** Broken test: let `raw` be the result of `GetPath(SLGP_RAWPATH)` (it "might not exist and may include environment variables") and `plain` the result of `GetPath(0)`. The shortcut is broken if rule T-01..T-04 gives `missing` for `raw` and, when `plain` is non-empty and differs from `raw`, also `missing` for `plain`. Every other combination is not broken. [MS-ISL-GETPATH]
- **S-07** The arguments, working directory and icon of a shortcut are not tested. (own choice OC-97: only a missing target makes a shortcut useless; a missing icon or start folder does not.)
- **S-08** Removal moves the `.lnk` file into the backup set `undo\shortcuts\<id>\files\<n>.lnk` with `MoveFileExW` (flag `MOVEFILE_COPY_ALLOWED`, because the store may be on another volume) [MS-MOVEFILEEX] and records it in `manifest.json`:
  ```json
  { "format": "cleancraft-shortcut-backup", "version": 1, "id": "…", "created_utc": "…",
    "entries": [ { "n": 1, "original_path": "C:\\Users\\name\\Desktop\\Old tool.lnk",
                   "target": "C:\\Tools\\old.exe", "stored_as": "files/1.lnk",
                   "result": "moved", "restored": false } ] }
  ```
  The manifest entry is written before the move and updated after it. A shortcut in an all-users folder needs elevation; without it the row is greyed out (G-07). (own choice OC-64: undo by keeping the original file.)
- **S-09** Restore moves the file back to `original_path`. If the folder no longer exists it is created. If a file of that name exists now, the shortcut is restored as `<name> (restored).lnk`. (own choice OC-65.)

## 7. Programs

**What the user sees.** A searchable, sortable table: name, publisher, version, install date, size (where known). One action per row: "Uninstall…". A note under the table: "CleanCraft starts the program's own uninstaller. It does not remove programs itself and does not search for leftovers."

- **P-01** Source of the list: the sub-keys of `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall`, read in the 64-bit and the 32-bit view (R-06), plus Windows Installer products installed for the current user, enumerated with `MsiEnumProductsExW` and described with `MsiGetProductInfoExW` [MS-UNINSTALLKEY] [MS-INSTCTX] [MS-WOW64REG] [MS-MSIPRODINFO]. Call `MsiEnumProductsExW` with product code NULL (all products), user SID NULL (current user) and the contexts `MSIINSTALLCONTEXT_USERMANAGED | MSIINSTALLCONTEXT_USERUNMANAGED`, raising the index until it returns `ERROR_NO_MORE_ITEMS`. For each product read `INSTALLPROPERTY_INSTALLEDPRODUCTNAME`, `INSTALLPROPERTY_VERSIONSTRING`, `INSTALLPROPERTY_PUBLISHER`, `INSTALLPROPERTY_INSTALLDATE` and `INSTALLPROPERTY_INSTALLLOCATION` with the same SID and the context the enumeration reported. Per-machine products are not enumerated this way, because they already appear under the `HKLM` key. Per-user programs that are not Windows Installer products are not listed in this version (OQ-1).
- **P-02** Columns come from the documented values `DisplayName`, `Publisher`, `DisplayVersion`, `InstallDate`, `EstimatedSize` (kilobytes) [MS-UNINSTALLKEY] [MS-ARP]. Entries with the same `DisplayName` and `DisplayVersion` from both views are shown once.
- **P-03** Not shown: entries without a `DisplayName`. (own choice OC-66: such entries have no name to show.) Microsoft documents that an installer property can hide a product from the Windows list, but not the registry value that records it; no entry is hidden on that basis in this version (OQ-1).
- **P-04** "Uninstall…" is disabled, with a tooltip, when: the entry has the value `NoRemove` set to 1 (written when the product's author disables removal) [MS-ARPNOREMOVE]; or it has neither an `UninstallString` nor a Windows Installer product code.
- **P-05** Starting the uninstaller, after a confirmation dialog ("Start the uninstaller of <name>?"):
  - Windows Installer product (the sub-key name is a product code that `MsiEnumProductsExW` also reports): run `FOLDERID_System\msiexec.exe /x {ProductCode}` with no quiet switch, so the product's own dialogs appear [MS-MSIEXEC].
  - Otherwise: take `UninstallString`, find its executable with X-01/X-02 (X-03 does not apply here); if the executable is `missing`, show "The uninstaller no longer exists" and do nothing; if the string was unquoted, put quotation marks around the executable path found, as Microsoft advises for paths with spaces; start it with `CreateProcessW` with `lpApplicationName = NULL` [MS-CREATEPROCESS]. If that fails because elevation is required, start the same executable and arguments with `ShellExecuteExW`, verb `runas` [MS-SHELLEXECUTEEX].
- **P-06** CleanCraft never adds silent or forced switches, never deletes the program's files or registry entries, and runs one uninstaller at a time. (own choice OC-67.) While the started process runs, the row shows "uninstaller running"; when it exits, the list is read again.

## 8. Data shredder

**What the user sees.** A page where files and folders are added by a picker or by drag and drop. The list shows path, size and, per item, any warning from 8.3. A drop-down selects the method (8.1). A permanent information box summarises 8.4 in three sentences. "Shred" opens a confirmation dialog that states the number of files, the total size, the method, every warning, and "This cannot be undone. There is no backup."; the button is enabled only after a check box "I understand" is ticked (own choice OC-68). Progress shows file, pass number and bytes. The result list shows per file `shredded`, `refused: <reason>` or `failed: <error>`.

### 8.1 Methods

| Id | UI name | Passes | Source |
|---|---|---|---|
| M-1 | One pass, zeros (default) | 1 × `0x00` | NIST-88R1: the clear pattern "should be at least a single write pass with a fixed data value, such as all zeros"; NIST-88R2 §3.1.1: overwriting replaces target data with non-sensitive data |
| M-2 | One pass, random data | 1 × random | GUTMANN96 epilogue: "a few passes of random scrubbing is the best you can do"; NIST-88R1 names a pseudorandom pattern as an alternative single pass |
| M-3 | Three passes, random data | 3 × random | Same statements; the count of three is OC-69 (a small number in the sense of "a few") |
| M-4 | 35 passes, Gutmann 1996 pattern table | see below | GUTMANN96 |

- **M-10** Default is M-1. (own choice OC-70: both NIST revisions describe one overwrite as what hinders recovery; more passes cost time and, on flash, wear.)
- **M-11** M-4 pass table, exactly as published [GUTMANN96]. Passes 1–4: random. Passes 5–31, each a repeating byte pattern: 5 `55`; 6 `AA`; 7 `92 49 24`; 8 `49 24 92`; 9 `24 92 49`; 10 `00`; 11 `11`; 12 `22`; 13 `33`; 14 `44`; 15 `55`; 16 `66`; 17 `77`; 18 `88`; 19 `99`; 20 `AA`; 21 `BB`; 22 `CC`; 23 `DD`; 24 `EE`; 25 `FF`; 26 `92 49 24`; 27 `49 24 92`; 28 `24 92 49`; 29 `6D B6 DB`; 30 `B6 DB 6D`; 31 `DB 6D B6`. Passes 32–35: random. The paper says the deterministic passes "are permuted before the write is performed" using a cryptographically strong generator: CleanCraft shuffles passes 5–31 per file (Fisher–Yates with numbers from M-13). Three-byte patterns repeat from the first byte of the file.
- **M-12** The method list shows under M-4: "The author of this method wrote that modern drives never need all 35 passes." [GUTMANN96]
- **M-13** Random data: every write buffer is filled afresh by `BCryptGenRandom` with a NULL algorithm handle and the flag `BCRYPT_USE_SYSTEM_PREFERRED_RNG` (0x2) [MS-BCRYPT]. (own choice OC-71: the system generator is used for all random bytes, so no generator of our own has to be trusted; one random block is never repeated across a file.)
- **M-14** No method carries the name of a government department or standard number. In particular there is no "DoD" method: the pattern commonly sold under that name could not be found in a primary public source, and NIST notes that the overwriting specifications were removed from that manual in 2006 [NIST-88R2].

### 8.2 Procedure per file

- **M-20** Open with `CreateFileW`, access `GENERIC_READ | GENERIC_WRITE | DELETE`, share mode 0, `OPEN_EXISTING`, flags `FILE_FLAG_WRITE_THROUGH | FILE_FLAG_OPEN_REPARSE_POINT`. `ERROR_SHARING_VIOLATION`: `refused: in use` [MS-CREATEFILE].
- **M-21** Apply the refusals of 8.3 using `GetFileInformationByHandle`.
- **M-22** Enumerate the file's data streams with `FindFirstStreamW`/`FindNextStreamW`; each named stream is overwritten like the main stream by opening `path:streamname` [MS-STREAMS].
- **M-23** For each pass: seek to 0, write the pattern over the full current length in 1 MiB buffers (own choice OC-72), then `FlushFileBuffers` (Windows directs its use to make sure data and metadata reach the disk) [MS-CREATEFILE]. The length is not changed during the passes.
- **M-24** Verification after the last pass: read the stream back and compare with what was written (for random data compare a SHA-256 computed while writing). A mismatch gives `failed: verification` and the file is left in place, overwritten but not deleted. NIST requires verification for overwrite techniques [NIST-88R1]. (own choice OC-73 for the mechanism.)
- **M-25** Then, on the same handle: rename the file to a random name of the same length in the same folder (`SetFileInformationByHandle`, `FileRenameInfo`), set its length to zero (`FileEndOfFileInfo`), and mark it for deletion (`FileDispositionInfo`), then close the handle [MS-SETFILEINFO]. (own choice OC-74: one rename, to replace the visible name in the folder; see 8.4 for what this does not achieve.)
- **M-26** Folders: files are shredded depth-first under rules G-11..G-13; then empty folders are removed with `RemoveDirectoryW`. Reparse points inside are neither followed nor shredded and are reported as `refused: link`.

### 8.3 Refusals and warnings

- **M-30** Refused (file untouched):
  - A reparse point or symbolic link (`FILE_ATTRIBUTE_REPARSE_POINT`) [MS-FILEATTR].
  - A file with more than one hard link (`nNumberOfLinks` > 1): other names would still lead to the overwritten data [MS-HARDLINKS]. (own choice OC-75.)
  - A file whose drive type is not `DRIVE_FIXED` or `DRIVE_REMOVABLE` (network, optical, unknown) [MS-GETDRIVETYPE]. (own choice OC-76.)
  - Anything inside `FOLDERID_Windows`, `FOLDERID_ProgramFiles`, `FOLDERID_ProgramFilesX86`, CleanCraft's own data folder and program folder; a drive root; a known-folder root such as the profile, Desktop or Documents folder itself (their contents can be shredded, the folder as a whole cannot). (own choice OC-77.)
  - Cloud placeholders (G-13).
  - A volume flagged `FILE_READ_ONLY_VOLUME` [MS-GETVOLINFO].
- **M-31** Warned, allowed after the user confirms the warning in the dialog:
  - The file has `FILE_ATTRIBUTE_COMPRESSED` (0x800) or `FILE_ATTRIBUTE_SPARSE_FILE` (0x200): "Windows stores this file in a special way; overwriting may not reach the old data." For such files M-1 is replaced by M-2, because a sparse file gets no disk space for regions of zeros [MS-SPARSE] [MS-FILEATTR]. (own choice OC-78; whether writes to compressed files happen in place is OQ-8.)
  - The volume reports `FILE_SUPPORTS_BLOCK_REFCOUNTING` (0x08000000) or `FILE_SUPPORTS_INTEGRITY_STREAMS` (0x04000000): "This drive's file system may write new data to a new place instead of over the old data." With integrity streams "all write operations become allocate-on-write operations", and shared (cloned) regions are reallocated on write [MS-REFS-INTEGRITY] [MS-REFS-CLONE] [MS-GETVOLINFO].
  - The drive reports no seek penalty (`IOCTL_STORAGE_QUERY_PROPERTY`, `StorageDeviceSeekPenaltyProperty`, `IncursSeekPenalty` = FALSE) or the drive type is removable: "This looks like flash storage (SSD or USB stick). Overwriting a file there does not reliably remove the old data. One pass is enough; more passes only wear the drive." The method drop-down then marks M-3 and M-4 "not useful on this drive" but does not disable them. Treating "no seek penalty" as flash is OC-79. [MS-SEEKPENALTY] [WEI11] [NIST-88R2]

### 8.4 Honest limits (shown in the information box and in Help)

- **M-40** On flash storage: a peer-reviewed study found that "none of the existing hard drive-oriented techniques for individual file sanitization are effective on SSDs" [WEI11]. NIST explains that devices with spare cells and wear levelling make it "infeasible for a user to sanitize all previous data" through normal writes, and that multi-pass practices "should be avoided" there [NIST-88R2]. The paper behind M-4 covers magnetic media only [GUTMANN96].
- **M-41** On any drive, earlier copies of the data can remain where the shredder cannot reach: in volume shadow copies and restore points, which keep the old content of every changed block [MS-VSS]; in blocks the drive has remapped [GUTMANN96]; in backups, cloud copies and temporary copies made by programs.
- **M-42** The file's name and the fact that it existed can remain in the file system's change journal, which records "the name of the file" with each change, and in freed file-table entries [MS-USN] [MS-MFT]. NTFS can keep a file's content inside its file-table entry [MS-MFT]; whether an in-place overwrite always reaches it is not documented (OQ-8).
- **M-43** What the feature is for: making ordinary undelete tools fail on a hard disk. For sensitive data on SSDs the reliable measures are full-drive encryption from the start or the drive's built-in sanitize command; both are outside CleanCraft [NIST-88R2] [WEI11].
- **M-44** Free-space wiping is not offered (section 13). Windows has its own command for it (`cipher /w`) [MS-CIPHER].

## 9. Undo centre

**What the user sees.** A list of backup sets, newest first: date, kind ("registry" or "shortcuts"), number of entries, state ("complete", "partly restored", "restored"). Selecting a set shows its entries. Actions: "Restore all", "Restore selected", "Delete backup" (with confirmation), "Open folder".

- **U-01** Backup sets are the folders described in R-20 and S-08. The list is built by reading every `backup.json` and `manifest.json` under `undo\`. A file that cannot be parsed is listed as "damaged" and can only be opened in the folder view.
- **U-02** Restore follows R-23 and S-09, entry by entry; each entry's `restored` flag and a `restore_result` text are written back to the file after each entry.
- **U-03** Backup sets are kept until the user deletes them. A setting can delete sets older than a chosen number of days; it is off by default. (own choice OC-80: an undo that expires unasked is not an undo.)
- **U-04** Only registry and shortcut removals can be undone. Disk clean-up, browser clean-up and shredding cannot, and every confirmation dialog for those says so.

## 10. Statistics

**What the user sees.** Totals (space freed, items removed) for all time and the last 30 days; a bar chart of space freed per month for the last 12 months; a table per feature. A button "Reset statistics" (with confirmation).

- **ST-01** After every cleaning run one record is appended to `stats.json`: time (UTC), kind (`quick`, `disk`, `browser`, `registry`, `shortcuts`, `worktrees`, `shredder`, `automatic`), bytes freed, items removed, items skipped, and the same three numbers per category id.
- **ST-02** No file names, paths, site names or registry data are stored in statistics. (own choice OC-81: statistics must not become a record of what the user had.)
- **ST-03** At most 5,000 records are kept; older ones are merged into one record per month. (own choice OC-82.)
- **ST-04** Shredded bytes count as freed; restored registry or shortcut entries do not change statistics.

## 11. Settings and automatic clean-up

| Setting | Values | Default | Note |
|---|---|---|---|
| Language | English, German | system language, else English | OC-83 |
| Theme | system, light, dark | system | OC-83 |
| Age limit for temporary files (D-01, D-02) | 1, 3, 7, 14, 30 days | 7 | OC-21 |
| Age limit for error reports and logs (D-03, D-04, D-07) | 7, 30, 90 days | 30 | OC-22, OC-24 |
| Age limit for dumps (D-05, D-06) | 1, 7, 30 days | 7 | OC-23 |
| Age limit for worktrees (W-04) | 3, 7, 14, 30, 90 days | 14 | OC-99 |
| Default shredder method | M-1..M-4 | M-1 | OC-70 |
| Sites to keep | list of hosts | empty | B-50..B-52 |
| Extra browser folders | list of folders | empty | B-08 |
| Delete undo backups older than | never, 30, 90, 365 days | never | OC-80 |
| Automatic clean-up | off, on | off | A-01 |
| Automatic clean-up interval | 1, 7, 14, 30 days | 7 | OC-84 |

- **A-01** Automatic clean-up is off by default. Turning it on shows: "Each time you open CleanCraft, and at least <interval> have passed since the last automatic clean-up, the safe categories are scanned and cleaned without asking." (own choice OC-85.)
- **A-02** It runs only when the program is opened by the user. There is no service, no scheduled task, no autostart entry and no tray process. (Fixed product decision.)
- **A-03** When due, it performs exactly quick clean (Q-01) with the current settings, in the background, after the main window is shown. Running browsers are skipped. It never asks for elevation.
- **A-04** "Due" means: now − `last_automatic_run_utc` ≥ interval. The time is stored when a run finishes, including a run that removed nothing. If the clock is earlier than the stored time, the run is due.
- **A-05** While it runs, a banner shows "Automatic clean-up running…" with "Stop". Afterwards the banner shows the result ("Freed 310 MB") and a link to the details. The run is recorded in statistics as `automatic`.
- **A-06** "Reset settings" restores the table's defaults; it does not delete statistics or undo backups.

## 12. Data kept by CleanCraft

- **F-01** Data folder: `FOLDERID_LocalAppData\CleanCraft\`. (own choice OC-86: per user, not roaming, removed with the profile.) Nothing is written to the registry, the program folder or anywhere else. When elevated with another account, the data folder is that account's.
- **F-02** Files: `settings.json`; `stats.json`; `undo\registry\<id>\…`; `undo\shortcuts\<id>\…`; `logs\cleancraft.log` (one file, rotated at 1 MiB, one previous file kept — OC-87).
- **F-03** All JSON files are UTF-8, carry `"format"` and `"version"`, and are replaced atomically: write `<name>.tmp`, flush, then `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`. A file with an unknown `version` is not overwritten; the program starts with defaults and says so. (own choice OC-88.)
- **F-04** `settings.json`: `{ "format": "cleancraft-settings", "version": 1, "language": "system", "theme": "system", "age_days": { "temp": 7, "reports_logs": 30, "dumps": 7 }, "shredder_method": "M-1", "keep_sites": [], "extra_browser_folders": [], "undo_retention_days": null, "automatic": { "enabled": false, "interval_days": 7, "last_run_utc": null } }`
- **F-05** `stats.json`: `{ "format": "cleancraft-stats", "version": 1, "runs": [ { "time_utc": "…", "kind": "quick", "bytes_freed": 0, "items_removed": 0, "items_skipped": 0, "categories": { "D-01": { "bytes": 0, "removed": 0, "skipped": 0 } } } ] }`
- **F-06** The log records times, rule ids, counts, sizes and error codes. It records full paths only for items that failed, so that the user can act on them. It is never sent anywhere. (own choice OC-89.)
- **F-07** Uninstalling CleanCraft leaves the data folder; the program offers "Delete all CleanCraft data" in settings (with a warning that undo backups are lost). (own choice OC-90.)

## 13. Out of scope

- Any network function except the update on request (section 19): telemetry, online lookups, cloud features, a check for updates that the user did not ask for.
- Background operation: services, scheduled tasks, monitoring, autostart.
- Windows component store, previous Windows installations, event logs, restore points, driver packages (D-30..D-32).
- Recent-documents lists, jump lists, clipboard and other activity traces.
- Registry areas outside R-10..R-14; registry defragmentation or compaction; registry "optimisation" of any kind.
- Removing programs' leftover files or registry data after uninstall; forced or silent uninstall; store (packaged) apps.
- Browser data other than cache, cookies, browsing history and download history; browsers other than those in 4.2 and 4.3 unless added by hand (B-08); terminating browsers.
- Free-space wiping, whole-drive erasure, drive sanitize commands, shredding of files on network drives.
- Duplicate finders, large-file finders, start-up managers, driver updaters, memory "boosters", privacy lists and trackers lists.
- Shredder methods named after agencies or standards for which no primary public source gives the pattern (M-14).
- Cleaning other users' profiles.

## 14. Open questions

- **OQ-1 Installed-program list.** (a) No Microsoft reference page was found that names a per-user (`HKEY_CURRENT_USER`) uninstall key; Microsoft only states that per-user installs are listed for the installing user. (b) Microsoft documents that the installer property `ARPSYSTEMCOMPONENT` hides a product, but not the registry value that records it. Until an allowed source is found, per-user non-Installer programs are not listed (P-01) and no entry is hidden as a system component (P-03). Both gaps reduce the usefulness of section 7 and of R-13.- **OQ-2 Fonts.** Microsoft documents the font key `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts` but not the format of its values (file name or full path), and no official page was found for per-user fonts. A "broken font entry" category was therefore left out.
- **OQ-3 Brave and Opera.** No vendor page stating a default profile folder could be read (Brave's help site refused automated access; Opera's help only says to look at its "about" page). They are not in the built-in list; B-08 covers them by hand.
- **OQ-4 More Chromium caches.** The folder name `Code Cache` was confirmed only through a machine summary of a truncated source file; the names of the graphics shader caches could not be confirmed at all. `Code Cache` should be re-checked against the cited file before release; shader caches are not cleaned.
- **OQ-5 Firefox local folder.** That the cache sits in the *local* profile folder under `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\<name>` follows from the code's structure, but the literal folder names and the helper that derives the local folder were not seen verbatim. B-32 and B-40 only act on a folder that exists and looks like the cache, so a wrong assumption results in "nothing found", not in damage.
- **OQ-6 Firefox history edit.** B-42 and B-43 were written from the table and trigger definitions and from a description of Firefox's own clearing routine. They need testing on copies of real profiles (with and without bookmarks, keywords, sync) and a check that Firefox opens the result without repair. Mozilla's help pages could not be fetched, so no official statement on outside edits was read. If testing fails, both rows must be removed from the product.
- **OQ-7 .reg text format.** Microsoft's article on the .reg syntax [MS-REGFILE] could be read only as a search-engine extract (header line, type prefixes, deletion syntax). String escaping and the default-value notation were not seen. For that reason CleanCraft does not write .reg text itself (R-20, R-22).
- **OQ-8 In-place overwrite on NTFS.** No Microsoft page read states whether writes to compressed files, or to small files stored inside the file table, replace the old bytes in place. The shredder warns instead of promising (M-31, M-42).
- **OQ-9 Storage Sense and registry-cleaner policy pages.** Microsoft's support pages for Storage Sense and for its registry-cleaner policy returned no article text to the fetch tool. Storage Sense defaults were taken from the policy reference instead; the registry policy statements in R-01 rest on a search-engine extract of the article and should be re-read by a person.
- **OQ-10 Chromium "Top Sites" and "Visited Links".** Whether Chromium recreates these files when deleted was not confirmed, so B-22 leaves them alone. After a history clean-up the new-tab page may still show most-visited sites until the browser refreshes them.
- **OQ-11 Chromium revision.** Chromium files were read from the main branch on 2026-12-27 (newest commit then: `0d9996202a9b9dbc55188db82137d08d4b677312`) through unpinned URLs. The citations give that commit; a reviewer should confirm the cited constants at exactly that commit.
- **OQ-12 Schema drift.** B-21..B-23 and B-41..B-43 rely on structure checks rather than version limits. Whether to add an upper version limit (Chromium history 70, cookies 24; Firefox places 89 at the revisions read) is a product decision: a limit is safer but stops cleaning after browser updates, and the program has no update channel.
- **OQ-13 Location of Windows PowerShell.** The Microsoft pages read do not state the folder of `powershell.exe`. D-21 needs it. The implementer should look it up below the system directory at run time (file name `powershell.exe`, exactly one match expected) or take the path from an official page not found in this research; if it cannot be located, D-09 shows "not available".

## 15. Register of own choices

Each line: id, where it applies, the choice, and the reason.

- OC-01 (G-01) No network code. Fixed product decision; nothing leaves the PC.
- OC-02 (G-02) Scan and clean are separate steps. Fixed product decision; the user sees everything before it is removed.
- OC-03 (G-04) Header shows account and elevation. An elevated run under another account would otherwise clean the wrong profile unnoticed.
- OC-04 (G-05) Only the current user's profile. Other people's data is not ours to judge.
- OC-05 (G-06) Two ratings, "safe" and "review first". Enough to express "rebuilt by its owner" against "the user may miss it".
- OC-06 (G-10) List of folders that can never be a category root. Protects against mis-set variables and registry values.
- OC-07 (G-12) Reparse points are neither entered nor deleted. They can lead outside the root.
- OC-08 (G-13) Offline and recall-on-access files are skipped. Their data is not on this disk.
- OC-09 (G-14) Age uses creation and last-write time, both; not last access. Last-access updates can be switched off in Windows.
- OC-10 (G-15) Read-only files inside a root are made writable once and retried. Read-only leftovers are common in temp and cache folders.
- OC-11 (G-16) Deletion is permanent. The purpose is to free space; the recycle bin would keep it occupied.
- OC-12 (G-17) No delete-at-restart. No change may happen later, out of the user's sight.
- OC-13 (G-18) Empty, old sub-folders are removed; the root never. Leaves the folder a program expects in place.
- OC-14 (G-19) Each item is checked again right before deletion. The file may have changed since the scan.
- OC-15 (G-20) Fixed result codes, no stop on failure, no later retry. Predictable and reportable behaviour.
- OC-16 (T-03) Only a present, fixed drive can make a target "missing". Other drives may just be unplugged or offline.
- OC-17 (X-03) Commands that start a host program are "unknown". The real target is in arguments that are not interpreted.
- OC-18 (Q-01) Quick clean = D-01, D-03, browser caches. The smallest set that is rebuilt by its owner.
- OC-19 (Q-02) "Clean now" has no second dialog; the button shows the size. The product promises one click, and only safe data is involved.
- OC-20 (3) File lists show the first 1,000 entries. Keeps the screen responsive.
- OC-21 (D-01, D-02) 7 days minimum age for temporary files. Running installers and programs keep working files for days; Windows documents no figure.
- OC-22 (D-03, D-04) 30 days for error reports. Recent reports help when a problem is being investigated.
- OC-23 (D-05, D-06) 7 days for dumps. A fresh dump is usually still wanted.
- OC-24 (D-07) 30 days for logs. Logs are needed to diagnose update failures.
- OC-25 (D-10) Thumbnail files are searched only under the user's local application data. Microsoft names only the file mask.
- OC-26 (D-11) Recycle bin is "review first". It holds files the user deleted on purpose but may still want.
- OC-27 (D-16) Only npm's default cache folder. A relocated cache would require reading tool configuration.
- OC-28 (D-17) NuGet's global-packages folder is never cleaned. Projects stop building until packages are restored.
- OC-29 (D-18) Teams cache is skipped as a whole if any file is in use. The vendor requires the program to be closed first.
- OC-30 (D-13) `?:` is applied to every fixed drive. CleanCraft has no "current drive" as the Windows tool has.
- OC-31 (D-13) Registered folders containing wildcards are ignored. Keeps matching simple and predictable.
- OC-32 (D-13) Flags "remove registration" and "remove parent directory" are not acted on. Registrations and roots are never changed.
- OC-33 (D-13) Registered command lines are never run. Executing third-party commands is outside a cleaner's remit.
- OC-34 (D-13) Registered folders must pass the root guard and may not be system or program folders. A faulty registration must not make them a target.
- OC-35 (D-20) Only the `Download` folder of Windows Update is emptied. The data store holds the update history.
- OC-36 (D-20) 30 seconds wait for a service to stop. Long enough for a normal stop, short enough not to hang.
- OC-37 (D-21) Delivery Optimization is cleared through Windows' own command. The folder is not documented literally and can be relocated.
- OC-38 (D-32) List of locations never offered. Needed by Windows, or user data.
- OC-39 (D-33) No rule matches by extension across a drive. A file's extension says too little about whether it is needed.
- OC-40 (4) Browser cache is "safe"; cookies, history, downloads are "review first". Removing the latter signs users out or removes data they look for.
- OC-41 (B-01) Scope of what is never touched in a browser profile. Fixed product decision, widened to all settings and site storage.
- OC-42 (B-03) A running browser is never cleaned or closed. Closing someone's browser loses work; editing live databases risks damage.
- OC-43 (B-06) Database edits are all-or-nothing with a check before commit. A damaged profile is worse than an uncleaned one.
- OC-44 (4.2) Built-in browsers are only those with a vendor-documented folder. No guessed locations.
- OC-45 (B-08) Further Chromium browsers can be added by choosing their folder. Covers undocumented browsers without guessing.
- OC-46 (B-11) Edge and Vivaldi get the Chromium rules, each guarded by a structure check. Their internal layout is not documented by their vendors.
- OC-47 (B-22) History is cleared table by table, all except `meta` and the download tables. Gives a fresh-profile state whatever the browser version.
- OC-48 (B-31) Fallback profile discovery by folder. Works when the index file is missing.
- OC-49 (B-40) A Firefox cache folder is recognised by name and content. Avoids emptying a folder that only happens to have that name.
- OC-50 (B-50) Keep rule: host equals an entry or ends with "." plus the entry. Simple to explain; needs no bundled domain list.
- OC-51 (B-51) Accepted characters for a kept host. Rejects URLs and typing errors.
- OC-52 (B-52) Keep list is empty at first; no preset. Avoids copying any list and keeping cookies unasked.
- OC-53 (5) No registry entry is pre-selected. Every removal must be a deliberate choice.
- OC-54 (R-02) No claim of speed or space gains. Such claims cannot be supported.
- OC-55 (R-03) Only five registry categories; listed areas never scanned. Limits the feature to keys with a documented meaning and low risk.
- OC-56 (R-20) Own JSON backup format. Restore must not depend on text syntax that could not be fully verified.
- OC-57 (R-23) Restore never overwrites an entry that exists again. Something written since is newer than the backup.
- OC-58 (R-24) Access-control lists are not backed up. Keeps the format simple; the categories use inherited rights in practice.
- OC-59 (R-25) Restore point is optional and off by default. It is slow, needs elevation and may be skipped by Windows.
- OC-60 (6) No shortcut is pre-selected. Same reason as OC-53.
- OC-61 (S-01) Search depth limit 8. Guards against very deep or looping folder trees.
- OC-62 (S-02) Pin and recent-item folders are excluded. Windows keeps its own records of them.
- OC-63 (S-04) The shell's repair function for shortcuts is never called. It can search, prompt and rewrite the file.
- OC-64 (S-08) Removed shortcuts are moved into the undo store. The original file is the best backup.
- OC-65 (S-09) A name clash on restore gets a "(restored)" suffix. Never overwrite a file that exists now.
- OC-66 (P-03) Entries without a display name are not shown. There is nothing to show the user.
- OC-67 (P-06) No silent or forced uninstall, no leftover removal. The program's own uninstaller is the only supported way.
- OC-68 (8) Shredding needs a ticked "I understand" box. It is the one feature with no way back.
- OC-69 (M-3) Three random passes. A small count in the sense of the published "a few passes".
- OC-70 (M-10) One pass of zeros is the default. The published guidance treats one pass as sufficient; more costs time and wear.
- OC-71 (M-13) All random bytes come from the system generator. No generator of our own needs to be trusted.
- OC-72 (M-23) 1 MiB write buffer. A common, efficient size.
- OC-73 (M-24) Verification by read-back and comparison. Simple, and independent of the write path.
- OC-74 (M-25) One rename to a random name before deletion. Removes the visible name from the folder; no claim beyond that.
- OC-75 (M-30) Files with several hard links are refused. The other names would point to destroyed content.
- OC-76 (M-30) Only fixed and removable drives. Overwriting over a network or on optical media gives no assurance.
- OC-77 (M-30) System, program and own folders, and whole known folders, are refused. Protects against catastrophic mistakes.
- OC-78 (M-31) Compressed and sparse files: warning, and random data instead of zeros. Zeros may not be written to disk at all.
- OC-79 (M-31) "No seek penalty" or removable is treated as flash. The closest documented signal; errs towards warning.
- OC-80 (U-03) Backups are kept until the user deletes them. An undo that expires unasked is not an undo.
- OC-81 (ST-02) Statistics hold numbers only. They must not become a record of what the user had.
- OC-82 (ST-03) 5,000 run records, then monthly merging. Bounded file size.
- OC-83 (11) Language and theme follow the system. Least surprise.
- OC-84 (11) Automatic clean-up interval defaults to 7 days. Matches the 7-day age limit of temporary files.
- OC-85 (A-01) Automatic clean-up is off until the user turns it on. Nothing is removed without a choice.
- OC-86 (F-01) Data folder under the user's local application data. Per user, not roaming.
- OC-87 (F-02) One log file, rotated at 1 MiB. Bounded size.
- OC-88 (F-03) Atomic file replacement; unknown versions are not overwritten. Protects settings and backups from partial writes and downgrades.
- OC-89 (F-06) The log holds paths only for failed items. Enough to act on, without recording everything the user had.
- OC-90 (F-07) Data stays after uninstall; a button deletes it. Undo backups must not vanish by accident.
- OC-91 (B-42) Extra guard: pages referenced by a bookmark or keyword are kept even if the counter says otherwise. Bookmarks must survive a wrong counter.
- OC-92 (B-06) No compaction of the Firefox history database. It holds the bookmarks and is changed as little as possible.
- OC-93 (B-42) In Firefox, clearing browsing history also clears download history. Download visits are visits; leaving their annotations would leave half-records.
- OC-94 (R-08) Backup is written and read back before anything is removed. No removal without a verified way back.
- OC-95 (R-10) Application-path entries with a drop-target handler are never flagged. They may work without a file path.
- OC-96 (R-13) An uninstall entry needs two signs (uninstaller and install folder missing). One sign alone is too weak for removing a program's entry.
- OC-97 (S-07) Arguments, start folder and icon of a shortcut are not tested. Only a missing target makes it useless.
- OC-98 (D-21) Windows PowerShell is started only from inside the system directory, never via the search path. A planted program of the same name must not run.

## 16. Register of rules taken from browser source code

No documentation states these facts. Files and revisions are given in `sources.md`. No code was copied.

- FS-01 (B-09) Chromium profile folder names `Default`, `Profile <n>`, `Guest Profile`, `System Profile`; file `Preferences`. Documentation says only that a profile is a sub-directory. [CR-CONST]
- FS-02 (B-10) Chromium lock file `lockfile` in the user data folder and how it is held open. No documentation of the lock. [CR-SINGLETON]
- FS-03 (B-20) Cache folder name `Cache`. Documentation gives the cache location, not the folder name. [CR-CONST]
- FS-04 (B-20) Folder name `Code Cache`. Not documented; read through a summary only (OQ-4). [CR-CODECACHE]
- FS-05 (B-20) Folder name `Media Cache`. Not documented. [CR-CONST]
- FS-06 (B-21) Cookie database `Cookies` in the `Network` sub-folder, formerly in the profile root. Not documented. [CR-CONST] [CR-NETCTX]
- FS-07 (B-21) Table `cookies`, column `host_key` (plain text); table `meta` with `key`/`value`. No schema documentation exists. [CR-COOKIESTORE] [CR-META]
- FS-08 (B-22) History database file name `History`. Not documented. [CR-HISTCONST]
- FS-09 (B-22) Tables of the history database (`urls`, `visits` and the other history-derived tables); bookmarks are not in it. No schema documentation exists. [CR-HISTDB]
- FS-10 (B-23) Download tables `downloads`, `downloads_url_chains`, `downloads_slices`. No schema documentation exists. [CR-HISTDB]
- FS-11 (B-30) Firefox lock file `parent.lock`, held with no sharing. Not documented (help pages unreachable). [FX-LOCK-SRC]
- FS-12 (B-31) Format of `profiles.ini` (sections and keys). Not documented. [FX-PROFILE-SRC]
- FS-13 (B-32) Local profile folder mirrors the roaming one under the local application data folder. Not documented (OQ-5). [FX-PROFILE-SRC] [FX-DIRPROVIDER]
- FS-14 (B-41) Table `moz_cookies`, column `host`; a leading dot marks a domain cookie. No schema documentation exists. [FX-COOKIES-SRC]
- FS-15 (B-42) Tables and columns of `places.sqlite`, the page reference counter, the per-connection triggers, and the steps of Firefox's own history clearing. The documentation describes the database only in outline. [FX-PLACES-SRC] [FX-PLACES-DOC]
- FS-16 (B-43) Downloads are stored as two annotations and as visits of type 7. Not documented. [FX-DOWNLOADS-SRC] [FX-PLACES-SRC]

## 17. Amendments decided by the spec owner for 0.2.0

The sections above are unchanged. For version 0.2.0 the spec owner decided the following differences; where one of them contradicts a rule above, the amendment holds. Each line names the rule, what 0.2.0 does instead, and the reason. Details are in `docs/implementation-notes.md`.

| Rule | What 0.2.0 does | Reason |
|---|---|---|
| G-03, G-04 | There is no "Restart as administrator" and no use of `ShellExecuteExW` with the verb `runas`. The program stays `asInvoker`; the header still shows the account and whether the program runs with standard or administrator rights. Items that need administrator rights stay greyed out (G-07) with a hint that the user can close CleanCraft and start it with "Run as administrator" from Windows. | ArtCraft `standards/processes.md`, rule 3: an app must not elevate itself. That standard wins over this specification. |
| P-05 (elevation) | The fallback "if that fails because elevation is required, start … with `ShellExecuteExW`, verb `runas`" is removed. An uninstaller for which Windows reports that elevation is required is not started; the row says why and points to Windows Settings > Apps > Installed apps. While CleanCraft itself runs with administrator rights it starts no uninstaller except `FOLDERID_System\msiexec.exe`; other rows are disabled with the reason. | `standards/processes.md`, rule 3: only `msiexec.exe` (and programs CleanCraft does not use) may run elevated, and what an elevated process starts is elevated. |
| P-05 (script hosts) | An `UninstallString` whose program is `powershell.exe`, `pwsh.exe`, `cmd.exe`, `wscript.exe`, `cscript.exe`, `mshta.exe`, `rundll32.exe` or `regsvr32.exe` is never started, nor one that carries an encoded command; the row is disabled with the reason and the pointer to Windows Settings. | `standards/processes.md`, rules 1 and 2: no script hosts or proxy loaders, nothing encoded. |
| P-05 (unknown program) | An uninstaller is started only if its executable was found as an existing file on a drive-letter path; if the test of 1.3 gives `unknown`, nothing is started and the row says why. | Starting such a string would let Windows search for a program by name. (Decided earlier; implementation notes, section 7.) |
| R-22 | While CleanCraft runs with administrator rights, `reg.exe export` is not run and no `.reg` file is written; the result notes it. The JSON backup of R-21 is still written and read back before anything is deleted, and restore (R-23) works from it. Without administrator rights R-22 is unchanged. | `standards/processes.md`, rule 3: `reg.exe` started by an elevated process would run elevated. |
| D-09 | The category (Delivery Optimization cache) is not offered. | Its procedure needs PowerShell, which `standards/processes.md`, rule 1, forbids; the engine starts no script host. |
| D-10 | The category (thumbnail cache of File Explorer) is not offered: no row, nothing scanned. | D-10 names `FOLDERID_LocalAppData` as its search root, and G-10 forbids exactly that folder as a root. Resolving the conflict needs a change of this specification with a source. |
| D-13 | A registered clean-up handler is ignored as a whole if any of its folders is the user's profile folder, contains it, or lies inside it but outside `FOLDERID_LocalAppData` and `FOLDERID_RoamingAppData`. | CleanCraft must never offer a folder that can hold the user's own files, not even unticked and rated "review first". |
| B-42, B-43 | Firefox browsing history and download history are not offered; Firefox gets cache (B-40) and cookies (B-41) only, and `places.sqlite` is never opened. | OQ-6 is open: the rules were not verified on copies of real profiles, and the database also holds bookmarks. |
| B-20 (`Code Cache`) | The folder `Code Cache` is not cleaned; B-20 covers `Cache` and `Media Cache` only. | OQ-4 is open: the folder name was confirmed only through a summary of a truncated source file. |

Not amendments, but decisions inside what the rules allow: the reason text of a registry entry with an unquoted command line names the shortest reading that ends like a file name, or the whole command line (X-02 itself is unchanged: such an entry is reported only if no reading exists); the information box of the shredder page holds the three-sentence summary that section 8 asks for, and Help holds 8.4 in full.

## 18. Worktrees of AI coding tools (0.4.0)

Requested by the project owner: remove the Git worktrees that old sessions of AI coding tools left behind, and free their space. A worktree is a second checkout of a repository in its own folder, often with its own packages and build output. Git's terms are those of [GIT-WORKTREE] and [GIT-LAYOUT].

This section is an exception to the rule that CleanCraft never offers a folder inside the user profile and outside the application-data folders (amendment to D-13). It is narrow on purpose: only folders in the tools' own places, only when Git's data shows that nothing would be lost, never ticked by the program.

- **W-01** Places. A tool's place is a folder `worktrees` in: `.claude` at the top of a repository [CLAUDE-WT]; `.codex` in the profile, or the folder named by `CODEX_HOME` [CODEX-WT]; `.windsurf` in the profile [WINDSURF-WT]; `.cursor` in the profile [CURSOR-WT-FORUM]; `.grok` in the profile [CURSOR-WT]. The same folder names are accepted wherever W-02 finds them. Worktrees that lie anywhere else were made by the user and are neither offered nor shown.
- **W-02** Search. The profile, then the fixed drives, up to six levels deep and up to two levels into a repository; without the folders of Windows, installed programs, program data, application data and other accounts, without folders whose name begins with `.` or `$`, without `node_modules`, and without links (G-12). (own choice OC-100.)
- **W-03** Known to its repository. The `.git` file of the worktree names a folder `<repository>/worktrees/<id>` whose files `gitdir` and `commondir` name the worktree and the repository in return [GIT-LAYOUT]. A folder with content that fails this test is shown and cannot be removed. An empty folder in a tool's place can be removed once it is as old as W-04 asks.
- **W-04** Old. Nothing in the folder, nor the worktree's `HEAD` and its log, has changed within the age limit. The index does not count: Git rewrites it when it only reads. (own choice OC-99: 14 days.)
- **W-05** Unchanged. No difference between the last commit, the index and the files, and no new file that Git does not ignore. New files are looked for whatever `status.showUntrackedFiles` says.
- **W-06** Not in use and nothing hidden. Not locked [GIT-WORKTREE]; no merge, rebase, cherry-pick, revert or bisect under way; no file marked "assume unchanged", and none marked "skip worktree" that exists.
- **W-07** Commits are kept. `HEAD` is on a branch, or its commit can be reached from a branch, remote branch, tag or another reference of the repository. The worktree has no references of its own.
- **W-08** Nothing else inside. No submodule, no other repository in the folder, no file whose data is not on this disk (G-13).
- If any of W-03 to W-08 fails, or cannot be read, the worktree is listed under "Stays" with the reason and cannot be ticked.
- **W-09** The page shows folder, repository, tool, date of the last change and size; under "Details" the branch and the ignored files and folders that go with the worktree. Nothing is ticked. The confirmation says that ignored files (`.env`, `node_modules`) are deleted too and that this cannot be undone. Right before a removal every test is made again, and the commit, the branch and the list of ignored files must be those of the scan (G-19).
- **W-10** Removal. The folder is first renamed next to its old place; Windows refuses that while a program works in it, and then nothing has changed. Then the entry `<repository>/worktrees/<id>` is deleted, then the folder. Links in it are removed as links; what they point to stays. If the deletion stops half-way, the rest keeps the name ending in `.cleancraft-removing` and is offered again by the next scan.
- **W-11** Branches, commits and the tools' own data (chats, settings, caches) are never touched. Cancel takes effect between two worktrees. Quick clean and the automatic clean-up never remove worktrees.
- **W-12** No program is started: Git's data is read by a library, and filter drivers and file-system monitors named in the settings of a repository are not run. Files in formats that need such a driver count as unchanged only if their size and time say so.
- **W-13** A repository's files can name other places. Such a path is judged by its text and from the outside in, before Windows is asked about it: it must lie on a fixed drive with no link on the way. A repository that names a server, sets `core.worktree`, names its `core.excludesFile` or `core.attributesFile` other than by a full path from the drive on (Git would expand `~` or `%(prefix)`), or belongs to another account is not opened; its worktrees stay. During a removal every folder above the worktree and above its entry is held open, and the innermost of them holds a temporary file of CleanCraft's own that nobody else can open: an open folder cannot be exchanged, and one that is not empty cannot be turned into a link. So nobody can put a link in the way between the check and the deletion.

Own choices:

- OC-99 (W-04) 14 days without a change; 3, 7, 14, 30 or 90 can be chosen. Long enough for a session that is taken up again after a holiday week.
- OC-100 (W-02) Six levels cover the usual places of projects (`Documents\GitHub\<name>`, `D:\dev\<group>\<name>`) without walking through whole drives.

## 19. Update on request (0.4.0)

Decided by the project owner: a button "Update" in the bar at the top, beside the window buttons, that gets the newest release from the program's own repository and installs it.

- **UP-01** Only the press on "Update" opens a connection. There is no check at the start, in the background or by the automatic clean-up. The button is disabled while another task runs and in demo mode. Pressing it again during the download cancels.
- **UP-02** The newest release is asked of GitHub's interface for programs, `GET /repositories/<number>/releases/latest` on `api.github.com` over HTTPS [GH-RELEASES]. The repository is named by its number, not by its name: a name that is given up can be taken by somebody else, who would then deliver the updates. The release counts if its tag is `v` and three numbers that are greater than the running version.
- **UP-03** The file is `cleancraft-<version>-windows-x64.msi` for an installed copy and `.exe` for a portable one. It is requested by its number [GH-ASSETS]; addresses in the answer are not used. Its size and its SHA-256 sum must be those GitHub states for it (`digest`); without a sum there is no update. A file that does not match is deleted.
- **UP-04** Installed copy (the program runs from `FOLDERID_ProgramFiles\CleanCraft`): `FOLDERID_System\msiexec.exe /i <file> /passive /norestart CLEANCRAFT_RESTART=1` [MS-MSIEXEC], then CleanCraft closes. Windows Installer asks for administrator rights itself if needed. While CleanCraft runs elevated, the file is stored in the program folder, which only administrators can write to, so that no other program can exchange it before it is started elevated; otherwise in the data folder. The property makes the package start the new version at the end.
- **UP-05** Portable copy: the running program file is renamed, the new one takes its name, and a message asks to close and open CleanCraft. No program is started.
- **UP-06** The next start deletes the stored installer or the replaced program file.
- **UP-07** Sent are the address of the request, the word "CleanCraft" as user agent and an `Accept` header; no version, no identifier, no cookies, no sign-in. GitHub sees the internet address, as every server does.
- **UP-08** Windows does the connection (`winhttp.dll`, loaded only then and only from the system directory): TLS 1.2 or newer, its check of the certificate, the proxy of the user, no redirect from HTTPS to HTTP [MS-WINHTTP].

Own choice OC-101 (UP-03): the release files are not signed. The checksum comes from the same place as the file: it finds a damaged or exchanged download, but does not protect against somebody who can publish releases in the repository.
