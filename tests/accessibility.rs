//! Accessibility checks of the interface in demo mode, without a window
//! and without a GPU: the pages are laid out by egui inside a test harness
//! that is never rendered, and the checks read the accessibility tree that
//! egui hands to screen readers (AccessKit).
//!
//! Checked for every page and state, in English and in German: every
//! control a user can act on has a name, no two controls of a page share
//! one, and the names are in the language of the interface. Two flows are
//! driven with key presses only.
//!
//! The same harness checks what a user sees of the worker threads (G-21):
//! a scan, a clean-up or a list that ends while another page is open is
//! taken by the window all the same, frees the other pages, is recorded
//! once, and its own page shows the result on return.
//!
//! Everything runs against the invented data of `cleancraft --demo` (a
//! temporary folder and a throw-away registry subtree, both removed at the
//! end). The cleaning runs of the flows remove invented files of that
//! fixture and nothing else.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::Utc;
use cleancraft::engine::browser::RowKind;
use cleancraft::engine::demo::{DEMO_BROWSERS, DemoFixture};
use cleancraft::engine::settings::Language;
use cleancraft::engine::stats::RunKind;
use cleancraft::engine::system::System;
use cleancraft::ui::app::{App, Page};
use cleancraft::ui::i18n;
use cleancraft::ui::run::WINDOW_SIZE;
use cleancraft::ui::theme::WindowsLook;
use eframe::egui;
use egui::accessibility::is_input;
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT as _;

/// The way numbers and dates are written is one setting for the whole
/// process, so the tests of this file take turns.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A private parent folder for the fixture.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("cleancraft-a11y-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).expect("test folder");
        Folder(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Empty by now: the fixture inside was taken away first. A folder
        // that is not empty stays, and the test that looks for it fails.
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// The interface on a demo fixture, laid out but never drawn.
struct Demo {
    harness: Harness<'static, App>,
    fixture: DemoFixture,
    folder: Folder,
    _turn: MutexGuard<'static, ()>,
}

impl Demo {
    fn new(language: Language) -> Demo {
        Demo::with(language, false)
    }

    /// `elevated`: the demo behaves as if CleanCraft had been started with
    /// administrator rights (nothing is elevated for real).
    fn with(language: Language, elevated: bool) -> Demo {
        let turn = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let folder = Folder::new();
        let fixture = DemoFixture::create(folder.path(), Utc::now()).expect("fixture");
        let mut system = System::demo(&fixture);
        system.elevated = elevated;
        let system = Arc::new(system);
        i18n::set_language(language);
        i18n::use_region_of(&i18n::language_code());
        let harness = Harness::builder()
            .with_size(WINDOW_SIZE)
            .with_pixels_per_point(1.0)
            // The checks below report more than the built-in one.
            .with_accessibility_check(false)
            .build_eframe(move |context| {
                let mut app = App::new(&context.egui_ctx, system);
                // Not saved: only this session uses it.
                app.shared.settings.settings.language = language;
                app.shared.appearance_changed = true;
                // Nothing moves in the tests: every figure is in its place
                // at once. And no frame depends on the PC the tests run
                // on: Windows is not asked for its contrast theme or its
                // "animation effects".
                app.theming.forced_motion = Some(false);
                app.theming.fixed_windows = Some(WindowsLook {
                    high_contrast: false,
                    animation_effects: false,
                });
                app
            });
        let mut demo = Demo {
            harness,
            fixture,
            folder,
            _turn: turn,
        };
        demo.settle();
        demo
    }

    /// Runs frames until no scan or action is running any more.
    fn settle(&mut self) {
        let started = Instant::now();
        loop {
            self.harness.run_steps(3);
            while self.harness.state().busy() || self.harness.state().reading() {
                assert!(
                    started.elapsed() < Duration::from_secs(120),
                    "a task did not finish within two minutes"
                );
                std::thread::sleep(Duration::from_millis(5));
                self.harness.step();
            }
            self.harness.run_steps(4);
            // A result can start a read of its own (the undo centre lists
            // its backups again after a restore); wait for that too.
            if !(self.harness.state().busy() || self.harness.state().reading()) {
                break;
            }
        }
    }

    fn open(&mut self, page: Page) {
        self.harness.state_mut().open(page);
        self.settle();
    }

    fn act(&mut self, action: impl FnOnce(&mut App, &egui::Ui) + 'static) {
        self.harness.state_mut().defer(action);
        self.settle();
    }

    /// Every control a user can act on: its role, its accessible name (for
    /// a text field without one, its hint) and whether it is greyed out.
    fn controls(&self) -> Vec<Control> {
        self.harness
            .root()
            .children_recursive()
            .map(|node| node.accesskit_node())
            .filter(|node| is_input(node.role()) && !node.is_hidden())
            .filter(|node| !node.data().is_read_only())
            .map(|node| {
                let name = node
                    .label()
                    .filter(|label| !label.trim().is_empty())
                    .or_else(|| node.data().placeholder().map(str::to_owned))
                    .unwrap_or_default();
                Control {
                    role: format!("{:?}", node.role()),
                    name,
                    disabled: node.is_disabled(),
                }
            })
            .collect()
    }

    /// True if a text that contains these words is shown.
    fn shows(&self, text: &str) -> bool {
        self.harness
            .root()
            .children_recursive()
            .map(|node| node.accesskit_node())
            .filter(|node| !node.is_hidden())
            .any(|node| {
                node.label().is_some_and(|label| label.contains(text))
                    || node.value().is_some_and(|value| value.contains(text))
            })
    }

    fn has_control(&self, name: &str) -> bool {
        self.controls().iter().any(|control| control.name == name)
    }

    /// The control with this name that is shown; `None` if there is none
    /// or more than one.
    fn control(&self, name: &str) -> Option<Control> {
        let mut found = self
            .controls()
            .into_iter()
            .filter(|control| control.name == name);
        let first = found.next();
        if found.next().is_some() {
            return None;
        }
        first
    }

    /// True if exactly one control has this name and it can be used.
    fn can_use(&self, name: &str) -> bool {
        self.control(name).is_some_and(|control| !control.disabled)
    }

    /// True if a control whose name starts with these words is shown.
    fn has_control_starting(&self, start: &str) -> bool {
        self.controls()
            .iter()
            .any(|control| control.name.starts_with(start))
    }

    /// The runs in the statistics: the invented ones of the demo data and,
    /// after them, what this session recorded.
    fn runs(&self) -> Vec<(RunKind, u64)> {
        self.harness
            .state()
            .shared
            .stats
            .runs
            .iter()
            .map(|run| (run.kind, run.items_removed))
            .collect()
    }

    /// Does `action` at the start of the next frame and leaves for `to` in
    /// the same frame, without waiting for anything: what `action` started
    /// runs while its own page is not shown, and the page is not drawn
    /// once before it has ended. After that frame, if the task was still
    /// running when the frame was laid out, the start button `blocked` of
    /// the page that is shown now must have been greyed out.
    fn start_and_leave(
        &mut self,
        action: impl FnOnce(&mut App, &egui::Ui) + 'static,
        to: Page,
        blocked: &str,
    ) {
        self.harness.state_mut().defer(move |app, ui| {
            action(app, ui);
            app.open(to);
        });
        self.harness.step();
        // Still running after the frame: then the frame saw it running.
        if self.harness.state().busy() {
            assert_eq!(
                self.control(blocked).map(|control| control.disabled),
                Some(true),
                "“{blocked}” is greyed out while another page's task runs"
            );
        }
    }

    /// The name of the control that has the keyboard focus.
    fn focused(&self) -> Option<String> {
        self.harness
            .root()
            .children_recursive()
            .map(|node| node.accesskit_node())
            .find(|node| node.is_focused() && is_input(node.role()))
            .map(|node| node.label().unwrap_or_default())
    }

    /// One key press, and the frames that follow it.
    fn press(&mut self, key: egui::Key) {
        self.harness.key_press(key);
        self.harness.step();
        self.settle();
    }

    /// Presses Tab until the control whose name `wanted` accepts has the
    /// focus, and returns that name.
    fn tab_to(&mut self, wanted: impl Fn(&str) -> bool) -> String {
        let mut seen = Vec::new();
        for _ in 0..150 {
            self.press(egui::Key::Tab);
            if let Some(name) = self.focused() {
                if wanted(&name) {
                    return name;
                }
                seen.push(name);
            }
        }
        panic!("Tab never reached the control; it went through {seen:?}");
    }

    /// Ends the demo and says whether everything it created is gone.
    fn finish(mut self) -> bool {
        self.harness.state().cancel_all();
        self.settle();
        let removed = self.fixture.remove() && !self.fixture.registry_exists();
        let folder = self.folder.path().to_path_buf();
        drop(self);
        removed && !folder.exists()
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        self.harness.state().cancel_all();
        self.fixture.remove();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Control {
    role: String,
    name: String,
    disabled: bool,
}

/// Walks through the pages and their states, as the page renders do, and
/// calls `seen` at each stop.
fn walk(demo: &mut Demo, seen: &mut dyn FnMut(&str, &Demo)) {
    demo.open(Page::Quick);
    seen("quick clean, start", demo);
    demo.act(|app, ui| app.quick.start_scan(ui, &app.shared));
    seen("quick clean, scanned", demo);
    demo.act(|app, _| {
        app.quick.set_review(true);
        app.quick.expand(0);
    });
    seen("quick clean, review", demo);
    demo.act(|app, _| app.quick.set_review(false));

    demo.open(Page::Disk);
    seen("disk clean-up, start", demo);
    demo.act(|app, ui| app.disk.start_scan(ui, &app.shared));
    seen("disk clean-up, scanned", demo);
    demo.act(|app, _| app.disk.expand(0));
    seen("disk clean-up, files", demo);
    demo.act(|app, _| app.disk.ask_to_clean());
    seen("disk clean-up, confirmation", demo);
    demo.act(|app, _| app.disk.dismiss_dialogs());

    demo.open(Page::Browsers);
    seen("browser clean-up, start", demo);
    demo.act(|app, ui| app.browsers.start_scan(ui, &app.shared));
    seen("browser clean-up, scanned", demo);
    demo.act(|app, _| {
        app.browsers.tick((0, 0, RowKind::Cookies));
        app.browsers.tick((0, 0, RowKind::History));
        app.browsers.ask_to_clean();
    });
    seen("browser clean-up, confirmation", demo);
    demo.act(|app, _| app.browsers.dismiss_dialogs());
    demo.act(|app, ui| app.browsers.open_keep_dialog(ui, &app.shared));
    seen("browser clean-up, sites to keep", demo);
    demo.act(|app, _| app.browsers.dismiss_dialogs());

    demo.open(Page::Registry);
    seen("registry, start", demo);
    demo.act(|app, ui| app.registry.start_scan(ui, &app.shared));
    seen("registry, scanned", demo);
    demo.act(|app, _| {
        app.registry.tick_all(&app.shared);
        app.registry.ask_to_remove();
    });
    seen("registry, confirmation", demo);
    demo.act(|app, ui| {
        app.registry.dismiss_dialogs();
        app.registry.start_removal(ui, &app.shared, false);
    });
    seen("registry, result", demo);

    demo.open(Page::Shortcuts);
    seen("shortcuts, start", demo);
    demo.act(|app, ui| app.shortcuts.start_scan(ui, &app.shared));
    seen("shortcuts, scanned", demo);
    demo.act(|app, _| {
        app.shortcuts.tick_all(&app.shared);
        app.shortcuts.ask_to_remove();
    });
    seen("shortcuts, confirmation", demo);
    demo.act(|app, ui| {
        app.shortcuts.dismiss_dialogs();
        app.shortcuts.start_removal(ui, &app.shared);
    });
    seen("shortcuts, result", demo);

    demo.open(Page::Worktrees);
    seen("worktrees, start", demo);
    demo.act(|app, ui| app.worktrees.start_scan(ui, &app.shared));
    seen("worktrees, scanned", demo);
    demo.act(|app, _| app.worktrees.open_all());
    seen("worktrees, details", demo);
    demo.act(|app, _| {
        app.worktrees.tick_all(true);
        app.worktrees.ask_to_remove();
    });
    seen("worktrees, confirmation", demo);
    demo.act(|app, ui| {
        app.worktrees.dismiss_dialogs();
        app.worktrees.start_removal(ui, &app.shared);
    });
    seen("worktrees, result", demo);

    demo.open(Page::Programs);
    seen("programs", demo);
    demo.act(|app, _| app.programs.ask_about_first());
    seen("programs, confirmation", demo);
    demo.act(|app, _| app.programs.dismiss_dialogs());

    demo.open(Page::Shredder);
    seen("shredder, empty", demo);
    demo.act(|app, _| {
        let samples = app.shared.system.demo_shredder_samples();
        app.shredder.add_paths(&mut app.shared, samples);
    });
    seen("shredder, list", demo);
    demo.act(|app, _| {
        app.shredder.ask_to_shred();
        app.shredder.set_understood(true);
    });
    seen("shredder, confirmation", demo);
    demo.act(|app, ui| {
        app.shredder.dismiss_dialogs();
        app.shredder.start_shred(ui, &app.shared);
    });
    seen("shredder, result", demo);

    // The registry and shortcut removals above left backups.
    demo.open(Page::Undo);
    seen("undo centre, list", demo);
    demo.act(|app, _| app.undo.select_first());
    seen("undo centre, first backup", demo);
    demo.act(|app, _| app.undo.select(1));
    seen("undo centre, second backup", demo);
    demo.act(|app, _| app.undo.ask_to_delete());
    seen("undo centre, delete confirmation", demo);
    demo.act(|app, ui| {
        app.undo.dismiss_dialogs();
        app.undo.start_restore(ui, &app.shared, None);
    });
    seen("undo centre, restored", demo);

    demo.open(Page::Statistics);
    seen("statistics", demo);
    demo.act(|app, _| app.statistics.ask_to_reset());
    seen("statistics, reset confirmation", demo);
    demo.act(|app, _| app.statistics.dismiss_dialogs());

    demo.open(Page::Settings);
    demo.act(|app, _| app.shared.settings.settings.automatic.enabled = true);
    seen("settings", demo);
    demo.act(|app, _| app.shared.settings.settings.automatic.enabled = false);
    demo.act(|app, _| app.settings.ask_to_reset());
    seen("settings, reset confirmation", demo);
    demo.act(|app, _| app.settings.dismiss_dialogs());

    demo.open(Page::About);
    seen("about and help", demo);
    demo.act(|app, _| app.about.ask_to_delete());
    seen("about and help, delete confirmation", demo);
    demo.act(|app, _| app.about.dismiss_dialogs());

    // The cleaning runs empty the fixture, so they come last.
    demo.open(Page::Quick);
    demo.act(|app, ui| app.quick.start_scan(ui, &app.shared));
    demo.act(|app, ui| app.quick.start_clean(ui, &app.shared));
    seen("quick clean, result", demo);

    demo.open(Page::Browsers);
    demo.act(|app, ui| app.browsers.start_scan(ui, &app.shared));
    demo.act(|app, ui| {
        app.browsers.tick((0, 0, RowKind::Cookies));
        app.browsers.tick((0, 0, RowKind::History));
        app.browsers.start_clean(ui, &app.shared);
    });
    seen("browser clean-up, result", demo);

    demo.open(Page::Disk);
    demo.act(|app, ui| app.disk.start_scan(ui, &app.shared));
    demo.act(|app, ui| {
        app.disk.tick_all();
        app.disk.start_clean(ui, &app.shared);
    });
    seen("disk clean-up, result", demo);
}

/// What is wrong with the names of the controls shown right now.
fn name_problems(scene: &str, demo: &Demo) -> Vec<String> {
    let mut problems: Vec<String> = demo
        .harness
        .unnamed_widgets()
        .into_iter()
        .map(|widget| format!("{scene}: a control without a name: {widget}"))
        .collect();
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    for control in demo.controls() {
        *seen.entry((control.role, control.name)).or_default() += 1;
    }
    for ((role, name), times) in seen {
        if times > 1 {
            problems.push(format!(
                "{scene}: {times} controls that cannot be told apart: {role} {name:?}"
            ));
        }
    }
    problems
}

/// Walks through the interface in `language` and returns the controls of
/// every stop, with what is wrong with their names.
fn survey(language: Language) -> (Vec<(String, Vec<Control>)>, Vec<String>) {
    let mut demo = Demo::new(language);
    let mut scenes = Vec::new();
    let mut problems = Vec::new();
    walk(&mut demo, &mut |scene, demo| {
        problems.extend(name_problems(scene, demo));
        scenes.push((scene.to_owned(), demo.controls()));
    });
    assert!(demo.finish(), "the demo fixture is gone afterwards");
    (scenes, problems)
}

/// The parts a composed name is made of ("Cache — Example Browser,
/// Default": what the control is, and the row it belongs to).
fn parts(name: &str) -> impl Iterator<Item = &str> {
    name.split(" — ")
}

/// True for a part of a name that is data of the demo fixture and reads
/// the same in every language: a path, a registry key, the invented names
/// of browsers and profiles, a site.
fn is_demo_data(part: &str) -> bool {
    let fixed = ["Default", "Profile 1"];
    part.starts_with("Demo:")
        || ["HKLM\\", "HKCU\\", "HKCR\\"]
            .iter()
            .any(|hive| part.starts_with(hive))
        || part
            .split(", ")
            .all(|piece| DEMO_BROWSERS.contains(&piece) || fixed.contains(&piece))
}

#[test]
fn every_control_has_a_name_of_its_own_in_both_languages() {
    let (english, english_problems) = survey(Language::En);
    let (german, german_problems) = survey(Language::De);
    let problems: Vec<String> = english_problems
        .iter()
        .map(|problem| format!("en: {problem}"))
        .chain(
            german_problems
                .iter()
                .map(|problem| format!("de: {problem}")),
        )
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    // The walk went through every page and found what it was meant to.
    assert!(english.len() >= 35, "{} stops", english.len());
    let total: usize = english.iter().map(|(_, controls)| controls.len()).sum();
    assert!(total > 600, "only {total} controls were seen");
    assert_eq!(english.len(), german.len());

    // Translated: a part of a name that reads the same in English and in
    // German is either a word that is the same in both languages (its
    // German row says so) or data of the fixture.
    let catalogue = i18n::catalogue();
    let de = catalogue.from_code("de").expect("German is embedded");
    let english_parts: BTreeSet<&str> = english
        .iter()
        .flat_map(|(_, controls)| controls.iter())
        .flat_map(|control| parts(&control.name))
        .collect();
    let mut untranslated: BTreeSet<String> = BTreeSet::new();
    for ((scene, english_controls), (_, german_controls)) in english.iter().zip(&german) {
        assert_eq!(
            english_controls.len(),
            german_controls.len(),
            "{scene}: the same controls in both languages"
        );
        for control in german_controls {
            // A registry entry or a file stands for itself.
            if is_demo_data(&control.name) {
                continue;
            }
            for part in parts(&control.name) {
                let same_word = catalogue.get(de, "", part) == Some(part);
                if english_parts.contains(part) && !same_word && !is_demo_data(part) {
                    untranslated.insert(format!("{scene}: {part:?} in {:?}", control.name));
                }
            }
        }
    }
    assert!(
        untranslated.is_empty(),
        "names that are not in German:\n{}",
        untranslated.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn rows_carry_their_names_into_the_names_of_their_buttons() {
    let mut demo = Demo::new(Language::En);
    demo.open(Page::Programs);
    for name in [
        "Uninstall Example Notes 3.2.1…",
        "Uninstall Sample Viewer 11.0…",
        "Uninstall Sample Archiver 7.1…",
    ] {
        assert!(demo.has_control(name), "{name}: {:?}", demo.controls());
    }
    // The uninstall command of this one runs through a program loader: its
    // button is greyed out and the row says why.
    let archiver = demo
        .controls()
        .into_iter()
        .find(|control| control.name == "Uninstall Sample Archiver 7.1…")
        .expect("the row");
    assert!(archiver.disabled);
    assert!(demo.shows(
        "Not started: the uninstall command of this entry runs through rundll32.exe, and CleanCraft does not start script hosts or program loaders. To remove this program, use Windows Settings > Apps > Installed apps."
    ));

    demo.open(Page::Disk);
    demo.act(|app, ui| app.disk.start_scan(ui, &app.shared));
    assert!(demo.has_control("Show the files of Temporary files of the current user"));
    demo.act(|app, _| app.disk.expand(0));
    assert!(demo.has_control("Hide the files of Temporary files of the current user"));

    demo.open(Page::Browsers);
    demo.act(|app, ui| app.browsers.start_scan(ui, &app.shared));
    assert!(demo.has_control("Cookies — Example Browser, Default"));
    assert!(demo.has_control("Cookies — Example Browser, Profile 1"));
    assert!(demo.finish());
}

#[test]
fn started_with_administrator_rights_the_interface_starts_no_program() {
    let mut demo = Demo::with(Language::En, true);
    // The header says how CleanCraft runs; there is no button to change it.
    assert!(demo.shows("Running with administrator rights"));
    assert!(
        !demo
            .controls()
            .iter()
            .any(|control| control.name.contains("administrator")),
        "{:?}",
        demo.controls()
    );

    // No uninstaller except Windows Installer: the one Windows Installer
    // product of the fixture can be started, every other row is greyed
    // out. The reason stands once above the list, with the way through
    // Windows' own settings in words.
    demo.open(Page::Programs);
    let buttons: Vec<Control> = demo
        .controls()
        .into_iter()
        .filter(|control| control.name.starts_with("Uninstall "))
        .collect();
    assert_eq!(buttons.len(), 7);
    let enabled: Vec<&str> = buttons
        .iter()
        .filter(|button| !button.disabled)
        .map(|button| button.name.as_str())
        .collect();
    assert_eq!(enabled, ["Uninstall Demo Planner 2.6…"], "{buttons:?}");
    assert!(demo.shows(
        "Not started: CleanCraft is running with administrator rights and then starts no uninstaller except Windows Installer. To remove this program, use Windows Settings > Apps > Installed apps."
    ));
    assert!(demo.shows(
        "The way there: open the Start menu, choose Settings, then Apps, then Installed apps. Find the program in the list and choose Uninstall there."
    ));
    assert!(demo.shows("1 program of this list can be started here."));
    // Words only: no control leads to Windows' settings (the one named
    // "Settings" is CleanCraft's own page in the navigation).
    assert!(
        !demo.controls().iter().any(|control| {
            control.name.contains("Installed apps")
                || control.name.contains("Windows Settings")
                || control.name.contains("Apps")
        }),
        "{:?}",
        demo.controls()
    );
    // The rows that can be started are one press away.
    assert!(demo.has_control("All programs"));
    assert!(demo.has_control("Can be started here (1)"));
    demo.act(|app, _| app.programs.show_startable_only(true));
    let left: Vec<Control> = demo
        .controls()
        .into_iter()
        .filter(|control| control.name.starts_with("Uninstall "))
        .collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(!left[0].disabled);
    assert_eq!(
        name_problems("programs, elevated", &demo),
        Vec::<String>::new()
    );
    demo.act(|app, _| app.programs.show_startable_only(false));

    // The shredder does not invite to drag files here: Windows does not
    // deliver them to a window with administrator rights.
    demo.open(Page::Shredder);
    assert!(!demo.shows("You can also drop files and folders onto this window."));
    assert!(demo.has_control("Add the demo files"));

    // The undo centre shows the path of a backup and offers to copy it;
    // there is no "Open folder".
    demo.open(Page::Registry);
    demo.act(|app, ui| app.registry.start_scan(ui, &app.shared));
    demo.act(|app, ui| {
        app.registry.tick_all(&app.shared);
        app.registry.start_removal(ui, &app.shared, false);
    });
    // R-22: no reg.exe while elevated, and the result says so.
    assert!(demo.shows(
        "No .reg file was written: CleanCraft is running with administrator rights and then starts no other program. The backup itself is complete."
    ));
    demo.open(Page::Undo);
    demo.act(|app, _| app.undo.select_first());
    assert!(demo.has_control("Copy folder path"));
    assert!(!demo.has_control("Open folder"));
    assert_eq!(
        name_problems("undo centre, elevated", &demo),
        Vec::<String>::new()
    );
    assert!(demo.finish());
}

/// The bar at the top is the title bar: it carries the three window
/// buttons, with names for a screen reader, and Tab never stops on them
/// (as on Windows' own title bar). With "Use system title bar" the buttons
/// are gone, because Windows draws them.
#[test]
fn the_title_bar_has_named_window_buttons_that_are_no_tab_stops() {
    let captions = ["Minimize", "Maximize", "Close window"];
    let mut demo = Demo::new(Language::En);
    assert!(demo.harness.state().chrome.own_frame());
    for name in captions {
        assert!(demo.has_control(name), "{name}: {:?}", demo.controls());
    }
    // G-04 stays in the bar.
    assert!(demo.shows("Account:"));
    assert!(demo.shows("Running with standard rights"));
    assert!(demo.shows("Demo data"));

    // One round of Tab and more: every stop is a control of the page or of
    // the navigation, the open page is among them, the window buttons not.
    let mut stops = BTreeSet::new();
    for _ in 0..40 {
        demo.press(egui::Key::Tab);
        if let Some(name) = demo.focused() {
            stops.insert(name);
        }
    }
    assert!(stops.contains("Quick clean"), "{stops:?}");
    assert!(stops.contains("Settings"), "{stops:?}");
    assert!(stops.contains("Scan"), "{stops:?}");
    for name in captions {
        assert!(!stops.contains(name), "Tab stopped on {name}");
    }

    // The setting is on the settings page, named, and reachable by Tab.
    demo.open(Page::Settings);
    assert!(demo.has_control("Use system title bar"));
    demo.tab_to(|name| name == "Use system title bar");
    // An override variable of the family would decide in place of the
    // setting; without one, the setting gives the frame back to Windows.
    let overridden = ["CLEANCRAFT_TITLEBAR", "CRAFT_TITLEBAR"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    if !overridden {
        demo.press(egui::Key::Space);
        assert!(
            demo.harness
                .state()
                .shared
                .settings
                .settings
                .system_title_bar
        );
        assert!(!demo.harness.state().chrome.own_frame());
        for name in captions {
            assert!(!demo.has_control(name), "{name} is still there");
        }
        assert!(demo.shows("Account:"), "the bar keeps what G-04 asks for");
        demo.press(egui::Key::Space);
        assert!(demo.harness.state().chrome.own_frame());
        assert!(demo.has_control("Close window"));
    }
    assert!(demo.finish());
}

#[test]
fn quick_clean_by_keyboard_only() {
    let mut demo = Demo::new(Language::En);
    let sample = demo.fixture.temp().join("setup-example-0412.log");
    assert!(sample.is_file());

    // Tab goes through the navigation to the page; Enter presses "Scan".
    demo.tab_to(|name| name == "Scan");
    demo.press(egui::Key::Enter);
    assert!(sample.is_file(), "a scan removes nothing (G-02)");

    // The result of the scan: "Clean now" carries the size (Q-02).
    let clean = demo.tab_to(|name| name.starts_with("Clean now — "));
    assert!(clean.ends_with("MB"), "{clean}");
    demo.press(egui::Key::Space);

    // The run is over: the page shows the result and the file is gone.
    assert!(demo.shows("Result"), "{:?}", demo.controls());
    assert!(!sample.exists());
    assert!(demo.has_control("Close result"));
    // The result can be left by keyboard as well.
    demo.tab_to(|name| name == "Close result");
    demo.press(egui::Key::Enter);
    assert!(demo.has_control("Scan"));
    assert!(demo.finish());
}

#[test]
fn disk_clean_up_by_keyboard_up_to_the_confirmation() {
    let mut demo = Demo::new(Language::En);
    let sample = demo.fixture.temp().join("setup-example-0412.log");

    // To the page by keyboard, then "Scan".
    demo.tab_to(|name| name == "Disk clean-up");
    demo.press(egui::Key::Enter);
    assert_eq!(demo.harness.state().page, Page::Disk);
    demo.tab_to(|name| name == "Scan");
    demo.press(egui::Key::Enter);

    // "Clean selected" opens the confirmation of G-16; nothing is removed.
    let opener = demo.tab_to(|name| name.starts_with("Clean selected — "));
    demo.press(egui::Key::Enter);
    assert!(demo.has_control("Delete permanently"));
    assert!(demo.shows("Deletion is permanent. The files are not moved to the recycle bin."));
    // The safe button has the focus, and Tab stays inside the dialog.
    assert_eq!(demo.focused().as_deref(), Some("Cancel"));
    demo.press(egui::Key::Tab);
    assert_eq!(demo.focused().as_deref(), Some("Delete permanently"));
    demo.press(egui::Key::Tab);
    assert_eq!(demo.focused().as_deref(), Some("Cancel"));

    // Escape closes the dialog and the focus is back where it was.
    demo.press(egui::Key::Escape);
    assert!(!demo.has_control("Delete permanently"));
    assert_eq!(demo.focused().as_deref(), Some(opener.as_str()));
    assert!(sample.is_file(), "nothing was removed");

    // Enter on the button opens it again; Enter on "Cancel" closes it.
    demo.press(egui::Key::Enter);
    assert!(demo.has_control("Delete permanently"));
    assert_eq!(demo.focused().as_deref(), Some("Cancel"));
    demo.press(egui::Key::Enter);
    assert!(!demo.has_control("Delete permanently"));
    assert_eq!(demo.focused().as_deref(), Some(opener.as_str()));
    assert!(sample.is_file(), "nothing was removed");
    assert!(demo.finish());
}

/// Prints the controls of every page and state
/// (`cargo test --test accessibility -- --ignored --nocapture`).
/// G-21: a scan that ends while another page is open. The window takes its
/// result without the page being shown, the other pages can start their
/// own task, and the page shows what was found when the user returns.
#[test]
fn a_scan_that_ends_while_another_page_is_open_frees_the_other_pages() {
    let mut demo = Demo::new(Language::En);
    let sample = demo.fixture.temp().join("setup-example-0412.log");
    let recorded = demo.runs();
    demo.open(Page::Disk);
    assert!(demo.can_use("Scan"));

    demo.start_and_leave(
        |app, ui| app.disk.start_scan(ui, &app.shared),
        Page::Shortcuts,
        "Scan",
    );
    // No page is opened from here on until the scan has ended.
    demo.settle();
    assert_eq!(demo.harness.state().page, Page::Shortcuts);
    assert!(!demo.harness.state().busy(), "the scan was collected");

    // The page that is open can use its own start button, by keyboard.
    assert!(demo.can_use("Scan"), "{:?}", demo.controls());
    demo.tab_to(|name| name == "Scan");
    demo.press(egui::Key::Enter);
    assert!(demo.can_use("Scan again"), "the shortcut scan ran");

    // Back on the first page: its result is there, once, and as a scan
    // leaves it: nothing was removed and nothing was recorded as a run.
    demo.open(Page::Disk);
    assert!(demo.has_control_starting("Clean selected — "));
    assert!(demo.can_use("Scan again"));
    assert!(!demo.has_control("Scan"));
    assert!(!demo.has_control("Delete permanently"), "no dialog opened");
    assert!(sample.is_file(), "a scan removes nothing");
    assert_eq!(demo.runs(), recorded);
    assert!(demo.finish());
}

/// G-21: a clean-up that ends while another page is open. It is confirmed
/// the usual way (G-16), then the page is left at once. The run is written
/// to the statistics exactly once, the other pages are free again, and the
/// page shows its result on return, however often pages are changed.
#[test]
fn a_clean_up_that_ends_while_another_page_is_open_is_recorded_once() {
    let mut demo = Demo::new(Language::En);
    let sample = demo.fixture.temp().join("setup-example-0412.log");
    demo.open(Page::Disk);
    demo.act(|app, ui| app.disk.start_scan(ui, &app.shared));
    demo.act(|app, _| app.disk.tick_all());
    assert!(sample.is_file());
    let recorded = demo.runs();

    // The confirmation, by keyboard, as in the flow above.
    demo.tab_to(|name| name.starts_with("Clean selected — "));
    demo.press(egui::Key::Enter);
    assert_eq!(demo.focused().as_deref(), Some("Cancel"));
    demo.press(egui::Key::Tab);
    assert_eq!(demo.focused().as_deref(), Some("Delete permanently"));
    // Enter starts the clean-up in this frame; the page is left before
    // the next one, and changed again while the clean-up runs.
    demo.harness.key_press(egui::Key::Enter);
    demo.harness.step();
    assert!(
        demo.harness.state().disk.busy(),
        "the confirmation started the clean-up"
    );
    demo.harness.state_mut().open(Page::Statistics);
    demo.harness.step();
    demo.harness.state_mut().open(Page::Settings);
    demo.harness.step();
    demo.harness.state_mut().open(Page::Statistics);
    demo.settle();
    assert_eq!(demo.harness.state().page, Page::Statistics);
    assert!(!demo.harness.state().busy(), "the clean-up was collected");

    // Recorded once, after the runs that were there before.
    let runs = demo.runs();
    assert_eq!(runs.len(), recorded.len() + 1, "{runs:?}");
    assert_eq!(runs[..recorded.len()], recorded[..]);
    let (kind, removed) = runs[recorded.len()];
    assert_eq!(kind, RunKind::Disk);
    assert!(removed > 0, "something was removed: {runs:?}");
    assert!(!sample.exists(), "the ticked demo file is gone");

    // Another page's action is available.
    demo.open(Page::Quick);
    assert!(demo.can_use("Scan"), "{:?}", demo.controls());

    // Back on the page: the result, and no second record, whatever is
    // opened in between.
    for _ in 0..3 {
        demo.open(Page::Disk);
        assert!(demo.shows("Result"));
        assert!(demo.can_use("Scan again"));
        assert!(!demo.has_control_starting("Clean selected — "));
        assert!(!demo.has_control("Delete permanently"), "no dialog opened");
        demo.open(Page::Undo);
    }
    assert_eq!(demo.runs(), runs);
    assert!(demo.finish());
}

/// The pages that read a list of their own when they are shown (programs,
/// undo centre, the shredder's look at the chosen files): leaving such a
/// page while it reads blocks no other page, and the list is there on
/// return.
#[test]
fn a_list_that_is_read_for_a_page_that_was_left_blocks_nothing() {
    let mut demo = Demo::new(Language::En);
    let recorded = demo.runs();
    demo.harness.state_mut().defer(|app, _| {
        let samples = app.shared.system.demo_shredder_samples();
        app.shredder.add_paths(&mut app.shared, samples);
    });
    for page in [Page::Programs, Page::Undo, Page::Shredder] {
        // One frame of the page: it starts to read. Then away.
        demo.harness.state_mut().open(page);
        demo.harness.step();
        demo.harness.state_mut().open(Page::Quick);
        demo.settle();
        assert_eq!(demo.harness.state().page, Page::Quick);
        assert!(
            !demo.harness.state().busy(),
            "{page:?}: the list was collected"
        );
        assert!(demo.can_use("Scan"), "{page:?}: {:?}", demo.controls());
    }
    // The lists are there without another wait.
    demo.harness.state_mut().open(Page::Programs);
    demo.harness.run_steps(2);
    assert!(!demo.harness.state().busy(), "the list is not read again");
    assert!(demo.has_control("Uninstall Demo Planner 2.6…"));
    demo.harness.state_mut().open(Page::Shredder);
    demo.harness.run_steps(2);
    assert!(
        !demo.harness.state().busy(),
        "the files are not inspected again"
    );
    assert!(
        demo.has_control_starting("Shred… ("),
        "{:?}",
        demo.controls()
    );
    assert_eq!(demo.runs(), recorded);
    assert!(demo.finish());
}

/// R-25: the question after a restore point that could not be made belongs
/// to the registry page. When the page was left meanwhile, the question
/// waits there: no dialog opens over another page, nothing is removed, and
/// the other pages are free.
#[test]
fn a_question_of_a_page_that_was_left_waits_on_that_page() {
    let mut demo = Demo::with(Language::En, true);
    let recorded = demo.runs();
    demo.open(Page::Registry);
    demo.act(|app, ui| app.registry.start_scan(ui, &app.shared));
    demo.act(|app, _| app.registry.tick_all(&app.shared));
    assert!(demo.has_control_starting("Remove selected ("));

    // Demo mode never makes a restore point: the removal stops with the
    // question before anything is removed.
    demo.start_and_leave(
        |app, ui| app.registry.start_removal(ui, &app.shared, true),
        Page::Quick,
        "Scan",
    );
    demo.settle();
    assert_eq!(demo.harness.state().page, Page::Quick);
    assert!(!demo.harness.state().busy());
    assert!(!demo.has_control("Continue without restore point"));
    assert!(demo.can_use("Scan"), "{:?}", demo.controls());
    assert_eq!(demo.runs(), recorded);

    // On the registry page the question is asked; "Cancel" leaves the
    // scan and its ticks as they were.
    demo.open(Page::Registry);
    assert!(demo.can_use("Continue without restore point"));
    assert!(demo.shows("Nothing was removed so far."));
    assert_eq!(demo.focused().as_deref(), Some("Cancel"));
    demo.press(egui::Key::Enter);
    assert!(!demo.has_control("Continue without restore point"));
    assert!(demo.has_control_starting("Remove selected ("));
    assert_eq!(demo.runs(), recorded);
    assert!(demo.finish());
}

#[test]
#[ignore = "prints the controls of every page for a reader; checks nothing"]
fn show_the_controls_of_every_page() {
    for language in [Language::En, Language::De] {
        let (scenes, problems) = survey(language);
        for (scene, controls) in scenes {
            println!("== {scene}");
            for control in controls.iter().skip(Page::ALL.len()) {
                let state = if control.disabled {
                    " (greyed out)"
                } else {
                    ""
                };
                println!("   {} {:?}{state}", control.role, control.name);
            }
        }
        for problem in problems {
            println!("!! {problem}");
        }
    }
}
