# CleanCraft

A PC clean-up program for Windows 10 and 11 that works only on your own PC: no telemetry, no
account, and no network connection unless you press "Update". It shows what it found and removes
only what you tick.

Written in Rust, in English and German. Licence: MIT or Apache-2.0, at your choice.

![Quick clean page](store/shots/quick-clean.png)

![Disk clean-up page](store/shots/disk-clean-up.png)

## What it does

| Page | What it does |
|---|---|
| Quick clean | One scan over the categories rated safe (your own temporary files, archived Windows error reports, browser caches), then one button. You can review every file first. |
| Disk clean-up | Temporary files, error reports, crash and memory dumps, old servicing logs, the Windows Update download cache, caches of a few developer tools, clean-up locations registered with Windows, the recycle bin. Only categories rated safe start ticked. |
| Browser clean-up | Cache, cookies, browsing history and download history of Chromium-family browsers (Chrome, Chromium, Edge, Vivaldi, others by adding their folder); cache and cookies of Firefox. A list of sites whose cookies are kept. Bookmarks and saved passwords are never touched; a running browser is not cleaned. |
| Broken registry entries | Five kinds of entries that point to a file that no longer exists. Nothing is ticked for you; a backup is written and read back before anything is removed. |
| Broken shortcuts | Shortcuts whose target is gone. They are moved into the undo store, not deleted. |
| Old worktrees | Git worktrees that sessions of Claude Code, Cursor, Codex, Windsurf and Grok left behind, with their packages and build output. Offered only if unused for 14 days (adjustable) and if nothing would be lost: no uncommitted work, no commit without a branch, not locked. Files that Git ignores, such as `.env`, are deleted with them. Nothing is ticked for you; branches and chats stay. This cannot be undone. |
| Programs | The programs Windows lists as installed, with a button that starts a program's own uninstaller. |
| Data shredder | Overwrites files before deleting them, with four methods, and says plainly where overwriting does not help (flash storage, snapshots, backups). |
| Undo centre | Restores removed registry entries and shortcuts from their backups. |
| Statistics | What was freed, over time. Numbers only: no file names, paths or site names are kept. |
| Settings | Language, theme, title bar, age limits, default shredder method, optional automatic clean-up when the program is opened. |

## How it looks

CleanCraft is made to sit beside the ArtCraft apps. Colours, shapes, spacing and type sizes come
from ArtCraft's theme model (`craft-theme`), the text is set in Inter, and the bar at the top of
the window is the title bar, as in the ArtCraft apps ("Use system title bar" in the settings gives
the frame back to Windows). The symbols are from Lucide, the default symbol set of the ArtCraft
suite. The buttons, lists and dialogs are CleanCraft's own code drawn with
those theme values; ArtCraft's component library is not used, because it does not build outside
ArtCraft's own workspace.

If ArtCraft apps are installed, CleanCraft follows the theme chosen for them. For that it reads
one file, `%LOCALAPPDATA%\ArtCraft\themes\selection.json`, and never writes to it.

## What it deliberately does not do

- **No network, except for an update you ask for.** Only when you press "Update" at the top of the
  window, CleanCraft asks GitHub for its newest release. If there is one, it is downloaded, checked
  against its SHA-256 sum and installed. It never looks by itself, and it sends nothing about you
  or your PC (GitHub sees your internet address, as every website does).
- **No background service.** It runs only while its window is open.
- **It never raises its own rights.** The program file asks for no administrator rights and has
  no "restart as administrator". The installer's Start menu entry is marked "Run as
  administrator", so Windows asks for your consent each time you start CleanCraft there. Started
  in any other way (the portable copy, the program file itself, another launcher) it runs with
  your account's normal rights, cleans what your account may clean and greys out the rest.
- **With administrator rights it starts no other program** except Windows Installer
  (`msiexec.exe`). Programs with another kind of uninstaller are listed, with the way to remove
  them in Windows Settings.
- **It never offers your own files.** A clean-up location inside your user folder but outside
  the application-data folders (Downloads, for example) is not offered, even if Windows lists it.
  The one exception is the page "Old worktrees", and only for folders that the AI coding tools
  made and that hold no unsaved work.
- **No script hosts.** It never starts PowerShell, `cmd /c` or similar. (One helper of the
  tests creates a directory junction with `cmd /c mklink`; it is compiled only into the tests.)
- **No promises about speed.** Windows does not need its registry cleaned to run well, and the
  registry page says so.

Details and the reasons are in [docs/spec.md](docs/spec.md) and
[docs/implementation-notes.md](docs/implementation-notes.md).

## Install

Download from the [releases page](https://github.com/simplestsoft/CleanCraft/releases):

- `cleancraft-<version>-windows-x64.msi`: installer
- `cleancraft-<version>-windows-x64-portable.zip`: unpack and run `cleancraft.exe`
- `SHA256SUMS.txt`: checksums of the files above

The installer installs for all users into `Program Files\CleanCraft` and adds "CleanCraft" to the
Start menu. That entry starts the program as administrator. The files are not code-signed, so
Windows SmartScreen may warn on first start, and the consent prompt names an unknown publisher.

**Updates.** Press "Update" at the top right. The installed version closes, Windows Installer puts
the new one in place (without administrator rights Windows asks for them), and it opens again. A
portable copy replaces its own program file; close and open it once afterwards. Versions before 0.4.0
have no such button: install the new version over them.

## Try it without touching your PC

```text
cleancraft --demo
```

opens the window on invented demo data in a temporary folder. Nothing on the PC is read for
display or changed, and the folder is removed when the window closes. All pictures in this
repository come from this mode.

## Build

Rust 1.95 or newer with the MSVC toolchain on Windows:

```text
cargo build --release
cargo test
```

`cargo test` needs no window and no GPU, but Git on the search path (the worktree tests build real
repositories). Removal code is tested only against fixtures: temporary
folders, synthetic browser profiles and a throw-away registry subtree of the current user.

Other commands: `cargo run --example make_icon` redraws the icon, `cargo run --example
render_pages` renders the pages off-screen from the demo mode, `cargo run --example third_party`
regenerates `THIRD-PARTY.md`.

## What it stores

Settings, statistics (numbers only), a log and the undo backups, all in
`%LOCALAPPDATA%\CleanCraft`. "Delete all CleanCraft data" on the "About and help" page removes
the folder. Outside that folder it writes nothing of its own, except for an update you ask for; the
theme file of the ArtCraft apps
(see "How it looks") is only read.

## Accessibility

The interface is built with egui and exposes its controls through AccessKit (UI Automation on
Windows). Every action is meant to be reachable by keyboard, in light and dark themes and their
high-contrast forms. The window buttons of the title bar have names for a screen reader. What
is and is not tested is listed in [docs/ui-notes.md](docs/ui-notes.md); it has not been tried
with a screen reader by a person. Reports of barriers are welcome as issues.

## How it was written

CleanCraft was written, from version 0.2.0 on, under the clean-room rules of the ArtCraft project: every rule in
the program comes from public documentation, with its source cited in
[docs/sources.md](docs/sources.md). [docs/PROVENANCE.md](docs/PROVENANCE.md) describes the
process, including an earlier version that was withdrawn.

- `unsafe` code exists only in `src/engine/win/` (the calls into Windows), each block with a
  safety comment. Everything else is compiled with `unsafe` denied.
- Non-test code does not panic: `unwrap`, `expect`, `panic!` and similar are denied by lints.
- Assets are listed in [ATTRIBUTION.md](ATTRIBUTION.md), libraries and their licences in
  [THIRD-PARTY.md](THIRD-PARTY.md).

## Licence

MIT ([LICENSE-MIT](LICENSE-MIT)) or Apache-2.0 ([LICENSE-APACHE](LICENSE-APACHE)), at your
choice.
