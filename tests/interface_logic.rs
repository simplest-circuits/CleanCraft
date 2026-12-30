//! The selection rules of the pages, checked against the demo fixture.
//! Needs no window and no GPU: the scans run on the invented data of
//! `cleancraft --demo` (a temporary folder and a throw-away registry
//! subtree, both removed at the end), and the functions under test are the
//! ones the pages use to decide what starts ticked and what a confirmed
//! action is allowed to touch. Nothing is cleaned or removed here.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use chrono::Utc;
use cleancraft::engine::browser::{RowKind, scan_browsers};
use cleancraft::engine::common::{Control, Progress};
use cleancraft::engine::demo::DemoFixture;
use cleancraft::engine::disk::{CategoryStatus, Rating, scan_disk};
use cleancraft::engine::quick::scan_quick;
use cleancraft::engine::registry::scan_registry;
use cleancraft::engine::settings::Settings;
use cleancraft::engine::shortcuts::scan_shortcuts;
use cleancraft::engine::system::System;
use cleancraft::engine::worktrees::scan_worktrees;
use cleancraft::ui::pages::{browsers, disk, quick, registry, shortcuts, worktrees};
use cleancraft::ui::shared::Shared;

/// Runs `work` with a control that is never cancelled.
fn with_control<T>(work: impl FnOnce(&mut Control) -> T) -> T {
    let cancel = AtomicBool::new(false);
    let mut sink = |_: &Progress| {};
    let mut control = Control::new(&cancel, &mut sink);
    work(&mut control)
}

fn check_quick(system: &System, shared: &Shared) {
    let now = Utc::now();
    let settings = &shared.settings.settings;
    let disk_env = system.disk_env(settings, now);
    let browser_env = system.browser_env(settings, now);
    let scan = with_control(|control| scan_quick(&disk_env, system.ops(), &browser_env, control));
    assert!(
        scan.groups.iter().any(|group| group.cleanable),
        "the fixture has something to clean"
    );
    assert!(
        scan.groups.iter().any(|group| !group.cleanable),
        "the fixture has a running browser"
    );

    // Q-01: every group that can be cleaned starts ticked, no other.
    let ticks = quick::initial_ticks(&scan);
    assert_eq!(ticks.len(), scan.groups.len());
    for (group, ticked) in scan.groups.iter().zip(&ticks) {
        assert_eq!(*ticked, group.cleanable, "{}", group.title);
    }
    let all: u64 = scan
        .groups
        .iter()
        .filter(|g| g.cleanable)
        .map(|g| g.size)
        .sum();
    assert_eq!(quick::ticked_size(&scan, &ticks), all);

    // A tick on a greyed-out line counts for nothing (G-07, Q-03).
    let everything = vec![true; scan.groups.len()];
    assert_eq!(quick::ticked_size(&scan, &everything), all);
    assert_eq!(
        quick::ticked_indices(&scan, &everything),
        quick::ticked_indices(&scan, &ticks)
    );

    // Unticking a line takes it out of the total and out of the run.
    let first = scan
        .groups
        .iter()
        .position(|g| g.cleanable)
        .expect("a cleanable group");
    let mut fewer = ticks.clone();
    fewer[first] = false;
    assert_eq!(
        quick::ticked_size(&scan, &fewer),
        all - scan.groups[first].size
    );
    assert!(!quick::ticked_indices(&scan, &fewer).contains(&first));
    assert!(quick::ticked_indices(&scan, &vec![false; scan.groups.len()]).is_empty());
}

fn check_disk(system: &System, shared: &Shared) {
    let env = system.disk_env(&shared.settings.settings, Utc::now());
    let scan = with_control(|control| scan_disk(&env, system.ops(), control));
    let ticks = disk::initial_ticks(&scan);
    assert_eq!(ticks.len(), scan.categories.len());
    assert!(
        ticks.iter().any(|ticked| *ticked),
        "a safe category with items starts ticked"
    );
    for (row, ticked) in scan.categories.iter().zip(&ticks) {
        if *ticked {
            // Only "safe" rows that are ready and hold something.
            assert_eq!(row.rating, Rating::Safe, "{}", row.name);
            assert_eq!(row.status, CategoryStatus::Ready, "{}", row.name);
            assert!(row.items > 0, "{}", row.name);
        }
        if row.rating == Rating::ReviewFirst {
            assert!(
                !ticked,
                "review-first rows are never ticked for the user: {}",
                row.name
            );
        }
    }
    // The demo runs without administrator rights: such rows are greyed out.
    let greyed: Vec<_> = scan
        .categories
        .iter()
        .filter(|row| row.status == CategoryStatus::NeedsAdministrator)
        .collect();
    assert!(
        !greyed.is_empty(),
        "the fixture shows rows that need administrator rights"
    );
    assert!(greyed.iter().all(|row| !disk::selectable(row)));

    // Whatever is ticked, only selectable rows reach the confirmation.
    let everything = vec![true; scan.categories.len()];
    let selected = disk::selected_rows(&scan, &everything);
    assert!(!selected.is_empty());
    assert!(selected.iter().all(|(_, row)| disk::selectable(row)));
    assert!(
        selected
            .iter()
            .all(|(index, row)| scan.categories[*index].id == row.id)
    );
    assert!(disk::selected_rows(&scan, &vec![false; scan.categories.len()]).is_empty());
    // A list of ticks that is too short ticks nothing more.
    assert!(disk::selected_rows(&scan, &[]).is_empty());
}

fn check_browsers(system: &System, shared: &Shared) {
    let env = system.browser_env(&shared.settings.settings, Utc::now());
    let scan = with_control(|control| scan_browsers(&env, control));
    let running = scan
        .browsers
        .iter()
        .position(|b| b.running.is_some())
        .expect("a running browser");
    let idle = scan
        .browsers
        .iter()
        .position(|b| b.running.is_none())
        .expect("a browser at rest");

    // Only the cache starts ticked (rated safe); never a running browser.
    let ticks = browsers::initial_ticks(&scan);
    assert!(!ticks.is_empty());
    assert!(ticks.iter().all(|(_, _, kind)| *kind == RowKind::Cache));
    assert!(ticks.iter().all(|(browser, _, _)| *browser != running));

    // Ticking everything still leaves the running browser out.
    let mut everything: BTreeSet<browsers::RowKey> = BTreeSet::new();
    for (b, browser) in scan.browsers.iter().enumerate() {
        for (p, profile) in browser.profiles.iter().enumerate() {
            for row in &profile.rows {
                everything.insert((b, p, row.kind));
            }
        }
    }
    let selection = browsers::selection(&scan, &everything);
    assert!(selection.iter().any(|(browser, _, _)| *browser == idle));
    assert!(selection.iter().all(|(browser, _, _)| *browser != running));
    for (b, p, kinds) in &selection {
        let profile = &scan.browsers[*b].profiles[*p];
        for kind in kinds {
            let row = profile
                .rows
                .iter()
                .find(|row| row.kind == *kind)
                .expect("the row exists");
            assert!(browsers::selectable(row));
        }
    }
    assert!(browsers::selection(&scan, &BTreeSet::new()).is_empty());
    // A tick that points at nothing is ignored.
    let stale: BTreeSet<browsers::RowKey> = [(99, 0, RowKind::Cookies)].into_iter().collect();
    assert!(browsers::selection(&scan, &stale).is_empty());
}

fn check_keep_list() {
    let mut list = vec![String::from("example.org")];
    assert!(browsers::add_keep_site(
        &mut list,
        String::from("example.com")
    ));
    assert!(!browsers::add_keep_site(
        &mut list,
        String::from("example.org")
    ));
    assert_eq!(list, ["example.com", "example.org"]);
}

fn check_registry(system: &System) {
    let env = system.registry_env();
    let scan = with_control(|control| scan_registry(&env, control));
    assert!(
        !scan.entries.is_empty(),
        "the fixture has broken registry entries"
    );
    let needs_admin = scan
        .entries
        .iter()
        .filter(|entry| entry.needs_elevation)
        .count();
    assert!(needs_admin > 0 && needs_admin < scan.entries.len());

    // R-03: nothing is ticked for the user, so nothing is selected.
    let none = vec![false; scan.entries.len()];
    assert!(registry::selected_entries(&scan, &none, false).is_empty());
    assert!(registry::selected_entries(&scan, &none, true).is_empty());

    // G-07: without administrator rights a machine-wide entry cannot be
    // removed, even if it were ticked.
    let all = vec![true; scan.entries.len()];
    let standard = registry::selected_entries(&scan, &all, false);
    assert_eq!(standard.len(), scan.entries.len() - needs_admin);
    assert!(standard.iter().all(|entry| !entry.needs_elevation));
    assert_eq!(
        registry::selected_entries(&scan, &all, true).len(),
        scan.entries.len()
    );
    for entry in &scan.entries {
        assert_eq!(registry::selectable(entry, false), !entry.needs_elevation);
        assert!(registry::selectable(entry, true));
    }
}

/// Only a worktree that can be removed counts as selected, whatever the
/// ticks say.
fn check_worktrees(system: &System) {
    let settings = Settings::defaults();
    let env = system.worktree_env(&settings, Utc::now());
    let scan = with_control(|control| scan_worktrees(&env, control));
    let removable = scan.worktrees.iter().filter(|w| w.removable()).count();
    assert!(removable > 0 && removable < scan.worktrees.len());
    let none = vec![false; scan.worktrees.len()];
    assert!(worktrees::selected_items(&scan, &none).is_empty());
    let all = vec![true; scan.worktrees.len()];
    let selected = worktrees::selected_items(&scan, &all);
    assert_eq!(selected.len(), removable);
    assert!(selected.iter().all(|w| w.removable()));
}

fn check_shortcuts(system: &System) {
    let env = system.shortcut_env();
    let scan = with_control(|control| scan_shortcuts(&env, control));
    assert!(
        !scan.shortcuts.is_empty(),
        "the fixture has broken shortcuts"
    );
    let needs_admin = scan
        .shortcuts
        .iter()
        .filter(|item| item.needs_elevation)
        .count();
    assert!(needs_admin > 0 && needs_admin < scan.shortcuts.len());

    let none = vec![false; scan.shortcuts.len()];
    assert!(shortcuts::selected_items(&scan, &none, false).is_empty());
    let all = vec![true; scan.shortcuts.len()];
    let standard = shortcuts::selected_items(&scan, &all, false);
    assert_eq!(standard.len(), scan.shortcuts.len() - needs_admin);
    assert!(standard.iter().all(|item| !item.needs_elevation));
    assert_eq!(
        shortcuts::selected_items(&scan, &all, true).len(),
        scan.shortcuts.len()
    );
    for item in &scan.shortcuts {
        assert_eq!(shortcuts::selectable(item, false), !item.needs_elevation);
    }
}

#[test]
fn the_pages_select_only_what_the_rules_allow() {
    let mut fixture =
        DemoFixture::create(&std::env::temp_dir(), Utc::now()).expect("the demo fixture");
    let root = fixture.root().to_path_buf();
    {
        let system = Arc::new(System::demo(&fixture));
        assert!(system.is_demo());
        assert!(!system.elevated, "the demo runs with standard rights");
        let shared = Shared::load(Arc::clone(&system));
        assert!(shared.notices.is_empty());
        assert_eq!(
            shared.show(&root.join("Users").to_string_lossy()),
            r"Demo:\Users"
        );

        check_quick(&system, &shared);
        check_disk(&system, &shared);
        check_browsers(&system, &shared);
        check_keep_list();
        check_registry(&system);
        check_shortcuts(&system);
        check_worktrees(&system);
    }
    // The scans changed nothing that would keep the fixture from going.
    assert!(fixture.remove(), "the demo fixture is removed");
    assert!(!root.exists());
    assert!(!fixture.registry_exists());
}
