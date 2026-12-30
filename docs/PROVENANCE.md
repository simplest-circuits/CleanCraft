# Provenance of CleanCraft

How this program was made, so that a reviewer can check it against the clean-room rules of the
ArtCraft project (`standards/clean-room.md` in storytold/craft-contrib). A statement that code
is clean-room is not evidence; the evidence is the specification with its sources, the briefs
below and the code itself.

## Version 0.1.0 was withdrawn

The first version, 0.1.0, is no longer in this repository. Its three commits and the tag `v0.1.0`
were public from 27 to 28 December 2026. No release of it was ever published.

On 28 December 2026 the project owner had it removed for good: the repository was deleted and
created again under the same address. Its history now starts with one commit that holds the state
of 0.3.0. The commits between 0.1.0 and 0.3.0 and the published release 0.2.0 went with the old
repository.

It did not meet the clean-room rules. One working session both analysed an installed copy of a
commercial PC tune-up program, including its program files, and wrote the code. Its clean-up
rules, lists and default values followed what that analysis found.

Nothing of 0.1.0's program code, rules, lists, interface texts, icon or pictures is part of
0.2.0. What was carried over is named under "The coordinator" below.

## Version 0.2.0 was written again from nothing

Four agent sessions worked in sequence. Each of the three writing sessions started without any
knowledge of 0.1.0, worked in a new, empty folder, and was told not to open the folder that
held 0.1.0 and its analysis notes.

| Role | What it had | What it wrote |
|---|---|---|
| Specification author | Brief 1; public documentation only | `docs/spec.md`, `docs/sources.md` |
| Engine implementer | Brief 2; the specification and its sources; documentation of the libraries used | `src/engine/`, the tests, `docs/engine-api.md`, `docs/implementation-notes.md` |
| Interface implementer | Brief 3 and its follow-ups 3a to 3d; the documents above; the engine; ArtCraft's public repositories | `src/ui/`, the German texts, the icon, the demo mode, the pictures, `docs/ui-notes.md`, `ATTRIBUTION.md`, `THIRD-PARTY.md` |
| Coordinator | Had seen 0.1.0 and its analysis notes | The briefs, decisions that narrowed the scope, packaging and these documents; no specification, no program code, no interface text |

The briefs are in [`docs/provenance/`](provenance/) as they were given, with the folder paths
of the PC they ran on replaced by placeholders.

### The specification

- Every rule cites one or more sources listed in `docs/sources.md`: mostly Microsoft's
  documentation, also Chromium's and Mozilla's, SQLite's, NIST SP 800-88 and Gutmann's 1996
  paper.
- Where no public source settles a value (an age limit, a default), the value is marked as an
  own choice with a reason (section 15 of the specification).
- Sixteen facts about browser profile files are documented only in the open source code of
  Chromium and Firefox. They are marked as such, with file and revision (section 16).
- The source of other clean-up programs, their rule files and any GPL, LGPL or AGPL code were
  excluded as sources.

### The coordinator

The coordinating session had seen 0.1.0. To keep that knowledge out of 0.2.0 it wrote no
specification, no program code, no interface text and no artwork. What it did contribute:

- **The product description in brief 1**: the list of features at the level of a product
  description (quick clean, disk clean-up, browser clean-up, broken registry entries, broken
  shortcuts, programs, data shredder, undo, statistics, settings) and the areas the
  specification should cover. This list has the same outline as 0.1.0. Every location, mask,
  condition, value and text in the specification was researched by the specification author
  from public sources.
- **Decisions that only remove or narrow**, each recorded in the specification's amendments
  section or in `docs/implementation-notes.md`: no Firefox history or download-history
  cleaning, no Chromium code cache, no Delivery Optimization clean-up, no thumbnail-cache
  clean-up, no clean-up locations among the user's own files, no self-elevation, no elevated
  or script-host uninstallers.
- **Packaging**, carried over from 0.1.0 and edited: the installer definition (`wix/`), the
  release workflow (`.github/`), the licence files, the product name and the repository. These
  contain no clean-up behaviour.
- **These documents**: this file, `README.md` and `store/listing.toml`, and one sentence in
  `ATTRIBUTION.md` (who wrote the German texts).

### The icon and the look

The project owner asked for two things after the first complete build: an icon in the manner of
the ArtCraft apps, and a window that looks like theirs. Brief 3c passes both on.

- **The motif of the icon** was the project owner's wish: a broom and a dustpan. The interface
  implementer first drew a different motif of its own choice (a raccoon); the owner asked for the
  broom and dustpan instead, and the follow-up message in brief 3c passes that on in the owner's
  words. The icon of 0.1.0 also showed a broom (beside a window with a check list). The
  implementer was not shown or told about that icon; composition and drawing are its own, made by
  the code in `examples/make_icon.rs`.
- **The look** uses ArtCraft's public crates `craft-theme`, `craft-theme-store` and
  `craft-window` at one pinned revision, and the typeface Inter. The coordinator compared the two
  committed font files and their licence text with ArtCraft's font repository at the commit named
  in `ATTRIBUTION.md`: the three files are identical to the ones there.
- The coordinator read the parts of `craft-theme-store` that touch the disk: CleanCraft calls
  only functions that read the suite's theme file. The built program imports no networking
  library, and its dependency tree for Windows contains no HTTP, TLS or socket crate.

### What was checked, and what was not

- The coordinator rebuilt the program and ran its tests, lints and format check after each
  stage, and searched the code for network use, for `unsafe` outside `src/engine/win/` and for
  the names of other products.
- The coordinator compared 0.2.0 with 0.1.0 by script. Since 0.1.0 was removed, a reader
  can no longer repeat this comparison, or the one for 0.3.0 below, from this repository. Of the
  518 German interface texts of 0.2.0, 30 are identical to a text literal in 0.1.0's source. They are 29 different texts, listed here in
  full: Abbrechen, Auswahl bereinigen, Automatische Bereinigung, Cache, Cookies, Dateien zum
  Schreddern auswählen, Details anzeigen, Einstellungen, Eintrag, Einträge, Entfernen, Erneut
  scannen, Fertig, Größe, Hinzufügen, Installiert am, Maximieren, Minimieren, Name, Ordner zum
  Schreddern auswählen, Papierkorb, Programme, Registrierung, Registrierungseinträge, Rückgängig
  machen, Schließen, Schreddern, Verkleinern, Verknüpfungen. Three of them are page names in
  both versions: "Programme", "Einstellungen" and "Rückgängig machen". "Maximieren",
  "Minimieren" and "Verkleinern" are the names of the window buttons, which 0.1.0 also drew
  itself.
- Of about 6,960 distinct code lines of 40 characters or more in 0.2.0 (comments left out), 9
  are identical to a line of 0.1.0: three `use` lines of the standard library and the `windows`
  crate, one Windows error-code constant, one lint attribute and four calls of the interface
  library.
- The separation between the sessions was by instruction, not by a technical barrier: all four
  ran on the same PC. Each writing session reported that it opened nothing outside its folder.
  That report was not independently verified.
- The writing sessions are language models. They were told not to use remembered knowledge of
  any product's internals and to put in no fact without a public source; the citations in the
  specification are the check on that.

## Version 0.3.0: symbols, a new design and the Start menu entry

The project owner found 0.2.0 too plain and asked for symbols and a more appealing window, and
for a start as administrator by default. The same interface implementer did the program's part,
under the same rules; brief 3d and its follow-up messages are in `docs/provenance/`.

- **The symbols** are 61 unmodified files of Lucide 1.63.0 (ISC licence), the default symbol set
  of the ArtCraft suite. 39 are byte-identical to the copies in craft-libs at the pinned revision
  (checked by the coordinator); the other 22 are, by the implementer's report, identical to
  Lucide's tag `1.63.0`.
- **The engine** changed in two places only: it reads whether Windows' animation effects are
  turned on, and the demo mode has one more invented program. The coordinator confirmed this by
  comparing the two states of `src/engine/`.
- **The Start menu entry** is packaging and the coordinator's work (`wix/make-shortcut.ps1`). It
  carries the "Run as administrator" flag. The program file still asks for no rights
  (`asInvoker`), and what may run while elevated has not changed.
- **The comparison with 0.1.0 was repeated.** Of 544 German texts, 32 are identical to a text
  literal of 0.1.0. They are the 29 texts listed above, "Temporäre Dateien", which is new in
  0.3.0, and "bereinigt", which was already in 0.2.0 and was missed by the count above. Of about
  7,480 distinct code lines of 40 characters or more, 9 are identical, the same nine as before.

## After version 0.3.0: old worktrees

The project owner asked for a clean-up of the worktrees that sessions of Claude Code, Cursor and
similar tools leave behind. Claude Code wrote section 18 of the specification, the engine module,
the page and the tests in one session. Unlike the parts before, there was no separate
specification writer, implementer and coordinator. The facts come from the pages listed in
`docs/sources.md` under "Git and AI coding tools"; the source of `gix` was read to learn how the
library behaves and when it would start a program. Neither version 0.1.0 nor another clean-up
program was consulted. The comparison with 0.1.0 was not repeated.

## Version 0.4.0: update on request

The project owner asked for a button that gets the newest release from the repository and installs
it, and with that changed the earlier decision that the program contains no network code. Claude
Code wrote section 19 of the specification, the engine modules, the button and the tests in the same
session as the worktrees, under the same rules. An automatic security review of the worktree
feature found three weaknesses; they were corrected before the release (implementation notes,
section 12).

## Assets

Every asset is original and generated by code in this repository, or comes with a library, with
two exceptions: the two Inter font files and their licence text under `assets/fonts/inter/` are
unmodified copies from ArtCraft's font repository (SIL Open Font Licence 1.1), and the symbols
under `assets/icons/lucide/` are unmodified files of Lucide (ISC licence). See `ATTRIBUTION.md`. The pictures show the program's demo mode with invented data.
