# CleanCraft — sources for the specification

All sources were accessed on 2026-12-27. Ids are the ones used in `spec.md`.

## How the sources were read (read this first)

- **Direct**: the page or file was fetched and its text read for this work.
- **Summary**: the page was fetched by a helper that returned answers with short quotes; the quotes were used, the rest of the page was not seen.
- **Extract**: the page itself could not be fetched (it returned only navigation, or refused automated access); only the search-engine extract of the page was seen. Rules that rest on such a source are named in the open questions of the specification and should be re-read by a person.
- Microsoft Learn URLs are abbreviated: `L:` stands for `https://learn.microsoft.com/en-us/` and `A:` for `https://learn.microsoft.com/en-us/windows/win32/api/`.
- **Chromium source files** were read on the main branch through `https://chromium.googlesource.com/chromium/src/+/HEAD/<path>`. These URLs are not pinned. The newest commit on that branch at the time of reading was `0d9996202a9b9dbc55188db82137d08d4b677312`; the citations mean the files as of that commit (open question OQ-11). Chromium is published under a BSD-style licence. No code was copied.
- **Firefox source files** were read at the pinned revision `75dd3802a34c6708624dc36b508ed5899d22d790` of `github.com/mozilla-firefox/firefox` through `https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/<path>`. Firefox is published under the MPL 2.0, which is not one of the licences excluded by the clean-room rules. No code was copied; only names and behaviour were taken.
- No source code, rule file or definition file of any cleaner, tune-up or security product was used, and no GPL, LGPL or AGPL code.

## Microsoft: Windows clean-up locations

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| MS-DISKCLEANUP | Creating a Disk Cleanup Handler | Microsoft Learn | L:windows/win32/lwef/disk-cleanup | Direct | D-13: registry key of clean-up handlers, the data-driven cleaner's class id, values Folder, FileList, Flags, LastAccess, CSIDL, CleanupString, Display, Description and the flag bits |
| MS-STORAGECSP | Policy CSP – Storage | Microsoft Learn | L:windows/client-management/mdm/policy-csp-storage | Direct | Storage Sense defaults: deletes unused user temporary files; Downloads not cleaned by default; recycle-bin default (D-01 rating, D-11, D-32) |
| MS-GETTEMPPATH | GetTempPathW function | Microsoft Learn | A:fileapi/nf-fileapi-gettemppathw | Direct | Order TMP, TEMP, USERPROFILE, Windows directory (D-01) |
| MS-GETTEMPPATH2 | GetTempPath2W function | Microsoft Learn | A:fileapi/nf-fileapi-gettemppath2w | Summary | SYSTEM processes use `C:\Windows\SystemTemp` (D-02) |
| MS-ENVVARS | Environment Variables | Microsoft Learn | L:windows/win32/procthread/environment-variables | Summary | Registry key of system environment variables (D-02) |
| MS-WER-STORE | Troubleshooting a Failover Cluster using Windows Error Reporting | Microsoft Learn | L:windows-server/failover-clustering/troubleshooting-using-wer-reports | Summary | Error reports are stored under `%ProgramData%\Microsoft\Windows\WER`; meaning of ReportQueue and ReportArchive (D-03, D-04) |
| MS-WER-DUMPS | Collecting User-Mode Dumps | Microsoft Learn | L:windows/win32/wer/collecting-user-mode-dumps | Direct | LocalDumps key, DumpFolder default `%LOCALAPPDATA%\CrashDumps`, per-application sub-keys (D-05) |
| MS-WER-SETTINGS | WER Settings | Microsoft Learn | L:windows/win32/wer/wer-settings | Direct | Live kernel reports folder and its override value (D-06) |
| MS-MEMDUMP | Overview of memory dump file options for Windows | Microsoft Learn | L:troubleshoot/windows-server/performance/memory-dump-file-options | Direct | CrashControl key, DumpFile and MinidumpDir defaults (D-06) |
| MS-SETUP-LOGS | Windows Setup Log Files and Event Logs | Microsoft Learn | L:windows-hardware/manufacture/desktop/windows-setup-log-files-and-event-logs | Summary | Names `%WINDIR%\Memory.dmp` as a dump location (D-06); setup log folders (examined, not cleaned) |
| MS-VDI | Optimizing Windows configuration for VDI desktops | Microsoft Learn | L:windows-server/remote/remote-desktop-services/remote-desktop-services-vdi-optimize-configuration | Direct | Microsoft's own clean-up script: WER Temp, ReportArchive and ReportQueue contents; file mask `thumbcache*.db` (D-03, D-04, D-07, D-10) |
| MS-CBSLOG | Use the System File Checker tool: analyze the log file | Microsoft Learn | L:troubleshoot/windows-client/installing-updates-features-roles/analyze-sfc-program-log-file-entries | Summary | Servicing log folder `%windir%\Logs\CBS` (D-07) |
| MS-WU-LOGS | Windows Update log files | Microsoft Learn | L:windows/deployment/update/windows-update-logs | Summary | Folders of the Windows Update and update-orchestrator logs (D-07) |
| MS-WU-RESET | Windows Update – additional resources | Microsoft Learn | L:troubleshoot/windows-client/installing-updates-features-roles/additional-resources-for-windows-update | Summary | Procedure: stop the update services, then the `SoftwareDistribution` folders (D-08, D-20) |
| MS-CONTROLSERVICE | ControlService function | Microsoft Learn | A:winsvc/nf-winsvc-controlservice | Summary | Stopping a service, required right, dependent-services error (D-20) |
| MS-DO-REF | Delivery Optimization reference | Microsoft Learn | L:windows/deployment/do/waas-delivery-optimization-reference | Summary | Cache is on the system drive, can be relocated; no literal path (D-09) |
| MS-DO-MON | Monitor Delivery Optimization | Microsoft Learn | L:windows/deployment/do/waas-delivery-optimization-monitor | Summary | Commands `Get-DeliveryOptimizationPerfSnap` and `Delete-DeliveryOptimizationCache` (D-21) |
| MS-POWERSHELL-EXE | about_PowerShell_exe (Windows PowerShell 5.1) | Microsoft Learn | L:powershell/module/microsoft.powershell.core/about/about_powershell_exe?view=powershell-5.1 | Summary | Switches `-NoProfile`, `-NonInteractive`, `-Command`; exit codes (D-21) |
| MS-RECYCLE | SHEmptyRecycleBinW; SHQueryRecycleBinW; SHQUERYRBINFO | Microsoft Learn | A:shellapi/nf-shellapi-shemptyrecyclebinw ; A:shellapi/nf-shellapi-shqueryrecyclebinw ; L:windows/desktop/api/shellapi/ns-shellapi-shqueryrbinfo | Summary | Emptying and measuring the recycle bin per drive, flags (D-11, D-22) |
| MS-WININET-CACHE | FindFirstUrlCacheEntryW; DeleteUrlCacheEntryW | Microsoft Learn | A:wininet/nf-wininet-findfirsturlcacheentryw ; A:wininet/nf-wininet-deleteurlcacheentryw ; L:windows/win32/wininet/deleteurlcacheentry | Summary | Enumerating and deleting legacy internet cache entries; in-use behaviour (D-12, D-23) |
| MS-WINSXS | Clean up the WinSxS folder | Microsoft Learn | L:windows-hardware/manufacture/desktop/clean-up-the-winsxs-folder | Summary | Warning not to delete from the component store (D-30) |
| MS-WINOLD | Delete your previous version of Windows | Microsoft Support | https://support.microsoft.com/en-us/windows/delete-your-previous-version-of-windows-f8b26680-e083-c710-b757-7567d69dbb74 | Summary | Previous installation is removed automatically after ten days; Settings offers removal (D-31) |
| MS-LASTACCESS | fsutil behavior | Microsoft Learn | L:windows-server/administration/windows-commands/fsutil-behavior | Summary | Last-access updates can be disabled (G-14) |
| MS-TEAMS-CACHE | Clear the Teams client cache | Microsoft Learn | L:troubleshoot/microsoftteams/teams-administration/clear-teams-cache | Summary | Teams cache folders, quit first, consequences (D-18) |

## Microsoft: files, folders, processes

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| MS-KNOWNFOLDER | KNOWNFOLDERID | Microsoft Learn | L:windows/win32/shell/knownfolderid | Summary | Known folder ids and default paths used throughout |
| MS-SHGKFP | SHGetKnownFolderPath; KNOWN_FOLDER_FLAG | Microsoft Learn | A:shlobj_core/nf-shlobj_core-shgetknownfolderpath ; A:shlobj_core/ne-shlobj_core-known_folder_flag | Summary | Resolving known folders, freeing the result |
| MS-MAXPATH | Maximum Path Length Limitation | Microsoft Learn | L:windows/win32/fileio/maximum-file-path-limitation | Summary | `\\?\` prefix (G-11) |
| MS-FILEATTR | File Attribute Constants | Microsoft Learn | L:windows/win32/fileio/file-attribute-constants | Summary | Attribute values for reparse point, offline, recall, sparse, compressed (G-12, G-13, M-30, M-31) |
| MS-DELETEFILE | DeleteFileW function | Microsoft Learn | A:fileapi/nf-fileapi-deletefilew | Summary | Read-only and open-file behaviour (G-15) |
| MS-REMOVEDIR | RemoveDirectoryW function | Microsoft Learn | A:fileapi/nf-fileapi-removedirectoryw | Summary | Removing directories and junctions (G-12, G-18) |
| MS-MOVEFILEEX | MoveFileExW function | Microsoft Learn | A:winbase/nf-winbase-movefileexw | Summary | Delay-until-reboot flag (not used, G-17); move flags (S-08, F-03) |
| MS-CREATEFILE | CreateFileW function | Microsoft Learn | A:fileapi/nf-fileapi-createfilew | Summary | Share mode 0, sharing violation, write-through flag, flushing (B-04, B-10, B-30, D-18, M-20, M-23) |
| MS-ERRCODES | System Error Codes (0–499) | Microsoft Learn | L:windows/win32/debug/system-error-codes--0-499- | Summary | Values of file-not-found (2), path-not-found (3), access-denied (5), sharing-violation (32) (T-04, B-10) |
| MS-GETFILEATTR | GetFileAttributesW function | Microsoft Learn | A:fileapi/nf-fileapi-getfileattributesw | Summary | Existence test and failure reporting (T-04) |
| MS-GETLOGICALDRIVES | GetLogicalDrives function | Microsoft Learn | A:fileapi/nf-fileapi-getlogicaldrives | Summary | Bit mask of present drives (T-03) |
| MS-GETDRIVETYPE | GetDriveTypeW function | Microsoft Learn | A:fileapi/nf-fileapi-getdrivetypew | Summary | Drive type values (T-03, M-30) |
| MS-EXPANDENV | ExpandEnvironmentStringsW function | Microsoft Learn | A:processenv/nf-processenv-expandenvironmentstringsw | Summary | Undefined variables stay unexpanded (T-01) |
| MS-PATHISNET | PathIsNetworkPathW; PathIsUNCW | Microsoft Learn | A:shlwapi/nf-shlwapi-pathisnetworkpathw ; A:shlwapi/nf-shlwapi-pathisuncw | Summary | Network path test (T-02) |
| MS-CREATEPROCESS | CreateProcessW function | Microsoft Learn | A:processthreadsapi/nf-processthreadsapi-createprocessw | Summary | How an unquoted command line is resolved; `.exe` appended; advice to quote (X-02, P-05) |
| MS-FSREDIR | File System Redirector | Microsoft Learn | L:windows/win32/winprog64/file-system-redirector | Direct | System32 to SysWOW64 redirection for 32-bit programs (T-05) |
| MS-WOW64DIR | GetSystemWow64DirectoryW function | Microsoft Learn | A:wow64apiset/nf-wow64apiset-getsystemwow64directoryw | Summary | Returns the system directory used by 32-bit programs (T-05) |
| MS-ELEVATION | GetTokenInformation; TOKEN_ELEVATION; TOKEN_INFORMATION_CLASS | Microsoft Learn | A:securitybaseapi/nf-securitybaseapi-gettokeninformation ; A:winnt/ns-winnt-token_elevation ; A:winnt/ne-winnt-token_information_class | Summary | Detecting an elevated token (G-03) |
| MS-SHELLEXECUTEEX | ShellExecuteExW; SHELLEXECUTEINFOW | Microsoft Learn | A:shellapi/nf-shellapi-shellexecuteexw ; A:shellapi/ns-shellapi-shellexecuteinfow | Summary | Verb `runas` (G-03, P-05) |
| MS-RSTMGR | Restart Manager: RmStartSession; RmRegisterResources; RmGetList; RM_PROCESS_INFO | Microsoft Learn | L:windows/win32/rstmgr/about-restart-manager ; A:restartmanager/nf-restartmanager-rmstartsession ; A:restartmanager/nf-restartmanager-rmregisterresources ; A:restartmanager/nf-restartmanager-rmgetlist ; A:restartmanager/ns-restartmanager-rm_process_info | Summary | Finding which process holds a file (B-04) |
| MS-GETVOLINFO | GetVolumeInformationW function | Microsoft Learn | A:fileapi/nf-fileapi-getvolumeinformationw | Direct | Volume flags: read-only, block ref-counting, integrity streams (M-30, M-31) |

## Microsoft: registry and installed programs

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| MS-REGCLEAN-POLICY | Microsoft support policy for the use of registry cleaning utilities | Microsoft Support | https://support.microsoft.com/en-us/topic/microsoft-support-policy-for-the-use-of-registry-cleaning-utilities-0485f4df-9520-3691-2461-7b0fd54e8b3a | **Extract** | Microsoft does not support registry cleaners; damage may not be repairable; back up first (R-01). See OQ-9 |
| MS-APPREG | Application Registration | Microsoft Learn | L:windows/win32/shell/app-registration | Summary | App Paths keys and values; `Applications\<exe>` keys (R-10, R-14) |
| MS-RUNKEYS | Run and RunOnce Registry Keys | Microsoft Learn | L:windows/win32/setupapi/run-and-runonce-registry-keys | Summary | Meaning and format of the Run keys (R-11) |
| MS-SHAREDDLL-ODBC | Usage Counting | Microsoft Learn | L:sql/odbc/reference/install/usage-counting | Direct | SharedDLLs key: value name is the full path, data is the count (R-12) |
| MS-SHAREDDLL-MSI | Windows Installer: Component table; Removing stranded files; Windows Installer and logo requirements | Microsoft Learn | L:windows/win32/msi/component-table ; L:windows/win32/msi/removing-stranded-files ; L:windows/win32/msi/windows-installer-and-logo-requirements | Summary | The installer increments and decrements SharedDLLs counts (R-12) |
| MS-UNINSTALLKEY | Uninstall Registry Key | Microsoft Learn | L:windows/win32/msi/uninstall-registry-key | Summary | Uninstall key under HKLM, its documented values, product-code sub-keys (R-13, P-01, P-02) |
| MS-ARP | Configuring Add/Remove Programs with Windows Installer | Microsoft Learn | L:windows/win32/msi/configuring-add-remove-programs-with-windows-installer | Direct | Programs-list properties; per-user installs shown to the installing user only (P-02, OQ-1) |
| MS-ARPNOREMOVE | ARPNOREMOVE property (also read: ARPNOMODIFY, ARPSYSTEMCOMPONENT) | Microsoft Learn | L:windows/win32/msi/arpnoremove ; L:windows/win32/msi/arpnomodify ; L:windows/win32/msi/arpsystemcomponent | Summary | Registry value `NoRemove` (P-04); hiding property documented without its registry value (OQ-1) |
| MS-INSTCTX | Installation Context | Microsoft Learn | L:windows/win32/msi/installation-context | Direct | Per-user and per-machine installs; enumeration functions (P-01) |
| MS-MSIPRODINFO | MsiEnumProductsExW; MsiGetProductInfoExW | Microsoft Learn | A:msi/nf-msi-msienumproductsexw ; A:msi/nf-msi-msigetproductinfoexw | Summary | Enumerating products per user, property names (P-01) |
| MS-MSIEXEC | msiexec; Standard Installer Command-Line Options | Microsoft Learn | L:windows-server/administration/windows-commands/msiexec ; L:windows/win32/msi/standard-installer-command-line-options | Summary | `/x {ProductCode}` (P-05) |
| MS-FILETYPES | File Types; Programmatic Identifiers; Verbs and File Associations | Microsoft Learn | L:windows/win32/shell/fa-file-types ; L:windows/win32/shell/fa-progids ; L:windows/win32/shell/fa-verbs | Summary | Extension key default value, program identifiers, `shell\verb\command` (R-14) |
| MS-HKCR | HKEY_CLASSES_ROOT Key | Microsoft Learn | L:windows/win32/sysinfo/hkey-classes-root-key | Summary | Merged view; per-user keys win (R-14) |
| MS-SHCHANGENOTIFY | SHChangeNotify function | Microsoft Learn | A:shlobj_core/nf-shlobj_core-shchangenotify | Summary | Association-changed notice and its parameters (R-14) |
| MS-WOW64REG | Registry Redirector; Registry Keys Affected by WOW64; Accessing an Alternate Registry View | Microsoft Learn | L:windows/win32/winprog64/registry-redirector ; L:windows/win32/winprog64/shared-registry-keys ; L:windows/win32/winprog64/accessing-an-alternate-registry-view | Summary | 32-bit and 64-bit views, shared keys, view flags, reserved node name (R-06, P-01) |
| MS-REGTYPES | Registry Value Types | Microsoft Learn | L:windows/win32/sysinfo/registry-value-types | Summary | Value types; strings may lack a terminator (R-05) |
| MS-REGRIGHTS | Registry Key Security and Access Rights | Microsoft Learn | L:windows/win32/sysinfo/registry-key-security-and-access-rights | Summary | Access rights (R-09) |
| MS-REGDELETE | RegDeleteKeyExW; RegDeleteTreeW | Microsoft Learn | A:winreg/nf-winreg-regdeletekeyexw ; A:winreg/nf-winreg-regdeletetreew | Summary | Deleting keys per view; recursive delete (R-09) |
| MS-REGCMD | reg export; reg import | Microsoft Learn | L:windows-server/administration/windows-commands/reg-export ; L:windows-server/administration/windows-commands/reg-import | Direct (export), Summary (import) | Exporting a key to a .reg file; importing it (R-22) |
| MS-REGFILE | How to add, modify, or delete registry subkeys and values by using a .reg file | Microsoft Support | https://support.microsoft.com/en-us/topic/how-to-add-modify-or-delete-registry-subkeys-and-values-by-using-a-reg-file-9c7f37cf-a5e9-e1cd-c4fa-2a26218a1a23 | **Extract** | Not relied on for any rule; the reason CleanCraft does not write .reg text itself (OQ-7) |
| MS-SRSETRESTOREPOINT | SRSetRestorePointW; RESTOREPOINTINFOW | Microsoft Learn | A:srrestoreptapi/nf-srrestoreptapi-srsetrestorepointw ; A:srrestoreptapi/ns-srrestoreptapi-restorepointinfow | Summary | Creating a restore point, event and type values, 24-hour rule (R-25) |

## Microsoft: shortcuts

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| MS-SHELLLINKS | Shell Links | Microsoft Learn | L:windows/win32/shell/links | Summary | Loading a shortcut through the shell objects (S-04) |
| MS-ISL-GETPATH | IShellLinkW::GetPath | Microsoft Learn | A:shobjidl_core/nf-shobjidl_core-ishelllinkw-getpath | Summary | Raw path flag; result when the target is not a file path (S-05, S-06) |
| MS-ISL-RESOLVE | IShellLinkW::Resolve | Microsoft Learn | A:shobjidl_core/nf-shobjidl_core-ishelllinkw-resolve | Summary | Resolve searches, may prompt and update the file (reason for S-04) |
| MS-SLDF | SHELL_LINK_DATA_FLAGS; IShellLinkDataList::GetFlags | Microsoft Learn | A:shlobj_core/ne-shlobj_core-shell_link_data_flags ; A:shobjidl_core/nf-shobjidl_core-ishelllinkdatalist-getflags | Summary | Flag for Windows Installer shortcuts (S-05) |
| MS-MSISHORTCUT | MsiGetShortcutTargetW | Microsoft Learn | A:msi/nf-msi-msigetshortcuttargetw | Summary | Installer shortcuts carry a product reference instead of a path (S-05) |

## Microsoft: storage behaviour (data shredder)

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| MS-BCRYPT | BCryptGenRandom function | Microsoft Learn | A:bcrypt/nf-bcrypt-bcryptgenrandom | Summary | System random generator (M-13) |
| MS-SETFILEINFO | SetFileInformationByHandle; FILE_INFO_BY_HANDLE_CLASS | Microsoft Learn | A:fileapi/nf-fileapi-setfileinformationbyhandle ; A:minwinbase/ne-minwinbase-file_info_by_handle_class | Summary | Rename, set length, mark for deletion on a handle (M-25) |
| MS-STREAMS | File Streams; FindFirstStreamW | Microsoft Learn | L:windows/win32/fileio/file-streams ; A:fileapi/nf-fileapi-findfirststreamw | Summary | Named data streams (M-22) |
| MS-HARDLINKS | Hard Links and Junctions; BY_HANDLE_FILE_INFORMATION | Microsoft Learn | L:windows/win32/fileio/hard-links-and-junctions ; A:fileapi/ns-fileapi-by_handle_file_information | Summary | Link count of a file (M-30) |
| MS-SPARSE | Sparse Files | Microsoft Learn | L:windows/win32/fileio/sparse-files | Summary | No disk space for zero regions (M-31) |
| MS-MFT | Master File Table (Local File Systems) | Microsoft Learn | L:windows/win32/fileio/master-file-table | Summary | File data may sit inside the file table; freed entries (M-42) |
| MS-USN | Change Journals | Microsoft Learn | L:windows/win32/fileio/change-journals | Summary | Journal records changes with the file name (M-42) |
| MS-VSS | Volume Shadow Copy Service | Microsoft Learn | L:windows-server/storage/file-server/volume-shadow-copy-service | Summary | Shadow copies keep old block contents (M-41) |
| MS-REFS-INTEGRITY | ReFS integrity streams | Microsoft Learn | L:windows-server/storage/refs/integrity-streams | Summary | Writes become allocate-on-write (M-31) |
| MS-REFS-CLONE | Block cloning on ReFS | Microsoft Learn | L:windows-server/storage/refs/block-cloning | Summary | Writes to shared regions are reallocated (M-31) |
| MS-SEEKPENALTY | STORAGE_PROPERTY_ID; DEVICE_SEEK_PENALTY_DESCRIPTOR; DEVICE_TRIM_DESCRIPTOR | Microsoft Learn | A:winioctl/ne-winioctl-storage_property_id ; A:winioctl/ns-winioctl-device_seek_penalty_descriptor ; A:winioctl/ns-winioctl-device_trim_descriptor | Summary | Querying seek penalty (M-31) |
| MS-CIPHER | cipher | Microsoft Learn | L:windows-server/administration/windows-commands/cipher | Summary | Windows' own free-space wiping command (M-44, out of scope) |

## Published papers and standards

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| GUTMANN96 | Peter Gutmann, "Secure Deletion of Data from Magnetic and Solid-State Memory", Sixth USENIX Security Symposium Proceedings, San Jose, July 22–25, 1996 (author's online copy with later epilogues) | USENIX / University of Auckland | https://www.cs.auckland.ac.nz/~pgut001/pubs/secure_del.html | Summary (pass table quoted in full) | The 35-pass table, permutation of the fixed passes, the author's later remarks (M-4, M-11, M-12, M-2, M-3, M-40, M-41) |
| NIST-88R1 | NIST Special Publication 800-88 Revision 1, "Guidelines for Media Sanitization" (Kissel, Regenscheid, Scholl, Stine), December 2014; withdrawn 2025-09-26 and superseded by Revision 2 | NIST | https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-88r1.pdf | Direct (PDF pages 1–2, 16–19, 41–42) | Single overwrite pass with a fixed value such as zeros; verification requirement (M-1, M-2, M-10, M-24). Cited as a historical, withdrawn document |
| NIST-88R2 | NIST Special Publication 800-88 Revision 2, "Guidelines for Media Sanitization" (Chandramouli, Hibbard), September 2025, doi 10.6028/NIST.SP.800-88r2 | NIST | https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-88r2.pdf | Direct (PDF pages 1, 6–7, 18–20) | Overwriting described; multi-pass practices to be avoided on flash; overwrite specifications removed from the defence manual in 2006 (M-1, M-14, M-31, M-40, M-43) |
| WEI11 | Wei, Grupp, Spada, Swanson, "Reliably Erasing Data From Flash-Based Solid State Drives", 9th USENIX Conference on File and Storage Technologies (FAST '11) | USENIX | https://www.usenix.org/legacy/event/fast11/tech/full_papers/Wei.pdf | Direct (page 1) | Single-file overwriting is not effective on SSDs (M-31, M-40, M-43) |

## SQLite

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| SQLITE-PRAGMA | PRAGMA Statements | SQLite project | https://www.sqlite.org/pragma.html | Direct | `secure_delete`, `quick_check`, `wal_checkpoint(TRUNCATE)`, `table_info`, `foreign_keys`, `user_version` (B-06, B-42) |
| SQLITE-VACUUM | VACUUM | SQLite project | https://www.sqlite.org/lang_vacuum.html | Direct | What compaction does and needs (B-06) |
| SQLITE-FILES | Temporary Files Used By SQLite; File Locking And Concurrency | SQLite project | https://www.sqlite.org/tempfiles.html ; https://www.sqlite.org/lockingv3.html | Summary | Companion files; never separate a database from its journal (B-05) |

## Chromium-family browsers

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| CR-USERDATADIR | User Data Directory (`docs/user_data_dir.md`) | The Chromium Authors | https://chromium.googlesource.com/chromium/src/+/HEAD/docs/user_data_dir.md | Summary | Default user data folders on Windows for Chrome channels and Chromium; profile is a sub-directory; cache directory equals profile directory on Windows (4.2, B-08, B-09, B-20) |
| CR-DISKCACHE | Disk Cache (design document) | The Chromium Projects | https://www.chromium.org/developers/design-documents/network-stack/disk-cache/ | Summary | All files in the cache folder belong to the cache; it is recreated when files are missing (B-20) |
| GOOG-CLEAR | Delete browsing data in Chrome | Google (Chrome Help) | https://support.google.com/chrome/answer/2392709?co=GENIE.Platform%3DDesktop | Summary | Download history is a list; downloaded files stay (B-23) |
| MS-EDGE-UDD | Microsoft Edge: user data directory variables | Microsoft Learn | L:deployedge/edge-learnmore-create-user-directory-vars | Summary | Default Edge profile path (4.2) |
| VIV-PROFILE | Preventing Vivaldi profiles from being uploaded to Git repositories | Vivaldi Technologies (Vivaldi Help) | https://help.vivaldi.com/desktop/privacy/preventing-vivaldi-profiles-from-being-uploaded-to-git-repositories/ | Summary | Default Vivaldi profile path (4.2) |
| CR-CONST | `chrome/common/chrome_constants.h` and `.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/common/chrome_constants.h | Summary | From source FS-01, FS-03, FS-05, FS-06: folder and file name constants |
| CR-HISTCONST | `components/history/core/browser/history_constants.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/components/history/core/browser/history_constants.cc | Summary | From source FS-08: history file name |
| CR-NETCTX | `chrome/browser/net/profile_network_context_service.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/net/profile_network_context_service.cc | Direct | From source FS-06: cookie database sits in the network sub-folder of the profile |
| CR-COOKIESTORE | `net/extras/sqlite/sqlite_persistent_cookie_store.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/net/extras/sqlite/sqlite_persistent_cookie_store.cc | Summary | From source FS-07: table `cookies`, column `host_key`, schema version 24 |
| CR-META | `sql/meta_table.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/sql/meta_table.cc | Direct | From source FS-07: table `meta`, keys `version`, `last_compatible_version` |
| CR-HISTDB | `components/history/core/browser/`: `history_database.cc`, `url_database.cc`, `visit_database.cc`, `download_database.cc`, `history_backend.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/components/history/core/browser/history_database.cc (and the sibling files named) | Summary (`history_backend.cc` was truncated) | From source FS-09, FS-10: tables of the history database, download tables, schema version 70 |
| CR-SINGLETON | `chrome/browser/process_singleton_win.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/process_singleton_win.cc | Summary | From source FS-02: the `lockfile` and how it is opened |
| CR-CODECACHE | `content/browser/storage_partition_impl.cc` | The Chromium Authors (source) | https://chromium.googlesource.com/chromium/src/+/HEAD/content/browser/storage_partition_impl.cc | Summary of a **truncated** file — unverified | From source FS-04: folder name `Code Cache` (OQ-4) |

## Firefox

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| MOZ-PROFILE-KB | Profiles – Where Firefox stores your bookmarks, passwords and other user data | Mozilla Support | https://support.mozilla.org/en-US/kb/profiles-where-firefox-stores-user-data | **Extract** (site blocked automated access) | Profiles under `%APPDATA%\Mozilla\Firefox\Profiles`; `places.sqlite` holds bookmarks, downloads list and visited sites; `cookies.sqlite` holds cookies (B-01, B-31, B-41, B-42) |
| FX-CACHE2 | HTTP Cache (Firefox Source Docs) | Mozilla | https://source.firefox.dev/docs/networking/cache2/doc.html | Summary | Cache layout `cache2`, `entries`, index files; index is rebuilt (B-40) |
| FX-PLACES-DOC | Places: Architecture Overview (Firefox Source Docs) | Mozilla | https://source.firefox.dev/docs/browser/places/architecture-overview.html | Summary | `places.sqlite` and `favicons.sqlite` in outline (B-42) |
| FX-PLACES-SRC | `toolkit/components/places/`: `nsPlacesTables.h`, `nsPlacesTriggers.h`, `Database.cpp`, `Database.h`, `History.sys.mjs`, `nsINavHistoryService.idl` | Mozilla (source, pinned revision) | https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/toolkit/components/places/nsPlacesTables.h (and the sibling files named) | `nsPlacesTables.h` and `nsINavHistoryService.idl` Direct or full Summary; others Summary | From source FS-15, FS-16: tables and columns, references between tables, temporary triggers, schema version 89, visit type 7 = download, steps of Firefox's own clearing |
| FX-DOWNLOADS-SRC | `toolkit/components/downloads/DownloadHistory.sys.mjs` | Mozilla (source, pinned revision) | https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/toolkit/components/downloads/DownloadHistory.sys.mjs | Summary | From source FS-16: the two download annotation names |
| FX-COOKIES-SRC | `netwerk/cookie/CookiePersistentStorage.cpp`, `CookieCommons.cpp` | Mozilla (source, pinned revision) | https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/netwerk/cookie/CookiePersistentStorage.cpp | Summary | From source FS-14: table `moz_cookies`, column `host`, leading dot. The helper reported the schema version once as 16 and once as 17; the version is not used by any rule |
| FX-LOCK-SRC | `toolkit/profile/nsProfileLock.cpp` | Mozilla (source, pinned revision) | https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/toolkit/profile/nsProfileLock.cpp | Summary | From source FS-11: `parent.lock` held without sharing |
| FX-PROFILE-SRC | `toolkit/profile/nsToolkitProfileService.cpp` | Mozilla (source, pinned revision) | https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/toolkit/profile/nsToolkitProfileService.cpp | Summary (file truncated; local-folder derivation unverified) | From source FS-12, FS-13: `profiles.ini` sections and keys (OQ-5) |
| FX-DIRPROVIDER | `toolkit/xre/nsXREDirProvider.cpp` | Mozilla (source, pinned revision) | https://raw.githubusercontent.com/mozilla-firefox/firefox/75dd3802a34c6708624dc36b508ed5899d22d790/toolkit/xre/nsXREDirProvider.cpp | Direct | From source FS-13: roaming and local data folders are built in parallel from the two application-data known folders |

## Other vendors (program caches)

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| PIP-CACHE | Caching (pip documentation); pip cache | Python Packaging Authority | https://pip.pypa.io/en/stable/topics/caching/ ; https://pip.pypa.io/en/stable/cli/pip_cache/ | Summary | pip cache folder on Windows; what it holds (D-15) |
| NPM-CACHE | npm-cache; npm config | npm, Inc. / GitHub | https://docs.npmjs.com/cli/v11/commands/npm-cache ; https://docs.npmjs.com/cli/v11/using-npm/config | Summary | npm cache default folder on Windows, `_cacache`, self-healing (D-16) |
| NUGET-FOLDERS | Managing the global packages, cache, and temp folders | Microsoft Learn | L:nuget/consume-packages/managing-the-global-packages-and-cache-folders | Summary | NuGet cache folders and their override variables (D-17) |

## Git and AI coding tools (worktrees)

Read when section 18 of the specification was added, after 0.3.0.

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| GIT-WORKTREE | git-worktree | Git project | https://git-scm.com/docs/git-worktree | Page | Linked worktrees, `lock`, what `remove` refuses (W-03, W-06) |
| GIT-LAYOUT | gitrepository-layout | Git project | https://git-scm.com/docs/gitrepository-layout | Page | `worktrees/<id>` with `gitdir`, `commondir`, `locked` (W-03, W-06) |
| CLAUDE-WT | Run parallel sessions with worktrees; Desktop | Anthropic | https://code.claude.com/docs/en/worktrees.md ; https://code.claude.com/docs/en/desktop.md | Page | `.claude/worktrees/` at the top of the repository (W-01); worktrees are locked while in use |
| CODEX-WT | Worktrees (Codex app) | OpenAI | https://developers.openai.com/codex/app/worktrees.md | Page | `$CODEX_HOME/worktrees`, detached `HEAD` (W-01, W-07) |
| WINDSURF-WT | Worktrees | Windsurf | https://docs.windsurf.com/windsurf/cascade/worktrees.md | Page | `~/.windsurf/worktrees/<repository>/` (W-01) |
| CURSOR-WT | Worktrees | Cursor | https://cursor.com/docs/configuration/worktrees.md | Page | `~/.grok/worktrees/<repository>/<name>` (W-01). Does not name Cursor's own folder |
| CURSOR-WT-FORUM | Configure worktree location; Windows: request to disable automatic worktree creation | Cursor forum | https://forum.cursor.com/t/configure-worktree-location/149222 ; https://forum.cursor.com/t/windows-request-to-disable-automatic-worktree-creation-critical-disk-space-issue/146189 | Page | `~/.cursor/worktrees/<repository>/<id>` (W-01). A weaker source than documentation: posts of users and staff |

## Update on request

Read when section 19 of the specification was added, for 0.4.0.

| Id | Title | Publisher | URL | How read | Supports |
|---|---|---|---|---|---|
| GH-RELEASES | REST API endpoints for releases | GitHub Docs | https://docs.github.com/en/rest/releases/releases | Page | Latest release: neither draft nor prerelease; `assets` with `id`, `size`, `digest`; usable without sign-in (UP-02, UP-03) |
| GH-ASSETS | REST API endpoints for release assets | GitHub Docs | https://docs.github.com/en/rest/releases/assets | Page | `Accept: application/octet-stream` gives the file, possibly by a redirect (UP-03) |
| GH-BEST | Best practices for using the REST API | GitHub Docs | https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api | Page | Redirects have to be followed. The form `/repositories/<number>` is not described there; it was found by trying it (UP-02) |
| MS-WINHTTP | WinHttpOpen, WinHttpConnect, WinHttpOpenRequest, WinHttpSendRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpSetTimeouts; Option flags | Microsoft Learn | A:winhttp/nf-winhttp-winhttpopen (and the others beside it) ; L:windows/win32/winhttp/option-flags | Page | The request (UP-08) |
| MS-MSIEXEC | Standard installer command-line options | Microsoft Learn | L:windows/win32/msi/standard-installer-command-line-options | Page | `/passive`, `/norestart` (UP-04) |

## Examined, not used as a source for any rule

| Page | Why not used |
|---|---|
| https://support.microsoft.com/en-us/windows/manage-drive-space-with-storage-sense-654f6ada-7bfc-45e5-966b-e24aded96ad5 and https://support.microsoft.com/en-us/windows/free-up-drive-space-in-windows-85529ccb-c365-490d-b548-831022bc9b32 | First returned no article text; second gave only category names. MS-STORAGECSP used instead |
| L:windows/win32/gdi/font-installation-and-deletion | Names the fonts key but not the value format (OQ-2) |
| L:troubleshoot/windows-client/application-management/add-remove-programs-displays-programs-incorrectly ; L:powershell/scripting/samples/working-with-software-installations ; https://support.microsoft.com/en-gb/topic/program-is-not-listed-in-add-remove-programs-after-installation-0866db2a-f8d9-fb0f-16d2-850f5072e536 | Name only the HKLM uninstall key, or could not be read (OQ-1) |
| L:openspecs/windows_protocols/ms-shllink/16cb4ca1-9339-4d0c-a68d-bf1d6cc0f943 | Only the revision table of the shortcut file format was seen; the shell objects are used instead |
| A:shellapi/nf-shellapi-commandlinetoargvw ; A:shlobj_core/nf-shlobj_core-shaddtorecentdocs ; A:winreg/nf-winreg-regsavekeyexw ; A:winbase/nf-winbase-encryptfilew ; L:windows/win32/fileio/file-encryption ; L:windows/win32/fileio/reparse-points ; L:windows/win32/fileio/compression-attribute ; L:windows/win32/fileio/file-compression-and-decompression ; L:windows-server/storage/refs/refs-overview ; L:windows-server/administration/windows-commands/format ; L:windows/win32/sysinfo/registry-element-size-limits ; A:shlobj_core/nf-shlobj_core-shgetpathfromidlistw ; L:deployedge/microsoft-edge-browser-policies/userdatadir ; L:powershell/scripting/windows-powershell/install/installing-windows-powershell | Read for background; no rule depends on them (compression pages do not settle OQ-8; the PowerShell page does not settle OQ-13) |
| A:fileapi/nf-fileapi-flushfilebuffersw | Page not found; the statement about flushing is taken from MS-CREATEFILE |
| https://chromium.googlesource.com/chromium/src/+/HEAD/sql/README.md ; `content/browser/gpu/gpu_disk_cache_factory.cc` ; `content/browser/gpu/shader_cache_factory.cc` ; `chrome/browser/net/disk_cache_dir_util.cc` (same site) | Did not yield the folder names looked for (OQ-4) |
| https://support.mozilla.org/en-US/kb/how-clear-firefox-cache ; `/kb/clear-cookies-and-site-data-firefox` ; `/kb/delete-browsing-search-download-history-firefox` ; `/kb/firefox-already-running-no-response` | Blocked automated access; nothing taken from them (OQ-6) |
| https://support.brave.app/hc/en-us/articles/360017909112 ; https://support.brave.app/hc/en-us/articles/360039248271 ; https://brave.com/faq/ | Refused automated access or no profile path (OQ-3) |
| https://help.opera.com/en/latest/ ; https://help.opera.com/en/faq/ ; https://help.opera.com/en/latest/crashes-and-issues/ ; https://blogs.opera.com/desktop/2023/08/resolving-profile-loss-issues-in-opera-version-102-0-4880-16/ | No documented default profile folder (OQ-3) |
| https://docs.gradle.org/current/userguide/directory_layout.html ; https://pkg.go.dev/cmd/go | No Windows path, or no statement that manual deletion is supported; categories left out |
| https://help.vivaldi.com/desktop/install-update/about-page/ | Background for B-08 only |
| https://csrc.nist.gov/pubs/sp/800/88/r2/final ; https://www.usenix.org/conference/fast11/reliably-erasing-data-flash-based-solid-state-drives | Landing pages for NIST-88R2 and WEI11 |
| Search-result listings | Search results showed community question-and-answer threads on some topics (per-user uninstall key, fonts key). They were not opened as sources and nothing was taken from them |
