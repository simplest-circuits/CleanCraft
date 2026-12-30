# CleanCraft 0.4.0 — interface notes

How the graphical interface is built, which choices were made where `docs/spec.md` is silent, and
what was and was not tested. Rule ids (G-04, Q-02, …) refer to the spec. The engine is described in
`docs/engine-api.md`; where the engine departs from the spec is in `docs/implementation-notes.md`.

## 1. Overview

- One binary, `cleancraft.exe` (Windows GUI subsystem, no console window).
  - no argument: opens the window;
  - `--demo`: opens the window on invented demo data (section 7);
  - `--scan-report <file>`: the read-only report of the engine, unchanged;
  - `--help`, `-h`, `/?`: prints the three commands.
  For the two text commands the program attaches to the console it was started from
  (`AttachConsole`), because a GUI program has none of its own.
- Tool kit: plain `eframe`/`egui` 0.37 (crates.io, not ArtCraft's fork) on the wgpu renderer, with
  egui's accessibility support (AccessKit) switched on. From ArtCraft's `craft-libs`: `craft-i18n`
  (texts), `craft-theme` and `craft-theme-store` (look) and `craft-window` (title bar); section 4
  says how far that goes and where it stops. eframe's persistence feature is off: the tool kit
  writes no file; everything CleanCraft keeps is written by the engine (F-01).
- The interface is the module `cleancraft::ui` of the library, so that the page renders and the
  tests use exactly the code the window runs. `src/main.rs` only reads the command line.
- The program makes no network connection except when the user presses "Update" (section 19 of the
  spec). No dependency that opens one is used (no `links` feature of eframe, no web or update
  crate); see section 9 for the DLL imports.

| File | Content |
|---|---|
| `src/ui/app.rs` | The window: the bar at the top with what G-04 asks for, navigation, notices, automatic clean-up, closing. |
| `src/ui/titlebar.rs` | Who draws the window's frame, the window buttons, moving and resizing (section 4). |
| `src/ui/updater.rs` | The button "Update" in the bar: its states, the worker, the messages (section 19 of the spec). |
| `src/ui/run.rs` | Starts the window; creates and removes the demo fixture. |
| `src/ui/shared.rs` | What every page shares: the `System`, settings, statistics, log, notices. |
| `src/ui/pages/*.rs` | One file per page. |
| `src/ui/widgets.rs` | Buttons, badges, note boxes, table cells, dialogs, the progress line; from 0.3.0 also the page head, symbol tiles, cards with depth, share and segment bars, the ring, key figures, result cards and the helpers for quiet movement. |
| `src/ui/icons.rs` | The symbols: reads the committed Lucide files and draws them at the exact pixel size (section 4, step 4). |
| `src/ui/theme.rs` | The look: ArtCraft's theme tokens as a palette and an egui style, fonts, the suite's theme choice (section 4). |
| `src/ui/i18n.rs`, `src/ui/texts.rs` | Translation layer (section 5). |
| `src/ui/worker.rs` | Worker threads with progress and cancel (section 3). |

## 2. Pages

One bar across the top of the window, the navigation on the left under it (one entry per feature;
"About and help" under a line at the end), the page on the right. The page names are the spec's
section titles.

| Page | What it does |
|---|---|
| Quick clean | The start page. Before a scan: a card that says what the scan looks at (temporary files, archived error reports, browser caches) and the button "Scan". After it: a ring whose arcs are the ticked lines, with the amount that can be freed in its middle, the main button "Clean now — size" without a second dialog (Q-02), and under it one row per line with symbol tile, name, a quiet bar for its share, items and size. "Review details" shows check boxes and the file lists (Q-01); lines that cannot be cleaned are grey, have no check box and say why (Q-03). If the scan found nothing, the ring holds a check mark and the card says "Nothing to clean"; no clean button is offered. The result card shows what was freed, removed and skipped, and per line the same with "Details" (G-20, Q-04). Below, in every state: the last clean-up, the total freed so far, and two entrances to Disk clean-up and Browser clean-up. |
| Disk clean-up | Scan, then a card with "Selected" and "Found in all ready categories", the buttons, and one bar whose segments are the categories (same tint as the row's tile; the name and size under the pointer). Rows grouped as Windows, Programs, Recycle bin, each with a symbol tile, its rating badge (symbol and word), items, size and a chevron that opens the file list. Only "safe" rows that are ready start ticked. With standard rights, rows that need administrator rights are grey with a lock and say "needs administrator rights" (G-07), and one line under the list says how to include them. "Clean selected" opens the confirmation with the G-16 sentence, the no-undo note and the notes of the ticked categories; then the result card and the result rows. |
| Browser clean-up | Scan, then one card per browser and profile with the rows cache, cookies, browsing history, download history. Only the cache starts ticked; a running browser is shown but cannot be cleaned (B-02). Confirmation with the cookie warning when cookies are ticked. "Sites to keep…" opens the keep list (B-50..B-52): sites with cookies on the left, kept sites on the right, plus a typed name that the engine validates. "Other Chromium-based browsers" adds a data folder (B-08). The limits of browser clean-up are shown on the page. |
| Broken registry entries | The notice of R-01 is always shown. Scan, then entries grouped by category with key, value name, data and reason, in full (lines wrap). Nothing is ticked (R-03). "Remove selected" opens a confirmation that repeats the notice, names the backup folder and, when elevated, offers "Create a Windows restore point first" (R-25). If the restore point fails, a second dialog asks whether to continue without it. The result offers "Open undo centre". |
| Broken shortcuts | Scan, then name, folder and missing target. Nothing is ticked. Confirmation with the engine's text; the shortcuts are moved to the undo store. |
| Old worktrees | Scan, then two groups: "Can be removed" and "Stays", the second with the reason under each row (section 18 of the spec). Columns name, repository, tool, last used, size; "Details" shows folder, branch and the ignored files that go with the worktree. Nothing is ticked; "Select all" ticks the first group. The confirmation is a destructive one: it cannot be undone, ignored files go too, branches and chats stay. |
| Programs | The list Windows keeps, read on a worker thread; search by name or publisher; sortable columns; the choice "All programs" / "Can be started here (n)". "Uninstall…" asks "Start the uninstaller of <name>?" (P-05) and starts the program's own uninstaller with the rights CleanCraft has. With administrator rights (the usual state) only Windows Installer uninstallers are started: a card above the list says so once, with the engine's sentence, the way through Windows' settings in words (Start menu, Settings, Apps, Installed apps; no link, because CleanCraft starts no other program then) and how many rows can be started; the locked rows carry a lock beside their grey button and do not repeat the sentence. A row that is not started for another reason says why under the name: the uninstaller no longer exists, cannot be identified, runs through a script host or program loader, or (with standard rights) needs administrator rights. The note of P-06 is shown under the list. |
| Data shredder | Files and folders are added with "Add files…" and "Add folder…" (the Windows pickers); with standard rights also by dropping them on the window. With administrator rights the page does not invite to drag: Windows does not deliver files dragged from an Explorer window with standard rights to a window with administrator rights, and the empty list says so. Each item shows its size and, under it, its warnings or the reason why it is refused, with a symbol. Method drop-down; "Shred…" opens the confirmation with number of files, total size, method, every warning, "This cannot be undone. There is no backup." and the check box "I understand" (OC-68). Progress shows file, pass and bytes. The information box always shows the three-sentence summary of the limits that section 8 asks for, with a link to the full limits (8.4) in "About and help". |
| Undo centre | The backup sets, newest first; for the selected set "Restore all", "Restore selected", "Open folder" (or, while CleanCraft runs with administrator rights, "Copy folder path") and "Delete backup…" (with confirmation), and its entries with the result of removal and restore (U-01..U-04). |
| Statistics | Four key figures as tiles (freed in all time, freed in the last 30 days, items removed with the number skipped, runs with the number in the last 30 days), a bar chart of the last 12 months in the accent colour with quiet grid lines (the running month in the full colour), one bar that shows which feature freed how much, a table per feature with the feature's symbol, "Reset statistics…" with confirmation (ST-01..ST-04). |
| Settings | In groups with a symbol each: Appearance (language, theme, "Use system title bar"), Disk clean-up (the three age limits), Old worktrees (age limit), Data shredder (default method), Browser clean-up (sites to keep, extra browser folders), Undo centre (retention of backups), Automatic clean-up (interval and the sentence of A-01); "Reset settings…". Changes are saved at once. |
| About and help | Version, licence, source address (as text; the program opens no link), the third-party list and the asset list (embedded `THIRD-PARTY.md` and `ATTRIBUTION.md`), how CleanCraft works, the limits texts of the engine, what CleanCraft never touches, the data it keeps, and "Delete all CleanCraft data…" (F-07) with a confirmation that needs "I understand". |

Every page begins the same way: a symbol tile in the accent tint, the title and one short
sentence that says what the page does (`widgets::page_title`). The navigation shows the same
symbol beside each entry.

The bar at the top (G-04): the program's mark and name at the left; at the right the account whose
data is cleaned and a badge "Running with administrator rights" (with a shield) or "Running with
standard rights" (with a person), in demo mode also "Demo data". Both badges are quiet: running
with administrator rights is the usual state of the installed version and not a warning
(section 10). There is no button that changes the rights. The badge carries the explanation as
its hover text and accessible description; the pages that have grey rows repeat it as a line of
text, so it does not depend on hovering. Where CleanCraft draws the
window's frame (the default on Windows), this bar is the title bar and ends with the three window
buttons.

The button "Update" (from 0.4.0) is the last thing in the bar before the window buttons. It shows
"Update", then "Looking for an update…" and "Downloading: 42 %"; a press while it works cancels. The
result is a message above the page. Its hover text says that this is the only time CleanCraft
connects to the internet.

Everything the spec fixes was followed: a scan is always its own step (G-02); nothing is removed
without the confirmation the spec asks for; the fixed texts come from the engine's constants.

## 3. Threads

The window never waits for the engine. Every scan and every changing action runs on a worker
thread (`ui::worker::Job`, as `docs/engine-api.md` section 3 describes): the engine gets a `Control`
whose progress reports are kept for the progress line and whose cancel flag is set by "Cancel".
The window takes results in one place, `App::collect_finished`, at the start of every frame and
before the frame decides what is still running: it asks the task of every page (`collect` of the
eight pages that have one, and the automatic clean-up) through `Job::poll`, whichever page is open.
The worker asks for a repaint when it has progress and when it ends, with a result or without one
(the channel is closed first, then the repaint is asked for), so that frame comes without any
input.

Own choices:

- **One task at a time.** While a task runs, the buttons that would start another are disabled and
  say "Another task is still running." This keeps two actions from touching the same files.
- **Statistics and log** are written on the interface thread when a result arrives, not on the
  worker.
- **A finished task is taken whichever page is open** (changed before 0.3.0 was released; up to
  then a page took its own task only while it was shown, and the other pages kept saying "Another
  task is still running." until the user went back). What taking a result does, and all it does:
  it changes what the page holds (the scan with its ticks as the rules set them, or the result),
  writes a finished run to the statistics and the log, and puts a failure into the messages above
  the page. It starts nothing and opens nothing. `Job::poll` hands a result out once and only
  `App::collect_finished` asks, so a result is neither lost nor applied twice, however often the
  page is changed meanwhile; the page shows it the next time it is drawn.
- **What a page does beyond that stays with the page** and happens when it is drawn, once:
  the programs page reads its list (at first, and again when an uninstaller has ended), the undo
  centre reads its backups again after a restore or a deletion, the shredder inspects what is
  left in its list after a run and takes picked or dropped files, the browser page takes the
  picked folder and the sites for its dialog. Each of these reads waits while another task runs.
  Dialogs are drawn by their page only, so none opens over another page: the question after a
  restore point that could not be made (R-25) waits on the registry page, and because another
  task may have been started elsewhere by then, its "Continue without restore point" is greyed
  out while one runs.
- **Closing while a task runs** cancels the task and closes the window when the current item is
  finished (the engine stops between items). A notice says so. Since results are taken on every
  frame this also holds when the task belongs to a page that is not shown.
- **Automatic clean-up** (A-03..A-05) is checked once after start. It shows a banner with "Stop"
  while it runs and "Freed <size>" with the link "Show details" afterwards. It is off
  by default (A-01) and the demo settings leave it off.

## 4. Appearance

The window is meant to look like the other ArtCraft apps. What it takes from the family, in the
order of the round that did it, and where it stops:

**Step 1, done: colours, shape, spacing and type are ArtCraft's theme tokens.** `ui::theme` asks
`craft-theme` for the suite's built-in themes and resolves the tokens of the theme that is shown
(`resolve_sized`), for light or dark and for standard or high contrast. `Palette::from_tokens`
picks the tokens the interface uses; `theme::style` maps them onto egui the way the family's own
bridge does (`surface.panel` → panel fill, `surface.raised` → window fill, `surface.sunken` → the
fill of fields, `text.normal` and `text.muted` → text, `accent.text` → links, `line.divider` and
`line.border` → lines, the status tokens → warning and error text). The hand-made palette of the
first rounds is gone. Text colours are moved, where a theme needs it, until they reach the
theme's own contrast minimum on every surface they are drawn on (`craft_theme::ensure_contrast`);
the unit test `text_is_readable_in_every_built_in_theme` checks this for all 17 built-in themes,
both modes and both contrasts.

- **CleanCraft's colour stays.** The theme model has a place for it: `ThemeDef::with_accent`
  ("a user's accent over the theme"). The accent is `#1F7A6B`; the filled buttons, the focus ring,
  the check marks, the mark of the open page and the links derive from it.
- **Which theme.** Without a choice of the user: ArtCraft's default theme, `craft.artcraft`.
  CleanCraft follows the suite-wide theme choice the way the family's apps do, through
  `craft-theme-store`: it reads `%LOCALAPPDATA%\ArtCraft\themes\selection.json` (a plain local
  file that the ArtCraft apps write; `CRAFT_SUITE_DIR` moves it) and applies a change within a
  moment. CleanCraft only reads there: it never calls the functions that write the file, create
  the folder or move a damaged file aside. Demo mode, the tests and the page renders do not read
  the file at all (`SuiteClient::memory()`), so they always show the default theme.
- **Light or dark.** `settings.theme` "Light" and "Dark" force the mode. "Follow Windows" leaves
  it to the suite's choice, which is Windows' own setting unless the user set the ArtCraft apps to
  one of the two.
- **High contrast.** Shown when the suite's choice asks for it, or when it says "system" and a
  contrast theme of Windows is on (`engine::win::sys::high_contrast`, `SPI_GETHIGHCONTRAST`).
- **Text size.** The suite's own default step ("Small", body text 13 pt), or the step the suite's
  choice names. CleanCraft has no size setting of its own.
- **Font.** Inter Regular and SemiBold, the family's typeface, committed under
  `assets/fonts/inter/` unchanged (`ATTRIBUTION.md`). egui's own fonts stay behind it for
  characters Inter lacks and for fixed-width text.

Values for the catalogue entry (resolved from `craft.artcraft` with the accent; the unit test
`the_documented_accent_colours_are_the_resolved_ones` keeps them true):

| Field | Value |
|---|---|
| `color` (accent) | `#1F7A6B` |
| `ink_light` (accent as text on a light background, token `accent.text`) | `#246B5E` |
| `ink_dark` (accent as text on a dark background, token `accent.text`) | `#9FE5D5` |

The default theme's values, for orientation (they are read from the tokens at run time, not
written into the program):

| Role | Token | Light | Dark |
|---|---|---|---|
| Page area | `surface.panel` | `#F0F0F0` | `#535353` |
| Cards, tables, fields | `surface.sunken` | `#FFFFFF` | `#454545` |
| Navigation | `surface.background` | `#E2E2E2` | `#424242` |
| Bar at the top, dialogs | `surface.title`, `surface.raised` | `#F6F6F6` | `#5E5E5E` |
| Text | `text.normal` | `#141414` | `#EEEEEE` |
| Secondary text | `text.muted` | `#404040` | `#DFDFDF` |
| Lines | `line.divider`, `line.border` | `#D6D6D6` | `#3E3E3E`, `#424242` |
| Edge of an outlined button | `line.button_edge` | `#404040` | `#DFDFDF` |
| Filled button | `surface.primary` | `#1F7A6B` | `#2C8474` |
| Open page in the navigation | `state.selected` | `#CCCCCC` | `#6B6B6B` |
| Good / its background | `status.good.text`, `.soft` | `#297008` / `#DEF7D6` | `#A0EA8A` / `#12250C` |
| Warning / its background | `status.warn.text`, `.soft` | `#7A5600` / `#FDECD0` | `#FFD07E` / `#291D06` |
| Danger / its background | `status.bad.text`, `.soft` | `#9A383B` / `#FFE8E7` | `#FFCBC8` / `#321515` |
| Information / its background | `status.info.text`, `.soft` | `#355E96` / `#E4F0FF` | `#BFD9FF` / `#142030` |
| Close button under the pointer | `caption.close_hover` | `#C42B1C` | `#C42B1C` |

Shape and size tokens in the default theme: corner radius 3 (check boxes), 6 (fields, navigation
tiles), 8 (cards, boxes), 12 (dialogs), buttons fully round; the bar is 38 pt high, a control
30 pt, a small one 24 pt, a table row 30 pt, a dialog button at least 84 pt wide; focus ring 2 pt.

**Step 2, done: the title bar as `craft-window` decides.** `ui::titlebar` asks
`craft_window::policy::decide_for` who draws the window's frame. On Windows that is CleanCraft:
the window opens without Windows' title bar and border (`policy::apply`), and the bar at the top
is the title bar, with the three window buttons at the right in Windows' own order and size
(46 pt wide, as high as the bar, the close button red under the pointer). The setting **"Use
system title bar"** (`settings.system_title_bar`, Settings > Appearance) gives the frame back to
Windows; it applies at once (`policy::reframe`) and at the next start. The environment variables
`CLEANCRAFT_TITLEBAR` and `CRAFT_TITLEBAR` (`app` or `system`) override it, as in the family.

- Moving, resizing and snapping are Windows' own: `craft_window::native::NativeWindow::route_hits`
  answers Windows' hit test from what the bar reports each frame (`titlebar::Zones`): the bar
  moves the window, the outer 6 pt resize it, the maximize button is Windows' maximize button (so
  the snap layouts of Windows 11 open over it), and the badge that explains itself under the
  pointer keeps the pointer. A double click on the bar maximizes or restores. `keep_borderless`
  runs every frame, as the family's apps do, and keeps a maximized window clear of the taskbar.
- Where the routing cannot be set up (the off-screen harness), the bar still moves and maximizes
  the window through egui (`StartDrag`, `Maximized`).
- The window buttons are no Tab stops, as Windows' own are not. They have the accessible names
  "Minimize", "Maximize" / "Restore down" and "Close window"; the keyboard closes the window with
  Alt+F4 as always.
- While CleanCraft draws the frame, a 1 pt line in the theme's frame colour runs around the window.

**Step 3, partly: the family's components.** The family's component crates (`craft-ui` and its
parts `craft-ui-contract`, `craft-ui-widgets`, `craft-ui-shell`) are **not** used. Two facts stand
in the way, both checked by building against them from a scratch crate:

1. They do not build outside the `craft-libs` workspace: `craft-pathops` needs the workspace's
   vendored copy of `linesweeper` (error E0599 with the published one).
2. The workspace patches `egui`, `eframe`, `egui-winit`, `egui-wgpu`, `egui_kittest` and `winit`
   to ArtCraft's forks, and `docs/porting.md` there asks an app that uses the component crates to
   repeat those `[patch.crates-io]` entries. For CleanCraft that would mean: a `[patch]` section
   with six git forks in `Cargo.toml`, a tool kit that differs from the published egui 0.37 by
   some 30 commits (same licence, MIT OR Apache-2.0), a longer first build, and every later egui
   update tied to the fork. The accepted community app NoteCraft does not do this either.

So the components are CleanCraft's own egui code, drawn from the tokens and shaped after the
closest relative, the ArtCraft Launcher (a utility, not a document editor): one bar at the top
with the mark and the name; a navigation list of tiles in which the open page is filled with
the soft accent (`accent.soft`, from 0.3.0; `state.selected` before) and carries a mark in the
accent colour; buttons with the theme's button radius,
the main one filled with the accent, the others outlined (`line.button_edge`), the permanent ones
tinted in the danger colour; square check boxes that fill with the accent when ticked; cards and
note boxes with the surface radius and hairlines; dialogs on `surface.raised` with the window
radius and a scrim. No ribbon and no dock: a program with eleven pages has no use for them.
Combo boxes, text fields, scroll bars and the progress bar are egui's own, coloured by the style.

Unit tests (`ui::theme`) check the contrast as said above and in step 4. Meaning is never carried
by colour or by a symbol alone: every badge, status and note has words.

Keyboard: every control except the three window buttons is reached with Tab and shows the focus
ring; dialogs close with Escape. The buttons, check boxes and navigation tiles that `ui::widgets`
and `ui::app` draw themselves report their role, name, state and "disabled" to AccessKit like
egui's own, and react to Space and Enter. Tables are rows of fixed and flexible columns drawn by
`ui::widgets`; a text that does not fit a cell is cut with an ellipsis and shown in full when the
pointer rests on it. Where the full text matters for a decision (registry entries, warnings,
reasons) it is shown on its own wrapped line instead.

**Step 4 (0.3.0), done: symbols, depth and some colour.** The project owner found the window
"ultra clean" and not appealing. The answer stays inside the family's means: its icon set, its
theme tokens, its shapes.

- **Symbols.** One set for the whole window: **Lucide 1.63.0** (ISC), the default icon set of the
  ArtCraft apps. 61 files are committed unchanged under `assets/icons/lucide/` with the set's
  `LICENSE`: 39 from the suite's own copy (`storytold/craft-libs`, `crates/ui-contract/icons/lucide/`
  at the pinned revision), 22 that the suite's copy does not hold from the same upstream release
  (`lucide-icons/lucide`, tag `1.63.0`, the version the suite's `ATTRIBUTION.md` names);
  `ATTRIBUTION.md` lists every file. No file that the suite marks as modelled on another
  product's marks is used, no second set, no symbol font, no brand logo: every browser gets the
  same neutral globe.
- **How they are drawn.** `ui::icons` compiles the files into the program (`include_str!`), reads
  the few SVG elements the set uses (path with lines, curves and arcs, line, circle, rect,
  polyline, ellipse) and draws each symbol as a coverage mask of exactly the pixel size it is
  shown at: the coverage of a pixel comes from its distance to the nearest stroke, which gives the
  set's round ends and joins. A symbol is therefore drawn anew for each size and display scale
  (sharp at 100, 125, 150 and 200 %), never scaled as a picture; the pen keeps the set's weight
  (2 of 24 units) and never gets thinner than 1.25 px or thicker than 2 px at the small sizes.
  The masks are white textures, cached per symbol, size and pen, and tinted with a theme colour
  when painted, so they are right in every theme and in high contrast. No SVG, image or font
  crate was added.
- **Where.** Every navigation entry; every page head; every clean-up category, browser, profile,
  registry group and shortcut group; the main buttons (scan, clean, remove, restore, add files);
  status (safe, review first, needs administrator rights, skipped, done, failed); empty and
  finished states; the groups of Settings and the sections of "About and help"; the note boxes.
  Rows of long lists (files, registry entries, shortcuts, programs) get none: there a symbol
  would not help to find or tell apart.
- **Accessibility.** A symbol beside a text is paint only and has no node in the accessibility
  tree. A button that shows only a symbol (the chevron that opens a file list) has an accessible
  name of its own ("Show the files of <category>") and a tooltip. A status is always symbol and
  word; a locked row is grey, has a lock and says "needs administrator rights".
- **Tiles and tints.** A symbol sits on a softly filled, rounded tile. The page heads, the
  navigation and the key figures use the accent (`accent.text` on `accent.soft`). Categories and
  groups use one of eight tints from the theme's `data.series`, each moved until it reaches the
  theme's text contrast on every surface and on its own tile, the tile being the tint laid thinly
  over the card. Neighbouring categories get different tints where that can be avoided. The same
  tint returns in the segment of the bar that belongs to the row. Locked and never-used things
  get a grey tile.
- **Depth and hierarchy.** Cards have the surface radius and a soft shadow from the theme's
  shadow colour; the card that carries a page's main figure and main button is larger and comes
  first. One main button per page is filled with the accent; the others are outlined.
- **Bars and the ring.** Quick clean shows the share of each line as a quiet bar and all of them
  as arcs of a ring. Disk clean-up shows one segmented bar for all categories and, on the
  coordinator's decision, no bar per row (the sizes there differ by orders of magnitude and the
  bars were dots). Statistics shows one segmented bar per feature and the chart of months.
- **Quiet movement.** The ring closes and the freed amount counts up once when a result arrives,
  the chart's bars rise once when the page opens, progress shows a turning mark, and egui's own
  short fades on hover and on opening apply. All of it stops when Windows' "Animation effects"
  are off (`engine::win::sys::animation_effects`, `SPI_GETCLIENTAREAANIMATION`, asked once a
  second) or the suite's choice asks for reduced motion (`theme::motion_allowed`): then everything
  is drawn settled and the turning mark is a still symbol. Tests and page renders never ask
  Windows: they give the answers themselves (`Theming::fixed_windows`, `forced_motion`,
  `forced_contrast`). Movement only changes what is painted; every control works from
  the first frame, and nothing waits for it.
- **High contrast.** The tints are moved until they reach 7:1; in the dark high-contrast form of
  the default theme that leaves all of them white, and in the light one very dark. The tiles
  get an outline there. Categories are then told apart by symbol and name alone, which is what
  the high-contrast form asks for.
- **What it does not do.** No score, no judgement of the PC's state, no alarm colour for harmless
  files (amber stands for "review first" and "skipped", red only for permanent deletion and
  failures), no count-down, no figure that is not a measured size or count.

Colours of step 4 in the default theme (read from the tokens at run time; printed by
`cargo test --lib show_the_tints -- --ignored --nocapture`):

| Role | Light: symbol on tile | Dark: symbol on tile |
|---|---|---|
| Accent tile (page heads, navigation, key figures) | `#246B5E` on `#DDF5EF` | `#9FE5D5` on `#122F29` |
| Tint 0 | `#B03E3C` on `#F6E7E6` | `#FFCBC5` on `#705250` |
| Tint 1 | `#8F5900` on `#F2EBDD` | `#FFCF97` on `#6A573B` |
| Tint 2 | `#636A00` on `#ECEEDD` | `#D2E062` on `#5C5F3E` |
| Tint 3 | `#00744B` on `#DDEFE9` | `#69F0AE` on `#406354` |
| Tint 4 | `#00707A` on `#DDEFF0` | `#5AEAFA` on `#346165` |
| Tint 5 | `#0067B4` on `#E0EDF8` | `#B8DBFF` on `#485D72` |
| Tint 6 | `#7252B6` on `#EEEAF7` | `#DBD1FF` on `#5E5771` |
| Tint 7 | `#A04186` on `#F4E7F0` | `#FFC7EB` on `#6B5263` |
| Chart: running month, earlier months | `#246B5E`, `#6D9C94` | `#9FE5D5`, `#81B0A5` |
| Lines between rows (`line.divider`, raised to 1.25:1 on card and page) | `#D6D6D6` | `#363636` |

Tests of step 4 (`ui::theme`): `the_tints_of_tiles_and_bars_are_readable_in_every_built_in_theme`
checks, for all built-in themes, both modes and both contrasts, that each tint reaches the text
minimum (4.5:1, 7:1 in high contrast) on its tile, on the card, the page, raised surfaces and the
navigation, that the accent reads on its soft fill, that the chart's bars reach 3:1 against the
card, and that in the standard form no two tints are the same colour. Writing it found two real
faults, which were fixed in the palette and not in the test: the chart's bars in the plain button
accent reached only 2.1:1 on the dark card (they now use `accent.text` and a quieter step that
keeps 3:1), and in dark high contrast a white symbol on its tile reached 6.9:1 (the tile is laid
thinner in the high-contrast form). `the_lines_between_rows_can_be_seen` checks the divider.

The check mark of a check box, the window buttons, the sort triangle, the ring, the bars and the
chart are drawn by code; everything else that looks like a symbol is a Lucide file.

## 5. Translations

- Library: ArtCraft's `craft-i18n`, with `craft-i18n-build` in `build.rs`, both from
  `https://github.com/storytold/craft-libs`. **The revision is
  `28899c898fd68a822e882e3628b60bd774f0a7bc`, not `a9949872…` as first planned:** the earlier
  revision has no `crates/i18n-build` and no `@msg` rows, which this program needs. One revision is
  used for both crates. No fallback lookup was needed.
- English is the source text and the key. The app's own catalogue is `i18n/de/cleancraft.tsv`
  (German). `build.rs` embeds it with `Catalogs::new("cleancraft").app_dir("i18n")`. With
  `CRAFT_I18N_DIR` unset, which is the normal case locally and on a GitHub runner, only this
  catalogue is embedded and the build needs nothing else.
- Language setting (`settings.language`): automatic (the language of Windows, German if Windows is
  German, otherwise English), English, German. A change applies at once.
- Every text goes through `ui::i18n`:
  - `tr("…")` for a fixed text, also for the engine's `&'static str` constants and `label()`,
    `note()`, `title()`, `reason()`, `text()`, `ui_name()` results;
  - `trf("… {name} …", …)` for a text with values;
  - `trn(n, "one", "other")` for a text with a count (`@plural` rows);
  - `engine_text(…)` for a text the engine composed at run time (`removed`, `failed: 5`,
    `Points to <path>, which does not exist`). These are matched against the `@msg` rows: an exact
    row, or a template whose captured values are translated in turn.
  - `ui::texts` holds the few cases that are taken apart by code instead: an engine error (matched
    on the `EngineError` variant), the browser lines of the quick clean ("<browser> cache —
    <profile>"), the name of a browser added by folder ("Browser in <folder>"), the 32-bit note of
    a registry key and the name of the unnamed registry value.
- Not translated on purpose: paths, registry keys, file names, program names, site names, the
  names "English" and "Deutsch", the product name, and error messages that Windows itself returns
  (they are already in the language of Windows). The embedded third-party and asset lists are
  English documents; the page says so.
- Numbers, sizes and dates follow the region of Windows (`craft-i18n`'s formats).
- German was written from the meaning of the English text, formal ("Sie"), with the terms Windows
  uses in German (Papierkorb, Registrierung, Verknüpfung, Wiederherstellungspunkt,
  Datenträgerbereinigung, Startmenü, „Senden an“). The undo centre is called „Rückgängig machen“.
- Tests (`tests/catalogue.rs`, no window needed): the sources under `src/ui` are read for the
  literal arguments of `tr`, `trf` and `trn`; each must have a German row, as must every fixed
  engine text (`ui::texts::static_engine_texts`) and every composed engine text
  (`ui::texts::sample_engine_texts`). `craft-i18n`'s own check of the catalogue must report no
  problem. When a row is missing, the failure lists the rows to add.

## 6. Own choices where the spec is silent

| Choice | Reason |
|---|---|
| "Delete all CleanCraft data…" lives on "About and help"; the same button in Settings leads there. | F-07 asks for the function, not for a place. One dialog, next to the description of what is kept. |
| The A-01 sentence uses plural forms ("1 day has passed", "7 days have passed"). | The spec's sentence is written for several days; with the interval 1 it would be wrong grammar. |
| Quick clean puts the reason of a grey line under its title instead of in the size column. | The reason names the browser and can be long, especially in German. |
| Registry entries are blocks with wrapped lines, not table rows. | Keys and paths must be readable in full before something is ticked. |
| Per-item shredder warnings are shown in full under each item. | 8.3 asks for the warnings per item; a cut text would hide them. |
| After a shredder run, an item leaves the list when its file was shredded or, for a folder, when the folder no longer exists (M-26 removes it after its files). What was refused or failed stays. | A folder has no line of its own in the report; without this it stayed on the list with 0 bytes. |
| The shredder confirmation shows "This cannot be undone. There is no backup." once; the general no-undo note is not repeated there. | Both sentences begin alike; the spec fixes the first for this dialog. |
| Lists show at most 1,000 rows and then "and N more". | The window stays responsive; the totals always cover everything. |
| Statistics month labels are `MM/YY`. | Short and the same in both languages. |
| The source address is plain text that can be selected, not a link. | The program opens no URL and starts no browser. |
| The shredder page follows the spec: its information box holds three sentences (`shredder::LIMITS_SUMMARY`) and a link "Read all limits in “About and help”". The first version showed all five limits texts there. | Section 8 asks for a three-sentence summary on the page and the full text in Help. The five texts stay in "About and help", unchanged. |
| The hint about administrator rights is a line of text under the lists that have grey rows (disk clean-up, quick clean details, registry, shortcuts) and the hover text of the badge in the bar at the top. It names the Start menu entry of the installed version first and "Run as administrator" second. | A hint that exists only as a tooltip cannot be read by keyboard. The Start menu entry is the simple way from 0.3.0 on. |
| Programs, with administrator rights: the reason why most rows are locked stands once in a card above the list, the locked rows carry a lock instead of the sentence, and "Can be started here (n)" filters to the rows that can be started. No link or button leads to Windows' settings; the way is described in words. | Six identical sentences hid the rows that work. A link would start another program from an elevated process, which the process rules forbid. |
| Shredder, with administrator rights: no invitation to drag and drop; "Add files…" is the main button and the empty list explains why dragging does not work. With standard rights the invitation stays. | Windows does not deliver a drop from a window with standard rights to one with administrator rights; inviting to it would promise something that fails silently. |
| The file list of a category opens with a chevron button at the end of the row (named "Show the files of <category>"), not by a click on the whole row. | The row already holds a check box; a row that also opens on click is unclear for keyboard and screen reader. The coordinator left this optional. |
| Quick clean offers no "Clean now" when the scan found nothing; it says "Nothing to clean" with a check mark. | A button "Clean now — 0 bytes" promises something that does not happen. What is ticked and what is confirmed is unchanged. |
| Tints tell categories apart but mean nothing by themselves; "safe" and "review first" stay with their badge (symbol and word). | Colour is never the only carrier of a meaning. |
| Disk clean-up has no share bar per row. | Decided by the coordinator after the design sample: with sizes from kilobytes to hundreds of megabytes the bars were dots. |
| While CleanCraft runs with administrator rights, the undo centre shows the backup folder's path (selectable) and "Copy folder path" instead of "Open folder". | File Explorer would be started elevated; the clipboard starts nothing. |
| The note "No .reg file was written: …" (R-22 while elevated) is shown once above the registry result instead of on every row. | It is the same sentence for every deleted key and does not fit the result column. |
| Every control has an accessible name of its own. A button or check box that repeats per row carries the row's name ("Uninstall Example Notes 3.2.1…", "Remove Demo:\… from the list", "Cache — Example Browser, Default", "Show the files of Temporary files"); the visible text stays short. | A screen reader or a keyboard user must be able to tell the rows apart. |
| A confirmation dialog opens with the focus on "Cancel"; Tab stays inside the dialog; Esc or "Cancel" closes it and the focus returns to the control that opened it. | The safe answer is the default, and the keyboard user is put back where they were. |
| "Open folder" (undo centre) starts `explorer.exe` from the Windows folder by its full path, with the backup folder as the only argument. | ArtCraft's process rule: system programs by full path, no shell. |
| Start-up failures (no graphics driver, data folder not found) are shown in a Windows message box. | There is no console. |
| A failure to remove the demo fixture is reported in a message box that names the folder prefix. | Nothing is left behind silently. |

## 7. Demo mode

`cleancraft --demo` runs the whole interface against invented data, so that the window can be shown
and tested without reading or changing the PC.

- `engine::demo::DemoFixture::create` builds, inside a new folder `cleancraft-demo-<random>` in the
  temporary folder: invented temporary files, error reports, crash dumps and package caches with
  suitable ages; two Chromium-style browser data folders with profiles and SQLite databases, one
  of them marked as running; shortcuts with missing targets; sample files for the shredder; a data
  folder with invented statistics and settings. For the registry and program lists it creates the
  throw-away subtree `HKCU\Software\CleanCraftDemo\<random>`, which stands in for the three
  registry roots.
- `System::demo` builds the same environments as production from these roots. What cannot be a
  folder is replaced by in-memory stand-ins: recycle bin, internet cache, services, Windows
  Installer data, restore points. The stand-in launcher starts no program: "Uninstall…" only
  shows "uninstaller running" for a few seconds.
- Nothing outside the fixture is read for display or changed: the shredder refuses every path
  outside the fixture, the Windows pickers are replaced by "Add the demo files" (a picker would
  show the PC), "Open folder" and "Add a browser folder…" are disabled, and dropped files from
  outside are refused.
- The bar at the top carries the badge "Demo data" and a banner says that everything is invented. The
  fixture folder is shown as `Demo:` in every path.
- On exit the folder (only a folder with the fixture's marker file) and the registry subtree (only
  below `Software\CleanCraftDemo\`) are removed.
- If the process is ended by force, both are left behind. The next `cleancraft --demo` removes
  them before it creates its own fixture (`engine::demo::remove_stale`). The sweep deletes only
  what carries CleanCraft's own demo pattern: a plain folder directly in the temporary folder that
  is named `cleancraft-demo-` plus 16 hex digits and holds the marker file
  `cleancraft-demo-fixture.txt`, and a key directly below `HKCU\Software\CleanCraftDemo` that is
  named with 16 hex digits. A demo that is still running holds its file
  `cleancraft-demo-in-use.lock` open without sharing; such a fixture and its key are left alone,
  so two demo windows can be open at once. Nothing else in the temporary folder or the registry is
  looked at or changed.
- The two demo browsers are called "Example Browser" and "Sample Browser". They are not a special
  case in the interface: the list of Chromium-family browsers the engine looks for is data
  (`BrowserEnv::chromium_browsers`), and the demo system passes these two names with folders of
  the fixture where production passes the built-in list of the spec. Detection, profiles, rows and
  cleaning run through the same code.
- Two invented repositories in the demo profile, built with `gix`, carry worktrees of Claude Code,
  Cursor and Codex: two that can be removed, an empty leftover, one with a new file and one that
  was just used. No Git settings of the real PC are read.
- One demo program ("Sample Archiver") has an uninstall command that runs through `rundll32.exe`,
  one has an uninstaller that no longer exists and one is marked as not removable, so the page
  shows each kind of disabled row. One ("Demo Planner", from 0.3.0) is an invented Windows
  Installer product: its uninstall key is named by the invented product code
  `demo::DEMO_PRODUCT_CODE`, which the stand-in for Windows Installer knows, so the demo has a row
  that can be started while it shows the state with administrator rights. Windows Installer
  itself is never asked, and "Uninstall…" starts nothing in the demo.
- All names are invented and obviously so (Example Browser, Sample Studio, Demo Tool, example.com
  and the reserved `.test`, `.invalid` domains).

## 8. Page renders

```text
cargo run --example render_pages -- <folder> [en|de] [light|dark] [primary|all|standard-rights] [standard|high]
```

`examples/render_pages.rs` creates a demo fixture, runs the same `App` in an `egui_kittest`
harness, drives it through the pages (scan, tick, open dialogs, run the demo actions) and renders
each frame with wgpu into a texture, 1280 x 800 at scale 1. No window is opened and the screen is
not captured. `primary` writes one picture per page; `all` adds dialogs, results, empty and
nothing-found states and the lower parts of long pages (45 pictures). Both show the interface as
it is when CleanCraft was started with administrator rights, the usual state of the installed
version (the demo system only says so to the interface; nothing runs elevated).
`standard-rights` writes eight pictures of what differs with standard rights: the badge, the
grey rows with their hint, the programs page without its card, the shredder's invitation to drag
files, the undo centre with "Open folder". `high` draws the high-contrast variant of the theme.
Nothing moves in the pictures: every figure and bar is drawn settled. The numbers and dates
are written the way the picture's language writes them, whatever the region of the PC. The
pictures show the window with CleanCraft's own title bar, whatever the settings say, and the
suite's default theme, whatever the ArtCraft apps on the PC are set to.

With `primary`, every picture is also written as `<name>.jpg` in the form ArtCraft's catalogue
takes: 1200 x 750 px, no metadata (the encoder writes the JFIF header and the picture, nothing
else), and the best quality that stays under 150 KB (never below quality 70). The JPEG is the same
frame drawn again at 0.9375 pixels per point, not a scaled copy of the PNG, so its text is as
sharp as that size allows.

`store/shots/` holds the English, light, `primary` set: 12 PNG and 12 JPEG pictures. They show the
demo banner, because they are made from demo data, and the state with administrator rights.

The renders need a graphics adapter (a software adapter is enough) and are therefore an example,
not a test: `cargo test` renders nothing.

## 9. Build

- `build.rs`: the `asInvoker` manifest (unchanged), the icon and version information through
  `winresource` (ProductName "CleanCraft", CompanyName "simplest-circuits", version from
  `Cargo.toml`, LegalCopyright "The CleanCraft authors. MIT OR Apache-2.0."), and the catalogue.
  `winresource` needs the resource compiler of the Windows SDK (`rc.exe`), which the GitHub
  `windows-latest` image and a Visual Studio build tools installation provide.
- Icon: a broom and a dustpan, in black ink on cream on a rounded square in CleanCraft's colour
  `#1F7A6B` (the family's manner: an ink drawing on a full tile; corner radius 22 % of the side).
  The motif was the project owner's wish; composition and drawing are the implementer's own.
  `cargo run --example make_icon` draws everything by code and writes `assets/icon.png`
  (512 x 512, about 70 KB), `assets/icon.ico` (16, 24, 32, 48, 64, 256 px) and, in the folder
  layout of the ArtCraft apps,
  `assets/app-icon/hicolor/<size>x<size>/apps/io.github.simplest-circuits.cleancraft.png` for 16,
  24, 32, 48, 64, 128, 256 and 512 px. With a folder as argument it also writes previews (every
  size on a light and a dark ground, and `icon-sheet.png` with all sizes side by side). All files
  are committed. The window and the taskbar use the PNG, the exe the ICO, the bar at the top of
  the window the 32 px file.
  - How it is drawn: the outlines are computed from a few numbers per object (the broom's axis,
    where binding and bristles begin and end, how the bristles spread; the pan's outline as
    points), filled by a scan-line rasteriser at 2048 x 2048 samples and averaged down. The
    shading is ink strokes on a staggered grid: each follows the grain of its part (along the
    stick, down the spreading bristles, into the pan) and is as wide as the tone under it asks
    for, the way an engraving shades. A fixed pseudo-random sequence places them, so every run
    writes the same bytes.
  - Three drawings share the motif: the full one from 128 px up; fewer, bolder strokes at 48 and
    64 px; at 16, 24 and 32 px flat shapes seen a little closer (the stick runs out of the tile
    at the top), shade in the pan in place of strokes, and at 24 and 32 px three bristles that
    stand for all of them.
- `THIRD-PARTY.md`: `cargo run --example third_party` (from `cargo metadata --locked` for
  `x86_64-pc-windows-msvc`); it fails if a licence is not on ArtCraft's allowlist.
- DLL imports of the release exe: `advapi32`, `api-ms-win-core-synch-l1-2-0`, `bcrypt`,
  `bcryptprimitives`, `combase`, `comctl32`, `dwmapi`, `dxgi`, `gdi32`, `imm32`, `kernel32`, `msi`,
  `ntdll`, `ole32`, `oleaut32`, `opengl32`, `rstrtmgr`, `secur32`, `setupapi`, `shell32`,
  `shlwapi`, `uiautomationcore`, `user32`, `uxtheme` — all Windows system libraries (`comctl32`
  came with `craft-window`, which subclasses the window to answer the hit test). No `ws2_32`,
  `winhttp`, `wininet`, `schannel` or `srclient` import, and no HTTP, TLS or socket crate in the
  dependency graph; `wininet` and `srclient` are loaded by the engine at call time as before.
  The renderer loads the graphics libraries of the system at run time (`d3d12.dll`, or
  `vulkan-1.dll` if a Vulkan driver is installed).
- Lints: the library and the binary deny `clippy::unwrap_used`, `expect_used`, `panic`,
  `unreachable`, `todo` and `unimplemented` outside tests.

## 10. Administrator rights and starting programs

Decided by the spec owner for 0.2.0: ArtCraft's `standards/processes.md` wins over the spec (see
"Amendments decided by the spec owner for 0.2.0" at the end of `docs/spec.md`).

- **Usually with administrator rights, from 0.3.0 on.** The project owner asked that the
  application start as administrator by default. The spec owner decided how: the installer's
  Start menu entry asks Windows to start CleanCraft as administrator (packaging, outside this
  crate). The program does not change: the executable keeps its `asInvoker` manifest, and started
  from the ArtCraft Launcher or as the portable copy it runs with standard rights. Both states
  are designed; the one with administrator rights is treated as the normal one: its badge is
  quiet, the pages are laid out for it (Programs, Data shredder), and the page renders and the
  store pictures show it.
- **CleanCraft never elevates itself.** There is no "Restart as administrator", no
  `ShellExecuteExW`, no verb `runas` anywhere in the program. The bar at the top says whether CleanCraft
  runs with standard or administrator rights. With standard rights, rows that need administrator
  rights stay grey with a lock and "needs administrator rights" (G-07), and the hint reads:
  "CleanCraft never asks for administrator rights itself. Rows marked “needs administrator rights”
  are left alone. To include them, close CleanCraft and start it again from the Start menu entry
  of the installed version, which starts it with administrator rights, or with “Run as
  administrator” from the right-click menu of its icon."
- **Rule 1, script hosts.** An uninstall command whose program is `powershell.exe`, `pwsh.exe`,
  `cmd.exe`, `wscript.exe`, `cscript.exe`, `mshta.exe`, `rundll32.exe` or `regsvr32.exe` is never
  started. The row is disabled and says "Not started: the uninstall command of this entry runs
  through <program>, and CleanCraft does not start script hosts or program loaders. To remove this
  program, use Windows Settings > Apps > Installed apps."
- **Rule 2, nothing encoded.** CleanCraft builds no encoded command line, and an uninstall command
  that carries an `-EncodedCommand` switch is not started.
- **Rule 3, elevation of other programs.** An uninstaller for which Windows reports that elevation
  is required is not started; the row says so and points to Windows Settings. While CleanCraft
  itself runs with administrator rights it starts nothing except
  `msiexec.exe`: other uninstallers are disabled (the Programs page gives the reason once and
  describes the way through Windows' settings in words), "Open folder" is replaced by the
  path and "Copy folder path", and the `reg.exe` export of R-22 is skipped with a note in the
  result. The JSON backup is written and read back first as always, and restore works from it.
- **Rule 4, full paths.** The only programs CleanCraft starts are a program's own uninstaller (an
  existing file on a drive-letter path, P-05), `msiexec.exe` and `reg.exe` from `FOLDERID_System`
  and `explorer.exe` from `FOLDERID_Windows`, each by its full path with `CreateProcessW`. Nothing
  is looked up by name. This was already so before the decision.
- **Rule 5, hidden windows.** Only `reg.exe export` runs with `CREATE_NO_WINDOW`; what it did is
  shown in the registry result and in the undo centre. This was already so before the decision.

The demo can show the state with administrator rights without having them: `System::elevated` is
a field, and the render example (every set except `standard-rights`) and the accessibility tests
set it on a demo system. `cleancraft --demo` itself shows the state the process really has.

## 11. Tests

`cargo test` needs no window, no GPU and no desktop session:

- `src/ui/**` unit tests: translation layer; the look (text is readable in every built-in theme
  of the suite, both modes and both contrasts; the tints of tiles and bars and the chart's
  colours likewise; the lines between rows can be seen; the documented accent colours are the
  resolved ones; the theme setting picks light or dark; Windows' "Animation effects", on and
  off, reach the palette and egui's easing and change nothing else; a forced answer wins over
  Windows; the suite's motion choice; a contrast theme of Windows gives the high-contrast look.
  These tests give Windows' answers themselves, see "What the tests do not read from the PC"
  below); the symbols (every committed file is
  read and draws something, no two symbols share a file, the path reader knows the short forms
  and arcs, the pen stays between its limits); the title bar (what the bar answers to Windows'
  hit test: move, the three buttons, a control inside the bar, the edges and corners, nothing
  while maximized or with the system title bar; the frame the setting picks); column layout, worker
  (progress, result, cancel; the window is woken when the result is there, and also when a worker
  ends without one), demo alias, sorting and search of the program list, shredder list
  logic, undo selection, chart scaling, the helpers of `ui::texts`.
- `tests/catalogue.rs`: every text has a German row (section 5).
- `tests/interface_logic.rs`: builds the demo fixture, runs the read-only scans and checks what
  the pages tick at the start and what a confirmation may contain: quick clean (Q-01, Q-03), disk
  clean-up (only safe and ready rows; rows that need administrator rights are never selected),
  browsers (only the cache; never a running browser), registry and shortcuts (nothing ticked;
  entries that need elevation are never passed on without it). It also checks that the fixture
  and its registry subtree are gone afterwards.
- `tests/accessibility.rs`: runs the real `App` on a demo fixture in an `egui_kittest` harness
  **without rendering** (no `wgpu()` renderer is set and `render()` is never called; kittest's
  default renderer creates a graphics device only when a picture is asked for, so the tests need
  no GPU) and reads the accessibility tree that a screen reader would get.
  - `every_control_has_a_name_of_its_own_in_both_languages` walks through every page and state
    the render example shows (about 40 stops, more than 600 controls), in English and German, and
    fails for a control without a name, for two controls of the same kind with the same name at
    one stop, and for a name that is still English in the German walk (data of the fixture such
    as paths, registry keys and the invented browser names excepted).
  - `rows_carry_their_names_into_the_names_of_their_buttons` checks the per-row names.
  - `started_with_administrator_rights_the_interface_starts_no_program`: with `elevated` set, no
    control mentions a restart; of the seven uninstall buttons exactly one is enabled, that of
    the invented Windows Installer product; the engine's sentence and the way through Windows'
    settings are shown, and no control leads there; "Can be started here (1)" leaves that one
    row; the shredder does not invite to drag files; the registry result carries the R-22 note,
    and the undo centre offers "Copy folder path" and no "Open folder".
  - `the_title_bar_has_named_window_buttons_that_are_no_tab_stops`: the bar carries "Minimize",
    "Maximize" and "Close window" as named buttons and keeps the account and the rights badge of
    G-04; forty presses of Tab reach the navigation and the page but never a window button; the
    setting "Use system title bar" is reached by Tab, Space turns it on, the window buttons are
    gone (Windows draws them then) and the bar keeps what G-04 asks for; Space again brings them
    back.
  - `quick_clean_by_keyboard_only`: Tab to "Scan", Enter, Tab to "Clean now — <size>", Space; the
    sample file exists after the scan and is gone after the clean; the result is closed by
    keyboard.
  - `disk_clean_up_by_keyboard_up_to_the_confirmation`: Tab and Enter to the page, the scan and
    "Clean selected"; the dialog opens with the focus on "Cancel", Tab stays inside it, Esc closes
    it, the focus is back on the opener, nothing was removed; the same again with Enter on
    "Cancel".
  - Tasks that end while another page is open (G-21; section 3), on demo data:
    `a_scan_that_ends_while_another_page_is_open_frees_the_other_pages` starts the disk scan and
    leaves the page in the same frame, waits without opening any page, finds "Scan" of the
    shortcuts page usable and uses it by keyboard, and on return finds the scan's result, no
    dialog, the sample file still there and no run recorded.
    `a_clean_up_that_ends_while_another_page_is_open_is_recorded_once` confirms a disk clean-up
    by keyboard through the usual dialog, leaves in the next frame and changes pages while it
    runs; afterwards the statistics hold exactly one more run (disk clean-up, something removed),
    "Scan" of quick clean is usable, and the disk page shows its result on each of three returns
    without a second record. `a_list_that_is_read_for_a_page_that_was_left_blocks_nothing` does
    the same for the reads the programs page, the undo centre and the shredder start themselves.
    `a_question_of_a_page_that_was_left_waits_on_that_page` starts a registry removal with a
    restore point (demo mode never makes one) and leaves: no dialog on the other page, nothing
    removed, the question is asked on return and "Cancel" leaves scan and ticks as they were.
    Where a task is still running after the first frame on the other page, the tests also check
    that the start button there was greyed out. With the collection of one page taken out of
    `App::collect_finished`, the first of these tests fails (tried once, for the disk page).
  - `cargo test --test accessibility -- --ignored --nocapture` prints the controls of every stop
    for a reader.
  These tests run one at a time (a mutex), because the language and number format of the
  translation layer are process-wide. They switch movement off (`Theming::forced_motion`), so
  that no figure is caught half-way, and they wait until nothing is being read any more
  (`App::busy` and, from 0.3.0, `App::reading`: the dialog "Sites to keep" reads its list on a
  worker thread that `busy` does not count, and a full test run once caught the dialog before
  its list had arrived; and they look once more after a result has laid itself out, because a
  result can start a read of its own, as the undo centre does after a restore). The render
  example waits the same way.
- **What the tests do not read from the PC.** A test must come out the same on the development
  PC and on a GitHub runner (Windows Server, animation effects off, English, UTC). Looked for in
  every test, unit and integration: Windows' "Animation effects" and contrast theme (the theme
  tests and the harness set `Theming::fixed_windows`, so `update` asks nothing; the one read left
  is in `App::new`, before the harness can set anything, and its answer is replaced before the
  first frame is laid out); light or dark (every test names the mode, and a harness context has
  no system theme); language (every test that compares text sets the language; it is kept per
  thread, so tests do not disturb each other); number format (process-wide, so the tests that
  compare formatted numbers set it with `use_region_of` and run one at a time); time zone (dates
  are shown on the user's clock by `i18n::date_time` and `i18n::date`, and no test compares a
  formatted date or groups by local day); display scale (the harness sets 1, the unit tests of
  the symbols and the title bar name their scale). One test depended on the PC and failed on
  the runner: `the_theme_setting_picks_light_or_dark` compared the whole palette while `update`
  asked Windows for its animation effects. It now runs on given answers and compares the whole
  palette, `motion` included, in light, dark and high contrast.
- The engine's tests pass; those of the rules that changed (P-05, R-22) were rewritten for the new
  behaviour, and new ones cover the script hosts, the elevated state, the stale-fixture sweep and
  the reading named for an unquoted command line.

## 12. Not tested

- No removal, clean, shred, uninstall, restore-point or elevation code was run against a real PC.
  The changing actions were run only inside demo fixtures (by the page renders and by the accessibility and logic tests).
- The window itself was opened only with `--demo`, always the release exe, and nothing was
  clicked in it; the pages were looked at through the off-screen renders only. First round: one
  start, closed by a close message. Follow-up round: one start closed by a close message (exit
  code 0, fixture folder and registry key gone); one start ended by force on purpose, which left
  its fixture folder and key behind; and one start after it, which removed that stale fixture at
  start, was closed by a close message and left nothing behind. Pointer and keyboard handling of
  the pickers, drag and drop and the Windows message boxes are therefore untested.
- The production wiring (`System::detect` with the real folders) was not run through the window.
- High-DPI scales other than 1, very small windows (below the minimum of 980 x 620), right-to-left
  languages and screen readers were not tried. The accessibility tree is checked by tests
  (names, focus order of two flows), but no screen reader was run against the window.
- The accessibility tests were run on the development PC, which has a graphics adapter. That they
  need none follows from kittest's source (the renderer is created on the first `render()` call)
  and from the tests never rendering; it was not confirmed on a machine without one.
- CleanCraft was never started with administrator rights. The state with administrator rights,
  the usual one from 0.3.0 on, was only shown and tested through the demo system's `elevated`
  field. That the Start menu entry of the installed version starts CleanCraft as administrator
  is packaging and was not tried here; nor was the fact, given in the brief for this round
  (Windows' User Interface Privilege Isolation), that a window with administrator rights
  receives no files dragged from an Explorer window with standard rights.
- Symbols and design round (0.3.0). The window was not opened in this round at all; every page
  was looked at through the off-screen renders only (scale 1; the symbols' sharpness at 125, 150
  and 200 % follows from drawing them at the exact pixel size and was checked by the unit tests
  of `ui::icons`, not by eye). The movement (ring, counting figure, rising bars, turning mark)
  was never seen moving: the renders and the tests draw everything settled, and only the code
  path "no movement" is exercised by them. That both answers of Windows reach the palette is
  checked by unit tests on given answers; `animation_effects()` itself was not tried against a
  changed Windows setting. Hover states and tooltips (the segments of
  the bars) do not appear in renders.
- "Follow Windows" for language and theme was not tried against a changed Windows setting.
- Icon and window-look round. The release exe was started four times with `--demo` and asked,
  by window messages only (no simulated input, no picture of the screen), what its window answers:
  - Own title bar (the default; two starts, the second with the final build): the window has no Windows frame around it (window size equals
    client size); the hit test answers "caption" on the bar, "maximize button" on the maximize
    button, "client" on the minimize and close buttons (egui handles those), the eight resize
    codes on the edges and corners, "client" on the navigation and the page; maximized, the
    client area is exactly the work area of the screen (the taskbar stays free) and the top edge
    answers "caption"; restored, the size is the old one. Closed by a close message, exit code 0,
    nothing left behind.
  - With `CLEANCRAFT_TITLEBAR=system`: the window has Windows' frame, every point of the client
    area answers "client". Closed by a close message, exit code 0, nothing left behind.
  - The first of the four starts was a mistake of the probe: it took a helper window of the
    process for the main window, so the close message went nowhere and the probe ended its own
    process after 30 s. That left the fixture folder and registry key behind; the next start
    removed them (`demo::remove_stale`), as it is meant to.
  - Not tried, because it needs a hand on the mouse: dragging the window by the bar, the snap
    layouts over the maximize button, resizing by the edges, the double click, the look of the
    window's shadow and corners as Windows draws them, more than one monitor, a display scale
    other than 125 %. Switching "Use system title bar" while the window is open was run in the
    off-screen harness only (the test `the_title_bar_has_named_window_buttons_that_are_no_tab_stops`),
    where no real window changes its frame.
  - The suite-wide theme choice: the real file `%LOCALAPPDATA%\ArtCraft\themes\selection.json`
    was never read by a run made here (every run was a demo, a test or a render, and those use an
    in-memory stand-in). Following a changed choice while the window is open rests on
    `craft-theme-store`'s own tests.
  - The high-contrast variant was rendered (two sets) but not seen with a contrast theme of
    Windows switched on. Themes other than the suite's default were not rendered; the contrast
    test covers their colours, not their look.
- The build was not run on a GitHub runner from here.
