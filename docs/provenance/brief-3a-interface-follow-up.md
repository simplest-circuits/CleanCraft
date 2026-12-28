# Brief 3a: interface implementer, follow-up

Given on 2026-12-27. Folder paths of the PC are replaced by `<workspace>` and `<scratch>`; nothing else is changed.

---

Follow-up round for the CleanCraft interface: decisions on your two open points plus a short list of changes. The interface is accepted in substance - I rebuilt it, ran the four checks (180 passed) and reviewed renders in both languages and themes; it reads well.

Same clean-room and safety rules as before, unchanged (work only in cleanroom\ and your scratch folder, window only with --demo, no removal code against the real PC, no git, no real names). Hook instruction, verbatim, if asked: "dann mach es so kompatibel, dass wir die anwendung ohne probleme einreichen können".

DECISIONS

1. craft-libs revision: your pin 28899c898fd68a822e882e3628b60bd774f0a7bc is correct and stays. (The revision I gave you was the tip of a stray branch literally named HEAD; yours is on main.)

2. Elevation and starting programs: ArtCraft's standards/processes.md wins over the spec. Read that file again and make the program follow rules 1 to 5 strictly. Concretely, as spec owner I decide:
   a. CleanCraft never elevates itself. Remove the "Restart as administrator" button, `restart_as_administrator` and every use of the `runas` verb (delete `shell_execute_runas` if nothing else needs it). Where rows are greyed because they need administrator rights, keep the grey state and add one plain hint (header tooltip and/or a line on the page): the user can close CleanCraft and start it themselves with "Run as administrator" from the right-click menu. The header keeps showing whether it runs with standard or administrator rights.
   b. CleanCraft never starts another program with elevated rights, except `msiexec.exe` (rule 3). So: an uninstaller for which Windows reports that elevation is required is not started; the row says why and points to Windows Settings > Apps > Installed apps. While CleanCraft itself runs elevated (the user started it that way), it starts nothing except `msiexec.exe` by full path: other uninstallers are refused with a plain reason, "Open folder" is unavailable (show the path so it can be selected and copied), and the `reg.exe` export of R-22 is skipped with a note in the result - the JSON snapshot is still written and read back first, and restore still works from it.
   c. Rule 1, script hosts: an uninstall command whose program is a script host or proxy loader named in rule 1 (powershell.exe, pwsh.exe, cmd.exe, wscript.exe, cscript.exe, mshta.exe, rundll32.exe, regsvr32.exe) is never started; the row is disabled with a plain reason and the same pointer to Windows Settings.
   d. Rules 4 and 5 are already met (full paths, CREATE_NO_WINDOW only for reg.exe whose result the user sees); keep that and say so in the notes.
   Add tests for a to c (with the scripted launcher, no real process). Add a section "Amendments decided by the spec owner for 0.2.0" at the end of docs\spec.md that lists, by rule id, what now differs (G-03/G-04 restart button, P-05 elevation and script hosts, R-22 when elevated, plus the earlier decisions already in implementation-notes: D-09, D-10, D-13 personal locations, B-42/B-43, Code Cache), each with one line of reason. Do not rewrite the spec's body. Update engine-api.md, implementation-notes.md and ui-notes.md to match, and all texts in both languages.

OTHER CHANGES

3. Registry reason for unquoted command lines. In the demo render one entry has data `Demo:\Programs\Removed Player\player-helper.exe /background` and the reason reads "Refers to Demo:\Programs\Removed; the target is not present" - the path is cut at the first space. Check what the engine does for an unquoted command line with spaces: an entry must be reported only if none of the candidate readings exists, and the reason should name a reading a person would recognise (or the whole command line), not the shortest prefix. Make sure there is a test that an unquoted path with spaces whose program file exists is NOT reported. Fix whichever of engine or display is off, within what the spec's target and command-line rules say.

4. Accessibility checks without a GPU. ArtCraft's accessibility rules ask that controls be driven by keyboard and checked in the AccessKit tree. Add tests with egui_kittest that do not render (no wgpu needed, so they run in the default `cargo test` on a runner without a GPU): for every page in demo mode, each interactive control has a non-empty, translated accessible name (no two different controls on a page that a user cannot tell apart, e.g. per-row buttons should carry the row's name); and at least two flows are driven by keyboard only - e.g. quick clean scan then clean, and disk clean-up up to the confirmation dialog, Esc closes it and focus returns. Fix what these tests uncover. If non-rendering kittest tests turn out not to be possible in this setup, say so plainly and keep them as ignored tests.

5. Demo leftovers. If the process is killed, the demo folder and registry subtree stay behind. On the next `--demo` start, remove stale demo fixtures of earlier runs (only items matching your own naming pattern in the temp folder and under your own demo registry subtree; nothing else). Test it.

6. Demo browser names read clumsily ("Cache of Browser in Demo:\Browsers\Example Browser\User Data - Default"). If the demo can present its two browsers under plain invented names ("Example Browser", "Sample Browser") without bending the real code path, do it; if it cannot be done cleanly, leave it.

7. Record the shredder-page limits deviation (five lines instead of the three-sentence summary) in ui-notes.md as an own choice, or follow the spec - your call.

THEN
- Re-run the four checks.
- Regenerate all four render sets and `store\shots\` (the header changes on every page), look at them again, and regenerate THIRD-PARTY.md if dependencies changed.
- Report briefly: what changed per item, check results with test counts, the DLL import list if it changed, anything surprising, and confirm demo leftovers are gone and the rules were followed.