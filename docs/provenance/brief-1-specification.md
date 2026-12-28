# Brief 1: specification author

Given on 2026-12-27. Folder paths of the PC are replaced by `<workspace>` and `<scratch>`; nothing else is changed.

---

You are writing a behaviour and rules specification for "CleanCraft", an open-source PC cleaner for Windows 10/11 (x64), to be written in Rust. Another engineer who sees ONLY your specification will implement it. The app will be proposed as a community app for the ArtCraft Launcher, whose clean-room standard applies to this work. Your job is research and writing only: no code.

## Hard rules (clean room) — these override everything else

1. Work only inside `<workspace>\cleanroom\` (create it). Do NOT open, list, search or read anything else under `<workspace>\`. That folder holds an earlier implementation and analysis notes that must not influence this work in any way. If you see such content by accident, stop reading and say so in your report.
2. Do not open, run, inspect or read the install folder or files of any cleaner / tune-up / antivirus product on this PC or anywhere else. Do not disassemble or decompile anything.
3. Allowed sources: public specifications and official documentation (Microsoft Learn / Win32 API docs / Windows support pages, Chromium and Mozilla documentation and support pages, SQLite docs), published papers, standards and textbooks (for example Gutmann 1996, NIST SP 800-88).
4. Not allowed as sources: the source code, rule databases or definition files of other cleaners (BleachBit, CCleaner, winapp2.ini, AVG, Avast, Norton, Glary, Wise and so on); any GPL, LGPL or AGPL code; any proprietary product's files; forum posts or blog posts that reproduce a proprietary product's internals or rule lists; tracker/ad-domain lists under licences other than MIT, Apache-2.0, BSD, ISC, CC0, CC-BY-4.0 or CC-BY-SA-4.0.
5. Do not use remembered knowledge of any proprietary product's internals. A fact you cannot back with an allowed public source MUST NOT go in as a fact. Where no public source settles a value (a default, a threshold, a time span), choose one yourself, conservatively, and mark it "own choice" with a one-line reason.
6. Learn behaviour and ideas only. Do not copy another product's UI wording, feature names, presets or lists. Name every feature in plain descriptive words of our own; do not use another company's product or feature names.
7. For browser profile formats, prefer the browsers' own documentation. If a needed fact is stated only in the browser's open-source code, you may cite the exact file and revision, and you must mark that rule "from source: <reason no documentation exists>". Do not copy code.
8. Cite a source for every rule: each rule in the spec carries one or more source ids that resolve in `sources.md`.

## What CleanCraft is (fixed product decisions)

- Runs entirely on the user's PC. No network code at all: no telemetry, no account, no update check.
- Nothing is removed without the user choosing it. A scan only lists what could be removed, with sizes; cleaning is a separate, explicit step.
- Conservative by default: when in doubt, an item is not offered, or is offered but not pre-selected.
- Features, at the level of a product description:
  1. Quick clean: one scan across the safe categories, then remove everything rated safe with one click, or review each group first.
  2. Disk clean-up: temporary files, caches, logs, crash dumps and similar leftovers of Windows itself and of common programs; the recycle bin.
  3. Browser clean-up for the common Chromium-family browsers and Firefox: caches, cookies (with a list of sites whose cookies are kept), browsing history, download history. Bookmarks and saved passwords are never touched. A running browser is not cleaned.
  4. Broken registry entries: entries that point to files or programs that no longer exist. A backup is written first and can be restored.
  5. Broken shortcuts: shortcuts whose target no longer exists, with undo.
  6. Programs: list installed programs and start a program's own uninstaller.
  7. Data shredder: overwrite files before deleting them, with a choice of methods.
  8. Undo centre (restore registry and shortcut backups), statistics (what was freed, over time), settings (including an optional automatic clean-up that runs when the program is opened and an interval has passed; there is no background service).
- Windows only, per-user operation where possible; it may run elevated or not, and must behave sensibly in both cases (skip what it cannot access, and say so).

## What the specification must contain

Write `cleanroom\docs\spec.md` (English), implementable without further research:

- For each feature: what the user sees and can do (screens, lists, choices, confirmations) in plain terms; and the exact rules: locations (with environment variables or Known Folder IDs), file masks, conditions, minimum ages, what is never touched, how deletion works, failure handling, what is pre-selected.
- For disk clean-up: a table of categories with every location and condition, each with its source. Prefer locations Microsoft documents (Disk Cleanup handlers, Storage Sense, documented temp/cache/log/dump/error-reporting folders, thumbnail cache, Delivery Optimization, Windows Update download cache and so on). Say clearly for each whether it is "safe" (pre-selected, part of quick clean) or "review first". For third-party programs include only locations that the program's own vendor documents publicly; a short list is fine, an empty list is acceptable.
- For the registry: only categories whose meaning Microsoft documents (for example App Paths, Run keys, Uninstall entries, SharedDLLs, fonts, file associations). For each: the documented meaning of the key, the exact "broken" test, what must never be flagged (network and removable drives, entries with environment variables that do not expand, system components and so on), and the backup/restore format (for example a .reg export). Registry cleaning has a poor reputation and Microsoft does not support it: be especially conservative, and say what the app tells the user about the risk.
- For shortcuts: which folders are searched, how a .lnk target is resolved (documented shell APIs), the exact "broken" test and what is skipped.
- For browsers: which browsers, how the profile folders are found, which files and folders hold caches, cookies, history and downloads; whether cleaning removes whole files or rows (and with which SQL, if rows); how "browser is running" is detected; what is never touched. If keeping an allow-list of cookie sites needs the table layout, cite where that layout is documented.
- For the shredder: the methods with their exact pass patterns from the published sources, what is refused, and an honest note on the limits on SSDs and journaling/copy-on-write file systems (cite).
- For programs: which registry keys list installed programs (documented), which entries are hidden (documented flags), how the uninstaller is started.
- For undo, statistics, settings: data kept, file formats (own design), defaults (own choices, marked).
- A final section "Out of scope" and a section "Open questions" for anything you could not settle from public sources.

Write `cleanroom\docs\sources.md`: a table with id, title, publisher, URL, date accessed (today is 2026-12-27) and what it supports.

Aim for a precise, complete spec rather than a long one: roughly 500 to 900 lines for spec.md.

## Report back

When done, reply with: the list of sections with one line each; every "own choice" and "from source" rule; every open question; anything you had to leave out because no allowed source covered it; and confirmation that you followed hard rules 1 to 8, or exactly where you did not.