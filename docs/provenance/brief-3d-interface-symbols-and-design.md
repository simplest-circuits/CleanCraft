# Brief 3d: interface implementer, symbols and a more appealing design

Given on 2026-12-28, after the release of 0.2.0. Folder placeholders replace the paths of the PC;
nothing else is changed in the text.

---

New round for the CleanCraft interface: symbols throughout the window, and a design that is pleasant to look at. Round 3c is accepted and released as 0.2.0 (I rebuilt it, 202 tests pass, the installer was tested on the runner).

The project owner's request, verbatim (German): "cleancraft enthält bislang keine icons. die anwendung ist ultra clean und sieht nicht sonderlich ansprechend aus." In English: CleanCraft has no icons so far; the application is ultra clean and does not look particularly appealing. "Icons" here means symbols inside the window, not the program icon. The program icon (broom and dustpan) is approved: do not change it. Quote the German sentence if a hook asks for the user's instruction.

What I see in the current pictures, for you to check: the navigation is text only; every page is a heading, a paragraph and white boxes with rows of text; nothing tells pages or categories apart at a glance; Quick clean, the first thing a user sees, leaves its lower half empty; results and empty states are plain sentences.

A. SYMBOLS

1. Use the icon sets ArtCraft itself ships: storytold/craft-libs at the revision you already pin, crates/ui-contract/icons (icons.toml, ATTRIBUTION.md; Lucide is the suite's default set, ISC; Phosphor is the base set, MIT). One set for the whole window, so the line weight matches; fill gaps from the second set only if it is not visible as a break. If a meaning is missing there, take it from the same upstream set at the version named in that ATTRIBUTION.md, or draw it yourself in the same grid and weight. Leave out files that ATTRIBUTION.md there marks as modelled on another product's marks.
2. Where: every navigation entry; the page headers; every clean-up category, browser, registry group and shortcut group; the main buttons; status (safe, review first, needs administrator rights, skipped, done, failed); empty and finished states; the settings groups. Not every row needs one: a symbol has to help to find or tell apart, not decorate.
3. How they get into the program is your choice (converted at build time to shapes, a small rasteriser, a texture atlas). Sharp at 100 to 200 % scaling, coloured from the theme tokens, correct in all themes and in high contrast. No symbol font from elsewhere, no brand logos: browsers get a neutral symbol, not their mark.
4. Accessibility: a symbol beside a text is decoration and stays out of the accessibility tree; a button that shows only a symbol has a name and a tooltip. Colour or symbol is never the only carrier of a meaning.
5. ATTRIBUTION.md names set, version, licence, source and the files used; ship the licence texts in the repository beside the files.

B. A MORE APPEALING DESIGN

The direction, not a drawing: friendlier, with depth, hierarchy and some colour, still a serious tool and still recognisably a sibling of the ArtCraft apps. Look at the ArtCraft Launcher (storytold/craft-launcher) and the published pictures in storytold/craft-launcher-assets again, this time for how they use colour, size contrast, pictures and grouping. Composition is yours. What I want to see solved:

1. Quick clean as a real start page: the amount that can be freed as the clear centre of the page with a visual (for example a ring or a segmented bar by category), the one main button, the categories with symbol and share, and something useful in the space below (for example the last clean-up and the total freed from the statistics, or entrances to the other pages). Good-looking states for: not scanned yet, scanning, result, nothing found, finished.
2. Page headers with symbol, title and one short sentence, in one consistent form on all pages.
3. Categories and groups that can be told apart at a glance: symbol tile, name, amount, a quiet bar for the share where sizes are compared.
4. Statistics worth looking at: key figures as tiles and a chart in the theme's colours.
5. Colour: the accent does more than the button. Tinted symbol tiles or a small set of category tints are fine if they come from theme tokens, reach the contrast minimum and work in light, dark and high contrast.
6. Quiet movement (progress, a result counting up, hover) if it is cheap; it stops when Windows' "animation effects" are off, and it never delays an action.
7. Density: this must not turn into large empty tiles. Lists with many rows stay compact.

Do not promise more than the program does: no scores, no "your PC is at risk", no red alarm for harmless files, no count-down, no exaggerated gains. That is a rule of the specification and stays one.

C. UNCHANGED RULES

Work only in cleanroom\ and <scratch>\ui-work\; no sibling folder, installed build or real data folder; the window only with --demo; no cleaning, removal, shredding, uninstall, restore or elevation against the real PC; no git; no global installs; no real names; public sources only; no other clean-up product, not even for a look at its screenshots; no GPL-family code. No network code in the binary (give me the DLL import list again). Licences on ArtCraft's allowlist, THIRD-PARTY.md regenerated. Do not touch the engine unless a change here needs it; say so if it does. The order of confirmations, warnings and what is ticked by default stays exactly as it is. New strings through craft-i18n in English and German. Tests are adapted, not weakened. If a hook refuses an operation, state the facts and retry the same operation; if the permission system denies something, stop that step and report it.

Set the version in Cargo.toml to 0.3.0.

D. TWO STAGES

Stage 1, a sample: the navigation with symbols, Quick clean (result and finished state) and Disk clean-up in the new design, each in light and dark, German, 1280 x 800, as PNG in <scratch>\ui-work\design-sample\. Look at them critically and iterate first. Then stop and hand back with the list of pictures, the icon set you chose and the open questions; the full test run is not needed for this stage. I will answer quickly.

Stage 2, after my answer: all pages, all states, then the closing steps as before: release build, tests, fmt, clippy, all render sets, store\shots as PNG and JPEG (1200 x 750, under 150 KB), docs/ui-notes.md, ATTRIBUTION.md, demo leftovers gone, and the report in the form of last time.

---

## Follow-up message, 28 December 2026: administrator rights

Sent to the interface implementer while it was working on this brief.

> Addition to brief 3d: from 0.3.0 on, CleanCraft usually runs with administrator rights; design that state as the normal one.
>
> The project owner's request, verbatim (German): "die anwendung soll auch standard als admin gestartet werden" (the application shall also be started as administrator by default). Decided with the owner: the installer's Start menu entry asks Windows to start CleanCraft as administrator (that is packaging, my part). The program itself does not change: the exe stays `asInvoker`, there is no "Restart as administrator", nothing starts with `runas`, and the process rules stay as they are. Started from the ArtCraft Launcher or as the portable copy it still runs with standard rights, so both states must be right.
>
> What this means for the interface:
> 1. The state with administrator rights is now what most users see. Treat it as the normal case in the design: the badge in the title bar is calm, not a warning. The account stays visible (G-04).
> 2. Programs page: with administrator rights only Windows Installer uninstallers can be started (P-05 as amended; the owner confirmed that this stays). So many rows will be locked. Make that page useful anyway: the reason once and clearly, the way to Windows Settings > Apps > Installed apps in words, and rows that can be started easy to find. No link that starts another program while elevated.
> 3. Shredder: Windows does not deliver files dragged from Explorer (standard rights) to a window with administrator rights. Do not invite to drag and drop in that state; lead with "Add files" and "Add folder". With standard rights, drag and drop stays.
> 4. The hint about grey rows for users with standard rights: mention the Start menu entry of the installed version as the simple way, beside "Run as administrator".
> 5. Look through the other texts and docs/ui-notes.md, docs/implementation-notes.md for sentences that treat standard rights as the usual case, and correct them.
>
> Stage 1 sample: render Quick clean and Disk clean-up with administrator rights (the demo system's `elevated` field, as before; nothing may really run elevated), plus Disk clean-up once with standard rights. Stage 2: the full render set and the store pictures show the state with administrator rights, plus a small set with standard rights.

---

## Follow-up message, 28 December 2026: answer to stage 1

> Stage 1 is accepted: go on with stage 2 as briefed (all pages, all states, then the closing steps). I looked at six of the twelve pictures (light and dark). The project owner is being shown the sample now; if a wish comes back, I pass it on while you work.
>
> Answers to your questions:
> 1. Selected navigation entry: keep the accent-soft fill.
> 2. Category tints from `data.series`: fine, also in dark. Keep the contrast tests honest for them.
> 3. Chevron instead of the text button: keep it. The whole row, outside the check box, may open the list too if that stays clear for keyboard and screen reader.
> 4. Quiet grey with a lock: yes. Amber for "skipped": yes.
> 5. Drop the share bars in the rows of Disk clean-up; they only show dots there. Keep the segmented bar at the top, and make its segments identifiable (a tooltip, and the colour matching the row's tile). Keep the row bars on Quick clean, and elsewhere only where the sizes are of comparable order.
> 6. The read of SPI_GETCLIENTAREAANIMATION in engine::win::sys: agreed. A read only, documented like high_contrast().
> 7. The sentences are yours. One to check against the specification's sources: "Fehlerberichte, die Windows bereits gesendet hat". If an archived report is not necessarily a sent one (reporting may be turned off), say something that is always true.
> 8. Two entrances are enough.
>
> What I noticed, for you to judge:
> - Quick clean before the first scan leaves the lower third empty. Acceptable, but use the room if something useful fits, not decoration.
> - In dark, the dividers between rows almost vanish on the cards. Raise them a little if the tokens allow it.
> - On Disk clean-up the last bar segments are three in the same amber; check that neighbouring categories do not share a tint where that can be avoided.
>
> The brief's part about administrator rights (Programs, Shredder, hint text, documents) belongs to stage 2 as well.

A later message resumed the work after a pause. It agreed to one invented Windows Installer
product in the demo data, so that the Programs page can show a row that can be started with
administrator rights, and otherwise repeated the closing steps.

---

## Follow-up message, 28 December 2026: two fixes before the release

> Stage 2 is accepted; two small fixes before 0.3.0 is released. Version stays 0.3.0, same rules as in brief 3d.
>
> 1. A test depends on the machine. On the GitHub runner (Windows Server, animation effects off) `ui::theme::tests::the_theme_setting_picks_light_or_dark` fails at src\ui\theme.rs:1027: the left palette has `motion: false`, the right `motion: true`, everything else is equal. The program behaves correctly; the test must not read the machine's setting. Fix it without weakening what it checks (light or dark is picked, all colours equal), and look for other tests, new or old, that depend on this Windows setting, on the machine's theme, contrast, language, time zone or display scale. Add a check that both values of the animation setting reach the palette as intended, if there is none.
>
> 2. Your decision point 2, please fix it now: a finished task is collected only while its page is shown, so other pages keep saying "Another task is still running". Finished work should be collected on every frame, whichever page is open, and the page should show its result when the user returns. Prefer one central place over eight copies. Take care that:
>    - anything a page does beyond collecting (the two pages you mentioned: follow-up scans, dialogs, statistics or undo records) happens exactly once and does not open a dialog over another page;
>    - nothing is removed, confirmed or ticked differently than today;
>    - a result is not lost or applied twice when the user switches pages during a scan or a clean-up;
>    - the window repaints when a task ends while another page is open.
>    Add tests on demo data: start a scan, switch the page, let it finish, another page's action is available, return and see the result; the same for one clean-up run.
>
> Then: fmt, clippy, the full test run, release build, docs/ui-notes.md section 3 corrected. New renders only if something visible changed; tell me either way. Run independent steps side by side where they do not share a cargo lock. Report: what changed in which files, test figures, anything unverified.
