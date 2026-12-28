# Brief 2a: engine implementer, follow-up

Given on 2026-12-27. Folder paths of the PC are replaced by `<workspace>` and `<scratch>`; nothing else is changed.

---

Decisions on your three open points, and a small follow-up change to the engine. Thank you for the thorough report; the engine is accepted in substance.

Same rules as before apply unchanged (work only inside cleanroom\, public sources and the spec only, never run removal code against the real PC, no git commands, no real names in reports). If a hook asks for the user's current instruction, it is, verbatim: "dann mach es so kompatibel, dass wir die anwendung ohne probleme einreichen können".

Decisions (they are product decisions of the spec owner and all go in the conservative direction; please record each in docs\implementation-notes.md with its rule id as "decided by the spec owner for 0.2.0"):

1. D-13, personal locations: do not offer them at all. A registered handler is ignored (no row, nothing counted, nothing cleanable) if any of its resolved folders lies inside the user's profile but outside the application-data folders - i.e. exactly the condition that today attaches PERSONAL_LOCATION_NOTE. Reason: CleanCraft must never offer a folder that can hold the user's own files, even unticked and rated "review first". Remove the warning note (or keep the constant only if something still uses it). Also apply the same exclusion when the folder IS the profile root or contains the profile root, if your existing root guard does not already cover that. Add tests: handler with a folder directly in the profile -> no row; handler below local/roaming application data -> row as before.

2. D-10, thumbnail cache: leave the category out of 0.2.0. No row at all rather than a row that always says "location not usable". Remove it from the scan, the quick/automatic paths if referenced, the scan report and the docs; list it under "left out of 0.2.0" next to D-09 with the reason (D-10's search root conflicts with G-10; resolving that needs a spec change with a source).

3. P-05: accepted as you built it. Keep it; just make sure the row text for such a program says plainly why the action is unavailable.

Then:
- Update docs\engine-api.md and docs\implementation-notes.md so they match (category count, known gaps).
- Re-run the four final checks (cargo build --release, cargo test, cargo fmt --check, cargo clippy --all-targets -- -D warnings).
- Do not run another scan of the real PC for this; fixtures are enough.

Keep the change small - no refactoring beyond what these two decisions need. Report back briefly: what changed (files), the four check results with test counts, and anything that surprised you.