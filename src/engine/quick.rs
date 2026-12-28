//! Quick clean and automatic clean-up (sections 2 and 11).
//!
//! Implements Q-01 (exactly the categories rated safe: D-01, D-03 and the
//! cache row of every detected browser profile), Q-02 (one step, the total
//! for the button label), Q-03 (a running browser is shown as skipped and
//! contributes nothing), Q-04 (never elevation; locations that need it are
//! shown as in G-07), and A-03 / A-05 (the automatic clean-up performs
//! exactly quick clean and is recorded as `automatic`).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::browser::{
    BrowserEnv, BrowserScan, RowKind, RowResult, RowStatus, clean_profile, scan_browser_rows,
};
use super::common::Control;
use super::disk::{
    CategoryClean, CategoryStatus, DiskEnv, DiskScan, SystemOps, clean_category, scan_categories,
};
use super::fsclean::ScanItem;
use super::records::{
    FailedItem, browser_numbers, disk_numbers, failed_in_browser, failed_in_disk,
};
use super::stats::{RunKind, RunRecord};

/// Q-01: the disk categories of quick clean.
pub const QUICK_DISK_CATEGORIES: [&str; 2] = ["D-01", "D-03"];

/// Where a group's items are in the scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum QuickSource {
    /// `disk.categories[index]`
    Disk {
        /// Index of the category.
        index: usize,
    },
    /// The cache row of `browsers.browsers[browser].profiles[profile]`.
    BrowserCache {
        /// Index of the browser.
        browser: usize,
        /// Index of the profile.
        profile: usize,
    },
    /// A running browser (Q-03); nothing to clean.
    RunningBrowser {
        /// Index of the browser.
        browser: usize,
    },
}

/// One line of the quick-clean result ("one line per group with its size").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuickGroup {
    /// The line's text.
    pub title: String,
    /// Rule id: `D-01`, `D-03`, `B-20` or `B-40`.
    pub rule: String,
    /// Size in bytes; 0 for a group that cannot be cleaned.
    pub size: u64,
    /// Number of items.
    pub items: u64,
    /// Shown instead of a size: "needs administrator rights", "skipped —
    /// close … and scan again", "location not usable".
    pub note: Option<String>,
    /// False for a group that is shown greyed out and has no check box.
    pub cleanable: bool,
    /// Where the items are.
    pub source: QuickSource,
}

/// The result of the "Scan" button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuickScan {
    /// The scanned disk categories.
    pub disk: DiskScan,
    /// The scanned browser cache rows.
    pub browsers: BrowserScan,
    /// The lines to show. All cleanable groups start ticked.
    pub groups: Vec<QuickGroup>,
}

impl QuickScan {
    /// The total that can be freed; the size on the "Clean now" button
    /// (Q-02). Groups that cannot be cleaned are not counted (G-07).
    pub fn total_size(&self) -> u64 {
        self.groups
            .iter()
            .filter(|g| g.cleanable)
            .map(|g| g.size)
            .sum()
    }

    /// The indices of all groups that can be cleaned: the initial ticks.
    pub fn all_ticked(&self) -> Vec<usize> {
        (0..self.groups.len())
            .filter(|i| self.groups.get(*i).is_some_and(|g| g.cleanable))
            .collect()
    }

    /// The items of a group, for the expandable file list of "Review
    /// details".
    pub fn items(&self, group: usize) -> Vec<&ScanItem> {
        match self.groups.get(group).map(|g| g.source) {
            Some(QuickSource::Disk { index }) => self
                .disk
                .categories
                .get(index)
                .into_iter()
                .flat_map(|c| &c.parts)
                .flat_map(|p| &p.scan.items)
                .collect(),
            Some(QuickSource::BrowserCache { browser, profile }) => self
                .browsers
                .browsers
                .get(browser)
                .and_then(|b| b.profiles.get(profile))
                .into_iter()
                .flat_map(|p| &p.rows)
                .filter(|row| row.kind == RowKind::Cache)
                .flat_map(|row| &row.cache)
                .flat_map(|part| &part.scan.items)
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn build_groups(disk: &DiskScan, browsers: &BrowserScan) -> Vec<QuickGroup> {
    let mut groups = Vec::new();
    for (index, category) in disk.categories.iter().enumerate() {
        if category.status == CategoryStatus::NotPresent {
            continue;
        }
        let cleanable = category.status == CategoryStatus::Ready;
        groups.push(QuickGroup {
            title: category.name.clone(),
            rule: category.id.clone(),
            size: if cleanable { category.size } else { 0 },
            items: if cleanable { category.items } else { 0 },
            note: category.status.note().map(str::to_owned),
            cleanable,
            source: QuickSource::Disk { index },
        });
    }
    for (b, browser) in browsers.browsers.iter().enumerate() {
        if browser.running.is_some() {
            // Q-03
            let rule = browser
                .profiles
                .iter()
                .flat_map(|p| &p.rows)
                .find(|row| row.kind == RowKind::Cache)
                .map(|row| row.rule.clone())
                .unwrap_or_default();
            groups.push(QuickGroup {
                title: format!("{} cache", browser.name),
                rule,
                size: 0,
                items: 0,
                note: Some(format!("skipped — close {} and scan again", browser.name)),
                cleanable: false,
                source: QuickSource::RunningBrowser { browser: b },
            });
            continue;
        }
        for (p, profile) in browser.profiles.iter().enumerate() {
            for row in profile.rows.iter().filter(|row| row.kind == RowKind::Cache) {
                let cleanable = row.status == RowStatus::Ready;
                groups.push(QuickGroup {
                    title: format!("{} cache — {}", browser.name, profile.name),
                    rule: row.rule.clone(),
                    size: if cleanable { row.size } else { 0 },
                    items: if cleanable { row.count } else { 0 },
                    note: (!cleanable).then(|| String::from("skipped: in use")),
                    cleanable,
                    source: QuickSource::BrowserCache {
                        browser: b,
                        profile: p,
                    },
                });
            }
        }
    }
    groups
}

/// The "Scan" button of the start page (G-02: reads only). No database is
/// opened and nothing asks for elevation.
pub fn scan_quick(
    disk_env: &DiskEnv,
    ops: &dyn SystemOps,
    browser_env: &BrowserEnv,
    control: &mut Control<'_>,
) -> QuickScan {
    let disk = scan_categories(&QUICK_DISK_CATEGORIES, disk_env, ops, control);
    let browsers = if control.cancelled() {
        BrowserScan::default()
    } else {
        scan_browser_rows(browser_env, &[RowKind::Cache], control)
    };
    let groups = build_groups(&disk, &browsers);
    QuickScan {
        disk,
        browsers,
        groups,
    }
}

/// The result of one group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuickGroupResult {
    /// Index of the group in [`QuickScan::groups`].
    pub group: usize,
    /// The line's text.
    pub title: String,
    /// Rule id.
    pub rule: String,
    /// Bytes freed.
    pub bytes_freed: u64,
    /// Items removed.
    pub removed: u64,
    /// Items skipped or failed.
    pub skipped: u64,
    /// Why the group was skipped as a whole, if it was.
    pub note: Option<String>,
    /// The disk category's result with its "details" list.
    pub disk: Option<CategoryClean>,
    /// The browser row's result with its "details" list.
    pub browser: Option<RowResult>,
}

/// The summary of a quick clean (G-20).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct QuickReport {
    /// One result per group that was ticked.
    pub groups: Vec<QuickGroupResult>,
    /// Bytes freed in total.
    pub bytes_freed: u64,
    /// Items removed in total.
    pub removed: u64,
    /// Items skipped in total.
    pub skipped: u64,
    /// True if the run was cancelled.
    pub cancelled: bool,
}

impl QuickReport {
    /// The statistics record of this run (ST-01): `RunKind::Quick`, or
    /// `RunKind::Automatic` for the automatic clean-up (A-05).
    pub fn record(&self, time: DateTime<Utc>, kind: RunKind) -> RunRecord {
        let mut categories = BTreeMap::new();
        for group in &self.groups {
            if let Some(disk) = &group.disk {
                disk_numbers(&mut categories, std::slice::from_ref(disk));
            }
            if let Some(browser) = &group.browser {
                browser_numbers(&mut categories, std::slice::from_ref(browser));
            }
        }
        RunRecord::new(time, kind, categories)
    }

    /// The items that failed, for the log (F-06).
    pub fn failed_items(&self) -> Vec<FailedItem> {
        let mut failed = Vec::new();
        for group in &self.groups {
            if let Some(disk) = &group.disk {
                failed.extend(failed_in_disk(std::slice::from_ref(disk)));
            }
            if let Some(browser) = &group.browser {
                failed.extend(failed_in_browser(std::slice::from_ref(browser)));
            }
        }
        failed
    }
}

/// "Clean now": removes what the ticked groups hold (`ticked` are indices
/// into [`QuickScan::groups`]). There is no second confirmation (Q-02).
/// Groups that cannot be cleaned are ignored; a browser that was started
/// since the scan is skipped by the checks of B-04.
pub fn clean_quick(
    scan: &QuickScan,
    ticked: &[usize],
    disk_env: &DiskEnv,
    ops: &dyn SystemOps,
    browser_env: &BrowserEnv,
    control: &mut Control<'_>,
) -> QuickReport {
    let mut report = QuickReport::default();
    for (index, group) in scan.groups.iter().enumerate() {
        if !ticked.contains(&index) || !group.cleanable {
            continue;
        }
        if control.cancelled() {
            report.cancelled = true;
            break;
        }
        let mut result = QuickGroupResult {
            group: index,
            title: group.title.clone(),
            rule: group.rule.clone(),
            bytes_freed: 0,
            removed: 0,
            skipped: 0,
            note: None,
            disk: None,
            browser: None,
        };
        match group.source {
            QuickSource::Disk { index } => {
                let Some(category) = scan.disk.categories.get(index) else {
                    continue;
                };
                let cleaned = clean_category(category, disk_env, ops, control);
                result.bytes_freed = cleaned.report.bytes_freed;
                result.removed = cleaned.report.removed;
                result.skipped = cleaned.report.skipped;
                result.note = cleaned.note.clone();
                report.cancelled |= cleaned.report.cancelled;
                result.disk = Some(cleaned);
            }
            QuickSource::BrowserCache { browser, profile } => {
                let Some(info) = scan.browsers.browsers.get(browser) else {
                    continue;
                };
                let Some(profile) = info.profiles.get(profile) else {
                    continue;
                };
                let rows = clean_profile(browser_env, info, profile, &[RowKind::Cache], control);
                let Some(row) = rows.into_iter().next() else {
                    continue;
                };
                result.bytes_freed = row.bytes_freed;
                result.removed = row.removed;
                result.skipped = row.skipped;
                if !row.outcome.is_cleaned() {
                    result.note = Some(row.outcome.to_string());
                }
                report.cancelled |= row.details.as_ref().is_some_and(|d| d.cancelled);
                result.browser = Some(row);
            }
            QuickSource::RunningBrowser { .. } => continue,
        }
        report.bytes_freed = report.bytes_freed.saturating_add(result.bytes_freed);
        report.removed += result.removed;
        report.skipped += result.skipped;
        report.groups.push(result);
    }
    report
}

/// The automatic clean-up (A-03): exactly quick clean with everything
/// ticked. The caller decides whether it is due
/// ([`crate::engine::settings::Settings::automatic_due`]), stores the time
/// when it finished and records the run as `automatic`.
pub fn automatic_cleanup(
    disk_env: &DiskEnv,
    ops: &dyn SystemOps,
    browser_env: &BrowserEnv,
    control: &mut Control<'_>,
) -> QuickReport {
    let scan = scan_quick(disk_env, ops, browser_env, control);
    if control.cancelled() {
        return QuickReport {
            cancelled: true,
            ..QuickReport::default()
        };
    }
    clean_quick(
        &scan,
        &scan.all_ticked(),
        disk_env,
        ops,
        browser_env,
        control,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::browser::tests::{
        chromium_profile, firefox_profile, fixture as browser_fixture,
    };
    use crate::engine::disk::tests::{FakeOps, fixture as disk_fixture};
    use crate::engine::testutil::{age, with_control, write_file};
    use std::path::PathBuf;

    struct Pc {
        disk: crate::engine::disk::tests::Fixture,
        browser: crate::engine::browser::tests::Fixture,
        ops: FakeOps,
        temp_file: PathBuf,
        chrome_profile: PathBuf,
        firefox_local: PathBuf,
    }

    fn pc() -> Pc {
        let disk = disk_fixture();
        let browser = browser_fixture();
        // D-01 uses `TMP` before `TEMP`.
        let temp = PathBuf::from(disk.env.tmp_var.clone().expect("tmp"));
        let temp_file = temp.join("old.tmp");
        write_file(&temp_file, &[0u8; 4000]);
        age(&temp_file, disk.env.now, 30);
        write_file(&temp.join("new.tmp"), &[0u8; 100]);
        let chrome = browser
            .env
            .local_app_data
            .join("Google")
            .join("Chrome")
            .join("User Data");
        let chrome_profile = chromium_profile(&chrome, "Default");
        let (_, firefox_local) = firefox_profile(&browser, "abcd.default");
        Pc {
            disk,
            browser,
            ops: FakeOps::default(),
            temp_file,
            chrome_profile,
            firefox_local,
        }
    }

    fn scan(pc: &Pc) -> QuickScan {
        with_control(|c| scan_quick(&pc.disk.env, &pc.ops, &pc.browser.env, c))
    }

    #[test]
    fn q01_covers_exactly_the_safe_categories() {
        let pc = pc();
        let found = scan(&pc);
        let mut rules: Vec<&str> = found.groups.iter().map(|g| g.rule.as_str()).collect();
        rules.sort();
        rules.dedup();
        assert!(
            rules
                .iter()
                .all(|r| ["D-01", "D-03", "B-20", "B-40"].contains(r)),
            "{rules:?}"
        );
        assert!(rules.contains(&"D-01") && rules.contains(&"B-20") && rules.contains(&"B-40"));
        // Only cache rows were scanned: no cookie or history row exists.
        assert!(
            found
                .browsers
                .browsers
                .iter()
                .flat_map(|b| &b.profiles)
                .flat_map(|p| &p.rows)
                .all(|row| row.kind == RowKind::Cache)
        );
        // The total is the sum of the lines, and the file list matches.
        assert_eq!(
            found.total_size(),
            found.groups.iter().map(|g| g.size).sum::<u64>()
        );
        assert!(found.total_size() >= 4000);
        for (index, group) in found.groups.iter().enumerate() {
            let items = found.items(index);
            assert_eq!(
                items.iter().map(|i| i.size).sum::<u64>(),
                group.size,
                "{}",
                group.title
            );
        }
        // All groups start ticked.
        assert_eq!(
            found.all_ticked().len(),
            found.groups.iter().filter(|g| g.cleanable).count()
        );
    }

    #[test]
    fn q02_clean_now_removes_what_is_ticked_and_nothing_else() {
        let pc = pc();
        let found = scan(&pc);
        let temp_group = found
            .groups
            .iter()
            .position(|g| g.rule == "D-01")
            .expect("D-01");
        let chrome_group = found
            .groups
            .iter()
            .position(|g| g.rule == "B-20")
            .expect("B-20");
        // Untick the temporary files.
        let ticked: Vec<usize> = found
            .all_ticked()
            .into_iter()
            .filter(|i| *i != temp_group)
            .collect();
        let report = with_control(|c| {
            clean_quick(&found, &ticked, &pc.disk.env, &pc.ops, &pc.browser.env, c)
        });
        assert!(pc.temp_file.exists(), "an unticked group is left alone");
        assert!(
            !pc.chrome_profile
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .exists()
        );
        assert!(!pc.firefox_local.join("cache2").join("index").exists());
        // Never anything but the cache: the files of B-01 and the folders
        // that are out of scope stay.
        assert!(pc.chrome_profile.join("Bookmarks").is_file());
        assert!(pc.chrome_profile.join("Network").join("Cookies").is_file());
        assert!(
            pc.chrome_profile
                .join("Code Cache")
                .join("js")
                .join("index")
                .is_file()
        );
        assert_eq!(report.groups.len(), ticked.len());
        assert!(report.groups.iter().all(|g| g.group != temp_group));
        let chrome = report
            .groups
            .iter()
            .find(|g| g.group == chrome_group)
            .expect("chrome");
        assert_eq!(chrome.bytes_freed, found.groups[chrome_group].size);
        assert_eq!(
            report.bytes_freed,
            report.groups.iter().map(|g| g.bytes_freed).sum::<u64>()
        );

        // The statistics record carries the rule ids and the same totals.
        let record = report.record(pc.disk.env.now, RunKind::Quick);
        assert_eq!(record.kind, RunKind::Quick);
        assert_eq!(record.bytes_freed, report.bytes_freed);
        assert_eq!(record.items_removed, report.removed);
        assert!(record.categories.contains_key("B-20") && !record.categories.contains_key("D-01"));

        // Now everything: the old temporary file goes, the new one stays.
        let again = scan(&pc);
        let report = with_control(|c| {
            clean_quick(
                &again,
                &again.all_ticked(),
                &pc.disk.env,
                &pc.ops,
                &pc.browser.env,
                c,
            )
        });
        assert!(!pc.temp_file.exists());
        assert!(pc.temp_file.with_file_name("new.tmp").exists());
        assert!(report.bytes_freed >= 4000);
    }

    #[test]
    fn q03_a_running_browser_is_shown_as_skipped_and_contributes_nothing() {
        let pc = pc();
        *pc.browser.rm_answer.lock().expect("lock") = vec![String::from("Some Browser")];
        let found = scan(&pc);
        let browser_groups: Vec<&QuickGroup> = found
            .groups
            .iter()
            .filter(|g| matches!(g.source, QuickSource::RunningBrowser { .. }))
            .collect();
        assert_eq!(browser_groups.len(), 2, "one line per running browser");
        for group in &browser_groups {
            assert!(!group.cleanable);
            assert_eq!((group.size, group.items), (0, 0));
            let note = group.note.as_deref().expect("note");
            assert!(
                note.starts_with("skipped — close ") && note.ends_with(" and scan again"),
                "{note}"
            );
        }
        assert!(
            found
                .groups
                .iter()
                .all(|g| !matches!(g.source, QuickSource::BrowserCache { .. }))
        );
        // Ticking such a group by force changes nothing.
        let all: Vec<usize> = (0..found.groups.len()).collect();
        let report =
            with_control(|c| clean_quick(&found, &all, &pc.disk.env, &pc.ops, &pc.browser.env, c));
        assert!(
            pc.chrome_profile
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .exists()
        );
        assert!(report.groups.iter().all(|g| g.browser.is_none()));
    }

    #[test]
    fn a_browser_started_after_the_scan_is_skipped_at_clean_time() {
        let pc = pc();
        let found = scan(&pc);
        *pc.browser.rm_answer.lock().expect("lock") = vec![String::from("Some Browser")];
        let report = with_control(|c| {
            clean_quick(
                &found,
                &found.all_ticked(),
                &pc.disk.env,
                &pc.ops,
                &pc.browser.env,
                c,
            )
        });
        assert!(
            pc.chrome_profile
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .exists()
        );
        let chrome = report
            .groups
            .iter()
            .find(|g| g.rule == "B-20")
            .expect("chrome");
        assert_eq!((chrome.bytes_freed, chrome.removed), (0, 0));
        assert_eq!(chrome.note.as_deref(), Some("skipped: in use"));
        // The disk part of the run is not affected.
        assert!(!pc.temp_file.exists());
    }

    #[test]
    fn a03_automatic_cleanup_is_quick_clean_with_everything_ticked() {
        let pc = pc();
        let report = with_control(|c| automatic_cleanup(&pc.disk.env, &pc.ops, &pc.browser.env, c));
        assert!(!pc.temp_file.exists());
        assert!(
            !pc.chrome_profile
                .join("Cache")
                .join("Cache_Data")
                .join("data_0")
                .exists()
        );
        assert!(pc.chrome_profile.join("History").is_file());
        // Nothing but the service-free, elevation-free categories ran.
        assert!(pc.ops.calls.borrow().is_empty());
        let record = report.record(pc.disk.env.now, RunKind::Automatic);
        assert_eq!(record.kind, RunKind::Automatic);
        assert!(
            record
                .categories
                .keys()
                .all(|id| ["D-01", "D-03", "B-20", "B-40"].contains(&id.as_str()))
        );
        assert_eq!(record.bytes_freed, report.bytes_freed);
    }
}
