//! Statistics records and log lines for finished runs (sections 10 and 12).
//!
//! Implements ST-01 (one record per cleaning run, with the three numbers
//! per category id), ST-02 (numbers only: no record function reads a name,
//! path, site or registry text), ST-04 (shredded bytes count as freed;
//! restores are not recorded, so there is no function for them) and F-06
//! (the log holds times, rule ids, counts, sizes and error codes, and a full
//! path only for an item that failed).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use super::browser::RowResult;
use super::common::ItemOutcome;
use super::datafiles::Logger;
use super::disk::CategoryClean;
use super::fsclean::CleanReport;
use super::registry::backup::RemovalReport;
use super::shortcuts::ShortcutRemoval;
use super::shredder::{Method, ShredOutcome, ShredReport};
use super::stats::{CategoryNumbers, RunKind, RunRecord};

/// The category id used for removed shortcuts.
pub const SHORTCUT_CATEGORY: &str = "S-08";

/// The category id used for removed worktrees.
pub const WORKTREE_CATEGORY: &str = "W-10";

/// Adds numbers to a category.
fn add(
    categories: &mut BTreeMap<String, CategoryNumbers>,
    id: &str,
    bytes: u64,
    removed: u64,
    skipped: u64,
) {
    let numbers = categories.entry(id.to_owned()).or_default();
    numbers.bytes = numbers.bytes.saturating_add(bytes);
    numbers.removed = numbers.removed.saturating_add(removed);
    numbers.skipped = numbers.skipped.saturating_add(skipped);
}

/// Collects the numbers of disk clean-up rows. Rows of the same rule (the
/// D-13 handlers) are added up under the rule id.
pub fn disk_numbers(categories: &mut BTreeMap<String, CategoryNumbers>, results: &[CategoryClean]) {
    for result in results {
        add(
            categories,
            &result.id,
            result.report.bytes_freed,
            result.report.removed,
            result.report.skipped,
        );
    }
}

/// Collects the numbers of browser rows. Profiles and browsers are added up
/// under the rule id.
pub fn browser_numbers(categories: &mut BTreeMap<String, CategoryNumbers>, results: &[RowResult]) {
    for result in results {
        add(
            categories,
            &result.rule,
            result.bytes_freed,
            result.removed,
            result.skipped,
        );
    }
}

/// The record of a disk clean-up run.
pub fn disk_record(time: DateTime<Utc>, results: &[CategoryClean]) -> RunRecord {
    let mut categories = BTreeMap::new();
    disk_numbers(&mut categories, results);
    RunRecord::new(time, RunKind::Disk, categories)
}

/// The record of a browser clean-up run (the results of all profiles).
pub fn browser_record(time: DateTime<Utc>, results: &[RowResult]) -> RunRecord {
    let mut categories = BTreeMap::new();
    browser_numbers(&mut categories, results);
    RunRecord::new(time, RunKind::Browser, categories)
}

/// The record of a registry removal. Registry entries free no bytes.
pub fn registry_record(time: DateTime<Utc>, report: &RemovalReport) -> RunRecord {
    let mut categories = BTreeMap::new();
    for result in &report.results {
        let removed = result.outcome.is_some_and(|o| o.is_removed());
        add(
            &mut categories,
            result.category.rule(),
            0,
            u64::from(removed),
            u64::from(!removed),
        );
    }
    RunRecord::new(time, RunKind::Registry, categories)
}

/// The record of a shortcut removal.
pub fn shortcuts_record(time: DateTime<Utc>, removal: &ShortcutRemoval) -> RunRecord {
    let mut categories = BTreeMap::new();
    add(
        &mut categories,
        SHORTCUT_CATEGORY,
        removal.bytes,
        removal.moved,
        removal.skipped,
    );
    RunRecord::new(time, RunKind::Shortcuts, categories)
}

/// The record of a removal of worktrees.
pub fn worktrees_record(time: DateTime<Utc>, report: &CleanReport) -> RunRecord {
    let mut categories = BTreeMap::new();
    add(
        &mut categories,
        WORKTREE_CATEGORY,
        report.bytes_freed,
        report.removed,
        report.skipped,
    );
    RunRecord::new(time, RunKind::Worktrees, categories)
}

/// The record of a shredder run, per method used (ST-04).
pub fn shredder_record(time: DateTime<Utc>, method: Method, report: &ShredReport) -> RunRecord {
    let mut categories = BTreeMap::new();
    for result in &report.results {
        let shredded = result.outcome == ShredOutcome::Shredded;
        add(
            &mut categories,
            result.method_used.unwrap_or(method).id(),
            result.bytes,
            u64::from(shredded),
            u64::from(!shredded),
        );
    }
    RunRecord::new(time, RunKind::Shredder, categories)
}

/// An item that failed, for the log (F-06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedItem {
    /// Rule id.
    pub rule: String,
    /// Full path of the file, or the registry key.
    pub path: String,
    /// The result text, for example `failed: 5`.
    pub result: String,
}

fn failed_in_report(rule: &str, report: &CleanReport, into: &mut Vec<FailedItem>) {
    for item in &report.results {
        if matches!(item.outcome, ItemOutcome::Failed(_)) {
            into.push(FailedItem {
                rule: rule.to_owned(),
                path: item.path.clone(),
                result: item.outcome.to_string(),
            });
        }
    }
}

/// The failed items of disk clean-up rows.
pub fn failed_in_disk(results: &[CategoryClean]) -> Vec<FailedItem> {
    let mut failed = Vec::new();
    for result in results {
        failed_in_report(&result.id, &result.report, &mut failed);
    }
    failed
}

/// The failed cache files of browser rows.
pub fn failed_in_browser(results: &[RowResult]) -> Vec<FailedItem> {
    let mut failed = Vec::new();
    for result in results {
        if let Some(details) = &result.details {
            failed_in_report(&result.rule, details, &mut failed);
        }
    }
    failed
}

/// The failed entries of a registry removal.
pub fn failed_in_registry(report: &RemovalReport) -> Vec<FailedItem> {
    report
        .results
        .iter()
        .filter_map(|result| match result.outcome {
            Some(outcome @ ItemOutcome::Failed(_)) => Some(FailedItem {
                rule: result.category.rule().to_owned(),
                path: result.key.clone(),
                result: outcome.to_string(),
            }),
            _ => None,
        })
        .collect()
}

/// The failed shortcuts of a shortcut removal.
pub fn failed_in_shortcuts(removal: &ShortcutRemoval) -> Vec<FailedItem> {
    removal
        .results
        .iter()
        .filter_map(|result| match result.outcome {
            Some(outcome @ ItemOutcome::Failed(_)) => Some(FailedItem {
                rule: SHORTCUT_CATEGORY.to_owned(),
                path: result.path.clone(),
                result: outcome.to_string(),
            }),
            _ => None,
        })
        .collect()
}

/// The worktrees that could not be removed.
pub fn failed_in_worktrees(report: &CleanReport) -> Vec<FailedItem> {
    let mut failed = Vec::new();
    failed_in_report(WORKTREE_CATEGORY, report, &mut failed);
    failed
}

/// The failed files of a shredder run.
pub fn failed_in_shredder(method: Method, report: &ShredReport) -> Vec<FailedItem> {
    report
        .results
        .iter()
        .filter(|result| matches!(result.outcome, ShredOutcome::Failed(_)))
        .map(|result| FailedItem {
            rule: result.method_used.unwrap_or(method).id().to_owned(),
            path: result.path.clone(),
            result: result.outcome.to_string(),
        })
        .collect()
}

/// Writes a finished run to the log (F-06): one line with the numbers of
/// the record, then one line per failed item with its path.
pub fn log_run(logger: &Logger, time: DateTime<Utc>, record: &RunRecord, failed: &[FailedItem]) {
    let mut line = format!(
        "run {:?}: freed {} bytes, removed {}, skipped {}",
        record.kind, record.bytes_freed, record.items_removed, record.items_skipped
    )
    .to_lowercase();
    for (id, numbers) in &record.categories {
        line.push_str(&format!(
            "; {id} {}/{}/{}",
            numbers.bytes, numbers.removed, numbers.skipped
        ));
    }
    logger.event(time, &line);
    for item in failed {
        logger.failed_item(time, &item.rule, &item.path, &item.result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::browser::RowKind;
    use crate::engine::browser::db::DbOutcome;
    use crate::engine::common::ItemOutcome;
    use crate::engine::fsclean::CleanReport;
    use crate::engine::shredder::{Refusal, ShredResult};
    use chrono::TimeZone;

    fn time() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 5, 4, 3, 2, 1)
            .single()
            .expect("time")
    }

    fn category(id: &str, removed_sizes: &[u64], skipped: u64) -> CategoryClean {
        let mut report = CleanReport::default();
        for size in removed_sizes {
            report.push(
                String::from(r"C:\secret\name.tmp"),
                *size,
                ItemOutcome::Removed,
            );
        }
        for _ in 0..skipped {
            report.push(
                String::from(r"C:\secret\busy.tmp"),
                99,
                ItemOutcome::SkippedInUse,
            );
        }
        CategoryClean {
            id: id.to_owned(),
            instance: Some(String::from("Secret Handler")),
            name: String::from("Secret name"),
            report,
            note: None,
        }
    }

    #[test]
    fn st01_totals_are_the_sums_of_the_categories() {
        let results = [
            category("D-01", &[10, 20], 1),
            category("D-13", &[5], 0),
            category("D-13", &[7], 2),
        ];
        let record = disk_record(time(), &results);
        assert_eq!(record.kind, RunKind::Disk);
        assert_eq!(record.time_utc, "2026-05-04T03:02:01Z");
        assert_eq!(
            (
                record.bytes_freed,
                record.items_removed,
                record.items_skipped
            ),
            (42, 4, 3)
        );
        assert_eq!(
            record.categories["D-13"],
            CategoryNumbers {
                bytes: 12,
                removed: 2,
                skipped: 2
            }
        );
        // Skipped items add no bytes (G-22).
        assert_eq!(record.categories["D-01"].bytes, 30);
    }

    #[test]
    fn f06_the_log_holds_a_path_only_for_a_failed_item() {
        use crate::engine::datafiles::DataDir;
        use crate::engine::testutil::TempDir;
        let tmp = TempDir::new("records");
        let data = DataDir::new(tmp.path().join("data"));
        let mut result = category("D-01", &[10], 1);
        result.report.push(
            String::from(r"C:\fixture\stuck.tmp"),
            7,
            ItemOutcome::Failed(1224),
        );
        let results = [result];
        let record = disk_record(time(), &results);
        let failed = failed_in_disk(&results);
        assert_eq!(failed.len(), 1);
        log_run(&Logger::new(&data), time(), &record, &failed);
        let log = std::fs::read_to_string(data.log_file()).expect("log");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0]
                .starts_with("2026-05-04T03:02:01Z run disk: freed 10 bytes, removed 1, skipped 2")
        );
        assert!(lines[0].contains("D-01 10/1/2"));
        assert!(lines[1].contains("D-01 failed: 1224") && lines[1].contains("stuck.tmp"));
        // Removed and skipped items leave no path behind.
        assert!(!log.contains("name.tmp") && !log.contains("busy.tmp") && !log.contains("Secret"));
    }

    #[test]
    fn st02_records_hold_no_names() {
        let record = disk_record(time(), &[category("D-13", &[1], 1)]);
        let text = serde_json::to_string(&record).expect("json");
        assert!(
            !text.contains("secret") && !text.contains("Secret"),
            "{text}"
        );
    }

    #[test]
    fn browser_and_shredder_records() {
        let row = |rule: &str, bytes: u64, removed: u64, skipped: u64| RowResult {
            kind: RowKind::Cache,
            rule: rule.to_owned(),
            outcome: DbOutcome::Cleaned,
            bytes_freed: bytes,
            removed,
            skipped,
            details: None,
            schema_version: None,
        };
        let record = browser_record(
            time(),
            &[
                row("B-20", 100, 3, 1),
                row("B-20", 50, 1, 0),
                row("B-21", 0, 9, 0),
            ],
        );
        assert_eq!(record.kind, RunKind::Browser);
        assert_eq!(
            record.categories["B-20"],
            CategoryNumbers {
                bytes: 150,
                removed: 4,
                skipped: 1
            }
        );
        assert_eq!(record.items_removed, 13);

        let shred = |outcome: ShredOutcome, bytes: u64, method_used: Option<Method>| ShredResult {
            path: String::from(r"C:\private\diary.txt"),
            outcome,
            bytes,
            method_used,
        };
        let report = ShredReport {
            results: vec![
                shred(ShredOutcome::Shredded, 40, None),
                shred(ShredOutcome::Shredded, 2, Some(Method::OnePassRandom)),
                shred(ShredOutcome::Refused(Refusal::InUse), 0, None),
            ],
            shredded: 2,
            bytes: 42,
            not_shredded: 1,
            cancelled: false,
        };
        let record = shredder_record(time(), Method::OnePassZeros, &report);
        assert_eq!(record.kind, RunKind::Shredder);
        // ST-04: shredded bytes count as freed.
        assert_eq!(
            (
                record.bytes_freed,
                record.items_removed,
                record.items_skipped
            ),
            (42, 2, 1)
        );
        assert_eq!(
            record.categories["M-1"],
            CategoryNumbers {
                bytes: 40,
                removed: 1,
                skipped: 1
            }
        );
        assert_eq!(
            record.categories["M-2"],
            CategoryNumbers {
                bytes: 2,
                removed: 1,
                skipped: 0
            }
        );
        assert!(
            !serde_json::to_string(&record)
                .expect("json")
                .contains("diary")
        );
    }
}
