//! The read-only scan report of the command line
//! (`cleancraft --scan-report <file>`).
//!
//! Runs every scan (G-02: a scan only reads) and keeps numbers only: counts
//! and sizes per rule id. No file name, path, site, registry text or program
//! name is put into the report, in the spirit of ST-02.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::browser::{BrowserEnv, RowStatus, scan_browsers};
use super::common::{Control, format_utc};
use super::disk::{CategoryStatus, DiskEnv, SystemOps, scan_disk};
use super::programs::{ProgramsEnv, list_programs};
use super::registry::{RegCategory, RegistryEnv, scan_registry};
use super::shortcuts::{ShortcutEnv, scan_shortcuts};

/// The value of `format` in the report.
pub const FORMAT: &str = "cleancraft-scan-report";
/// The value of `version` in the report.
pub const VERSION: u64 = 1;

/// Totals of one disk clean-up rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DiskTotals {
    /// Rows of this rule (more than one only for D-13).
    pub rows: u64,
    /// Rows that can be cleaned now.
    pub ready: u64,
    /// Rows that need administrator rights (G-07).
    pub needs_administrator: u64,
    /// Rows whose location is not usable (G-10).
    pub not_usable: u64,
    /// Items in the rows that can be cleaned.
    pub items: u64,
    /// Bytes in the rows that can be cleaned.
    pub size: u64,
}

/// Totals of one browser rule over all browsers and profiles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BrowserTotals {
    /// Rows of this rule.
    pub rows: u64,
    /// Rows that can be cleaned now.
    pub ready: u64,
    /// Cache rows: files. Database rows: table rows that would be removed.
    pub count: u64,
    /// Cache rows: bytes.
    pub size: u64,
}

/// The whole report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanReport {
    /// [`FORMAT`]
    pub format: &'static str,
    /// [`VERSION`]
    pub version: u64,
    /// When the scan finished (UTC).
    pub time_utc: String,
    /// Whether the process was elevated (G-03).
    pub elevated: bool,
    /// True if the scan was cancelled; the numbers are then incomplete.
    pub cancelled: bool,
    /// Disk clean-up, per rule id.
    pub disk: BTreeMap<String, DiskTotals>,
    /// Bytes that disk clean-up could free now.
    pub disk_total_size: u64,
    /// Number of detected browsers.
    pub browsers: u64,
    /// Number of detected browsers that are running (B-04).
    pub browsers_running: u64,
    /// Number of detected profiles.
    pub browser_profiles: u64,
    /// Browser clean-up, per rule id.
    pub browser: BTreeMap<String, BrowserTotals>,
    /// Broken registry entries, per rule id.
    pub registry: BTreeMap<String, u64>,
    /// Shortcut files examined.
    pub shortcuts_examined: u64,
    /// Broken shortcuts found.
    pub shortcuts_broken: u64,
    /// Bytes of the broken shortcut files.
    pub shortcuts_size: u64,
    /// Rows of the program list.
    pub programs: u64,
    /// Rows whose "Uninstall…" action is enabled (P-04).
    pub programs_uninstallable: u64,
}

/// The environments of the features, real or fixture.
pub struct ReportInputs<'a> {
    /// Disk clean-up.
    pub disk: &'a DiskEnv,
    /// Windows stores and services.
    pub ops: &'a dyn SystemOps,
    /// Browser clean-up.
    pub browser: &'a BrowserEnv,
    /// Registry.
    pub registry: &'a RegistryEnv<'a>,
    /// Shortcuts.
    pub shortcuts: &'a ShortcutEnv<'a>,
    /// Programs.
    pub programs: &'a ProgramsEnv<'a>,
}

/// Runs every scan and adds up the numbers. Changes nothing.
pub fn build_scan_report(
    inputs: &ReportInputs<'_>,
    now: DateTime<Utc>,
    control: &mut Control<'_>,
) -> ScanReport {
    let disk_scan = scan_disk(inputs.disk, inputs.ops, control);
    let mut disk: BTreeMap<String, DiskTotals> = BTreeMap::new();
    for row in &disk_scan.categories {
        let totals = disk.entry(row.id.clone()).or_default();
        totals.rows += 1;
        match row.status {
            CategoryStatus::Ready => {
                totals.ready += 1;
                totals.items += row.items;
                totals.size = totals.size.saturating_add(row.size);
            }
            CategoryStatus::NeedsAdministrator => totals.needs_administrator += 1,
            CategoryStatus::LocationNotUsable => totals.not_usable += 1,
            CategoryStatus::NotPresent | CategoryStatus::NotAvailable => {}
        }
    }

    let browser_scan = scan_browsers(inputs.browser, control);
    let mut browser: BTreeMap<String, BrowserTotals> = BTreeMap::new();
    let mut browser_profiles = 0;
    for info in &browser_scan.browsers {
        for profile in &info.profiles {
            browser_profiles += 1;
            for row in &profile.rows {
                let totals = browser.entry(row.rule.clone()).or_default();
                totals.rows += 1;
                if row.status == RowStatus::Ready {
                    totals.ready += 1;
                    totals.count += row.count;
                    totals.size = totals.size.saturating_add(row.size);
                }
            }
        }
    }

    let registry_scan = scan_registry(inputs.registry, control);
    let registry = RegCategory::ALL
        .iter()
        .map(|category| {
            (
                category.rule().to_owned(),
                registry_scan.count(*category) as u64,
            )
        })
        .collect();

    let shortcut_scan = scan_shortcuts(inputs.shortcuts, control);
    let programs = list_programs(inputs.programs);

    ScanReport {
        format: FORMAT,
        version: VERSION,
        time_utc: format_utc(now),
        elevated: inputs.disk.elevated,
        cancelled: control.cancelled(),
        disk_total_size: disk_scan.total_size(),
        disk,
        browsers: browser_scan.browsers.len() as u64,
        browsers_running: browser_scan
            .browsers
            .iter()
            .filter(|b| b.running.is_some())
            .count() as u64,
        browser_profiles,
        browser,
        registry,
        shortcuts_examined: shortcut_scan.examined,
        shortcuts_broken: shortcut_scan.shortcuts.len() as u64,
        shortcuts_size: shortcut_scan.shortcuts.iter().map(|s| s.size).sum(),
        programs: programs.len() as u64,
        programs_uninstallable: programs.iter().filter(|p| p.can_uninstall()).count() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::browser::tests::{chromium_profile, fixture as browser_fixture};
    use crate::engine::disk::tests::{FakeOps, fixture as disk_fixture};
    use crate::engine::programs::MsiSource;
    use crate::engine::registry::tests::Fixture as RegFixture;
    use crate::engine::shortcuts::tests::Fixture as LinkFixture;
    use crate::engine::testutil::{age, with_control, write_file};
    use crate::engine::win::msi::MsiProduct;
    use std::path::PathBuf;

    struct NoMsi;

    impl MsiSource for NoMsi {
        fn user_products(&self) -> Vec<MsiProduct> {
            Vec::new()
        }
        fn is_known_product(&self, _product_code: &str) -> bool {
            false
        }
    }

    #[test]
    fn the_report_holds_numbers_per_rule_and_no_names() {
        let disk = disk_fixture();
        let temp = PathBuf::from(disk.env.tmp_var.clone().expect("tmp"));
        let secret = temp.join("very-private-name.tmp");
        write_file(&secret, &[0u8; 1234]);
        age(&secret, disk.env.now, 30);
        let browser = browser_fixture();
        let chrome = browser
            .env
            .local_app_data
            .join("Google")
            .join("Chrome")
            .join("User Data");
        chromium_profile(&chrome, "Default");
        let reg = RegFixture::new();
        reg.populate();
        let links = LinkFixture::new();
        links.link(&links.desktop.join("Private Shortcut.lnk"), &links.gone);
        let system_dir = reg.tmp.path().join("System32");
        let registry_env = reg.env(true);
        let shortcut_env = links.env(true);
        let programs_env = ProgramsEnv {
            roots: &reg.roots,
            paths: registry_env.paths,
            msi: &NoMsi,
            system_dir: &system_dir,
            elevated: false,
        };
        let ops = FakeOps::default();
        let inputs = ReportInputs {
            disk: &disk.env,
            ops: &ops,
            browser: &browser.env,
            registry: &registry_env,
            shortcuts: &shortcut_env,
            programs: &programs_env,
        };
        let report = with_control(|c| build_scan_report(&inputs, disk.env.now, c));

        assert_eq!(report.disk["D-01"].ready, 1);
        assert_eq!(
            (report.disk["D-01"].items, report.disk["D-01"].size),
            (1, 1234)
        );
        assert!(
            !report.disk.contains_key("D-09") && !report.disk.contains_key("D-10"),
            "not part of this version"
        );
        assert!(report.disk_total_size >= 1234);
        assert_eq!(
            (
                report.browsers,
                report.browser_profiles,
                report.browsers_running
            ),
            (1, 1, 0)
        );
        assert_eq!(report.browser["B-20"].rows, 1);
        assert!(report.browser["B-20"].size > 0);
        assert!(report.browser.contains_key("B-21") && report.browser.contains_key("B-22"));
        assert_eq!(report.registry.len(), RegCategory::ALL.len());
        assert!(report.registry.values().sum::<u64>() > 0);
        assert_eq!(report.shortcuts_broken, 1);
        assert!(report.shortcuts_examined >= 1 && report.shortcuts_size > 0);
        assert!(!report.cancelled);

        // Numbers only: nothing of what the fixtures are called shows up.
        let text = serde_json::to_string_pretty(&report).expect("json");
        for name in [
            "very-private-name",
            "Private Shortcut",
            "gone.exe",
            "alive",
            "Default",
            "Chrome",
            "tester",
        ] {
            assert!(!text.contains(name), "{name} in {text}");
        }
        assert!(text.contains("\"format\": \"cleancraft-scan-report\""));
        // The scan changed nothing.
        assert!(secret.is_file());
        assert!(links.desktop.join("Private Shortcut.lnk").is_file());
    }
}
