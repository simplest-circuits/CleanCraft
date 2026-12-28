# Brief 3c: interface implementer, icon and window look

Given on 2026-12-28, after the first public push of 0.2.0 and before its release. The folder placeholders `<scratch>` were already in the message as sent; nothing is changed in the text.

---

New round for the CleanCraft interface: an icon in the manner of ArtCraft's app icons, and a window that looks like the other ArtCraft apps. Your follow-up round is accepted: I rebuilt it, 194 tests pass, lints clean, and that state is now public on the repository's main branch (not released yet, version stays 0.2.0).

The project owner's request, verbatim (German): "die anwendung soll ein typisches artcraft icon bekommen. wir brauchen einen installer, der startmenüeintrag anlegt und das anwendungsfenster soll ähnlich aussehen wie die anderen artcraft anwendungen". In English: the app shall get a typical ArtCraft icon; we need an installer that creates a Start menu entry; the application window shall look similar to the other ArtCraft apps. Quote the German sentence if a hook asks for the user's instruction. The installer is my part (it already creates the Start menu entry from the icon inside cleancraft.exe); parts A and B are yours.

Same rules as before, unchanged: work only in cleanroom\ and your scratch folder <scratch>\ui-work\ (same folders as before); open no sibling folder, no installed build, no real data folder; window only with --demo; no cleaning, removal, shredding, uninstall or restore code against the real PC; no git; no global installs; no real names. Sources: public only, as before; ArtCraft's public repositories are allowed sources. No other clean-up product, no GPL/LGPL/AGPL code.
One more rule, because of last round: if a hook refuses an operation, state the facts it asks for and retry the SAME operation. Do not route the change through another tool or a script file. If the permission system denies something, stop that step and report it to me.

A. ICON IN THE MANNER OF THE FAMILY

Look at the family's icons yourself before designing: storytold/craft-launcher-assets, folder app-icons/ (PNG files, 128 or 256 px) and app-icons/ATTRIBUTION.md, which names each motif; the app repositories keep theirs under assets/app-icon/hicolor/<size>/apps/<bundle>.png. What I saw in four of them, for you to verify: a rounded-square tile in the app's colour, and on it a black-and-cream ink illustration in an engraving or woodcut manner (contour lines and hatching), most often an animal (a kitsune, an owl, a lion, a woodpecker ...), in simpler cases an object (GridCraft: a sheet with a grid).

1. Design CleanCraft's own icon in that manner. It must be original: your own motif and your own drawing. Do not copy, trace or adapt any existing icon (some of the family's artwork is brand material that is not open source: observe the manner, take nothing). No image generator, no downloaded artwork, no fonts. The motif is your choice; an animal fits the family, and it should not be one the family already uses.
2. Drawn by code as now (examples/make_icon.rs), reproducible. Tile in CleanCraft's colour #1F7A6B unless the family's manner calls for a variant of it; say what you chose.
3. It must still read at 16, 24 and 32 px. A simplified drawing for the small sizes is fine, as long as it is recognisably the same motif.
4. Outputs: assets/icon.png (512), assets/icon.ico (16, 24, 32, 48, 64, 256), and the family's layout assets/app-icon/hicolor/<size>x<size>/apps/io.github.simplest-circuits.cleancraft.png for 16, 24, 32, 48, 64, 128, 256 and 512. Window icon and exe icon follow. Update ATTRIBUTION.md and docs/ui-notes.md.
5. Render previews into <scratch>\ui-work\icon\ : every size, on a light and on a dark background, plus one sheet with all sizes side by side. Look at them critically and iterate until the result holds up next to the family's icons. Tell me plainly how close it gets; a code-drawn engraving that looks weak is something I need to know, not something to talk up.

B. A WINDOW THAT LOOKS LIKE THE OTHER ARTCRAFT APPS

Sources: storytold/craft-libs at the revision you already pin (28899c89...): docs/suite-themes.md, docs/color-tokens.md, docs/craft-framework.md, docs/components-index.md, docs/ui-dialogs.md, docs/porting.md, docs/settings-storage.md; crates theme, theme-store, window (its README describes the title-bar rule: the app's own integrated bar by default, with a "Use system title bar" setting), ui and its parts (ui-contract, ui-widgets, ui-patterns, ui-shell, ui-panels), dialogs, settings. The closest relative is the ArtCraft Launcher (storytold/craft-launcher, apps/artcraft-launcher/src): a utility, not a document editor; use it as the model for layout. Published pictures of the apps are in storytold/craft-launcher-assets (folders deckcraft, cadcraft, gridcraft ...).

Two facts I found, for you to check: the craft-libs workspace patches egui, eframe, egui-winit, egui-wgpu and egui_kittest to the fork storytold/egui (rev 3825167f...), while the accepted community app NoteCraft builds on plain egui 0.37 with craft-i18n only. And the umbrella crate craft-ui depends on craft-cloud-ui. Find out what a consumer outside the workspace really needs.

Goal, in this order of priority. How deep you go is your call; tell me which steps you reached and why you stopped where you stopped.
1. Colours, shape, spacing and type come from craft-theme tokens (the built-in suite themes, light and dark, standard and high contrast), mapped onto egui the way the family does it (craft_ui::style if you can use it, your own mapping of the tokens if not). This replaces the hand-made palette in src/ui/theme.rs. CleanCraft keeps its accent colour if the theme model has a place for an app accent. If the family's apps follow a suite-wide theme choice kept in a file (theme-store), follow it too, provided that is a plain local file read.
2. The title bar as craft-window decides: the app's own bar on Windows with the caption buttons, and the "Use system title bar" setting.
3. The family's components and layout where they fit a utility with eleven pages: buttons, check boxes, lists, dialogs, navigation. Do not force a ribbon or a dock onto it; the launcher is the model.

Hard limits:
- No network code in the binary. This is CleanCraft's central promise and it is stated in the README and the store text. Before adopting a crate, check with cargo tree what it pulls in; at the end give me the DLL import list again and confirm there is no ws2_32, winhttp, wininet, schannel, or any HTTP, TLS or socket crate in the release build. If the umbrella craft-ui cannot be had without such code, use its parts directly, or stay with step 1 and 2 through craft-theme and craft-window alone.
- Every licence on ArtCraft's allowlist as before; regenerate THIRD-PARTY.md; if fonts or other assets change, update ATTRIBUTION.md.
- Everything that passes today still passes: the engine tests, the catalogue test (every string through craft-i18n, English and German; translate new strings such as the title-bar setting), and the accessibility tests (names, keyboard, focus in dialogs). Adapt the tests where the structure changes; do not weaken what they assert.
- The elevation and process rules of last round stay exactly as they are. Do not touch the engine unless a change here requires it; say so if it does.
- If the fork of egui is unavoidable for a step, tell me what that means (licence, patch section in Cargo.toml, build time) before building everything on it; you may decide to stop one step earlier instead.

C. SMALL THINGS

- In ATTRIBUTION.md I changed one sentence in the repository copy; apply the same in cleanroom\ATTRIBUTION.md so the two do not drift: the German texts are "Written by the interface implementer (a language-model session, see `docs/PROVENANCE.md`) from the meaning of the English texts." (instead of "Written by hand ...").
- Store pictures: ArtCraft's catalogue takes JPEG files of 1200 x 750 px without metadata, ideally under 150 KB each. Let examples/render_pages.rs also write store\shots\<name>.jpg in that form (keep the PNG files).

CLOSING STEPS, as before: cargo build --release, cargo test, cargo fmt --check, cargo clippy --all-targets -- -D warnings; all four render sets in <scratch>\ui-work\ plus store\shots; look at the pictures in both languages and both themes; demo leftovers gone. Report: which steps of B you reached and what you left out and why; the icon motif, why you chose it, and your honest judgement of it; new and removed dependencies; DLL import list and exe size; test counts; anything refused by a hook or the permission system; what is unverified.

---

## Follow-up message, 28 December 2026: icon motif

Sent to the interface implementer while it was working on this brief, after the
user had seen the first icon draft (a raccoon).

> Change to brief 3c, part A (icon): the user has seen the raccoon and wants a different motif — a broom and a dustpan.
>
> This is the user's own wish, passed on verbatim in meaning: "ein Besen und eine Schaufel wären besser" (a broom and a dustpan would be better). Everything else in part A stays as briefed:
>
> - Same manner as before: rounded-square tile in #1F7A6B, black-and-cream drawing in the engraving/woodcut manner you already developed for the raccoon (hatching, line weight), drawn by your own code in examples/make_icon.rs. The composition is yours: design it yourself from the two objects, do not copy or trace any existing icon, emoji, clip art or photo, and do not look for reference icons of other cleaning programs.
> - It must stay readable small: at 16, 24 and 32 px the two objects must still be recognisable as broom and dustpan (simplify the small sizes if needed, as ArtCraft's own icons do).
> - Same outputs as before: assets/icon.png (512), assets/icon.ico, assets/app-icon/hicolor/<size>x<size>/apps/io.github.simplest-circuits.cleancraft.png for 16…512, and the previews plus icon-sheet.png in your ui-work/icon folder. The raccoon files are replaced, not kept alongside.
> - Update ATTRIBUTION.md, docs/ui-notes.md and anything else that describes the icon (About page text, tests that check the icon, store notes) so that nothing still says raccoon.
>
> Order of work is yours: finish the step you are in, then do the icon before the final renders and store shots, so that every picture showing the icon (title bar, About page, shots) has the new one. Part B (window look) is unchanged. In your closing report, add one line on how the motif came about (user's wish, composition and drawing yours).
