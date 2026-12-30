//! Statistics (section 10) and their file (F-05).
//!
//! Implements ST-01 (one record per cleaning run), ST-02 (numbers only: the
//! record type has no field that could hold a name, path, site or registry
//! data), ST-03 (at most 5,000 records; older ones are merged per month) and
//! ST-04 (shredded bytes count as freed; restores are not recorded).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::common::{EngineError, format_utc, parse_utc};
use super::datafiles::{DataDir, Loaded, read_json, write_json_atomic};

const FORMAT: &str = "cleancraft-stats";
const VERSION: u64 = 1;

/// Largest number of run records kept (ST-03, OC-82).
pub const MAX_RECORDS: usize = 5000;

/// The feature a run belongs to (ST-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunKind {
    /// Quick clean.
    Quick,
    /// Disk clean-up.
    Disk,
    /// Browser clean-up.
    Browser,
    /// Broken registry entries.
    Registry,
    /// Broken shortcuts.
    Shortcuts,
    /// Old worktrees of AI coding tools.
    Worktrees,
    /// Data shredder.
    Shredder,
    /// Automatic clean-up.
    Automatic,
}

/// The three numbers kept per category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CategoryNumbers {
    /// Bytes freed.
    pub bytes: u64,
    /// Items removed.
    pub removed: u64,
    /// Items skipped.
    pub skipped: u64,
}

/// One record of `stats.json` (F-05).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    /// When the run finished (UTC).
    pub time_utc: String,
    /// The feature.
    pub kind: RunKind,
    /// Bytes freed in total.
    pub bytes_freed: u64,
    /// Items removed in total.
    pub items_removed: u64,
    /// Items skipped in total.
    pub items_skipped: u64,
    /// The same three numbers per category id (for example `D-01`).
    pub categories: BTreeMap<String, CategoryNumbers>,
}

impl RunRecord {
    /// Builds a record from per-category numbers; the totals are their sums.
    pub fn new(
        time: DateTime<Utc>,
        kind: RunKind,
        categories: BTreeMap<String, CategoryNumbers>,
    ) -> RunRecord {
        let mut record = RunRecord {
            time_utc: format_utc(time),
            kind,
            bytes_freed: 0,
            items_removed: 0,
            items_skipped: 0,
            categories,
        };
        for n in record.categories.values() {
            record.bytes_freed = record.bytes_freed.saturating_add(n.bytes);
            record.items_removed = record.items_removed.saturating_add(n.removed);
            record.items_skipped = record.items_skipped.saturating_add(n.skipped);
        }
        record
    }

    fn time(&self) -> Option<DateTime<Utc>> {
        parse_utc(&self.time_utc)
    }
}

#[derive(Serialize, Deserialize)]
struct StatsFile {
    format: String,
    version: u64,
    runs: Vec<RunRecord>,
}

/// Totals shown on the statistics page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Totals {
    /// Space freed, in bytes.
    pub bytes_freed: u64,
    /// Items removed.
    pub items_removed: u64,
    /// Items skipped.
    pub items_skipped: u64,
    /// Number of runs (merged records count once).
    pub runs: u64,
}

impl Totals {
    fn add(&mut self, r: &RunRecord) {
        self.bytes_freed = self.bytes_freed.saturating_add(r.bytes_freed);
        self.items_removed = self.items_removed.saturating_add(r.items_removed);
        self.items_skipped = self.items_skipped.saturating_add(r.items_skipped);
        self.runs += 1;
    }
}

/// Space freed in one calendar month (UTC), for the bar chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MonthBar {
    /// Year.
    pub year: i32,
    /// Month, 1 to 12.
    pub month: u32,
    /// Bytes freed in that month.
    pub bytes_freed: u64,
}

/// Everything the statistics page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatsSummary {
    /// All time.
    pub all_time: Totals,
    /// The last 30 days.
    pub last_30_days: Totals,
    /// The last 12 calendar months, oldest first, including empty months.
    pub months: Vec<MonthBar>,
    /// Totals per feature.
    pub per_kind: BTreeMap<RunKind, Totals>,
}

/// The statistics and whether they may be saved (F-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsStore {
    /// Run records, oldest first.
    pub runs: Vec<RunRecord>,
    writable: bool,
}

fn month_start(time: DateTime<Utc>) -> Option<DateTime<Utc>> {
    NaiveDate::from_ymd_opt(time.year(), time.month(), 1)?
        .and_hms_opt(0, 0, 0)
        .map(|n| n.and_utc())
}

impl StatsStore {
    /// Reads `stats.json`. A missing or damaged file gives empty statistics;
    /// a file with an unknown version gives empty statistics that cannot be
    /// saved.
    pub fn load(data: &DataDir) -> StatsStore {
        match read_json::<StatsFile>(&data.stats_file(), FORMAT, VERSION) {
            Loaded::Present(file) => StatsStore {
                runs: file.runs,
                writable: true,
            },
            Loaded::Missing | Loaded::Damaged(_) => StatsStore {
                runs: Vec::new(),
                writable: true,
            },
            Loaded::UnknownVersion => StatsStore {
                runs: Vec::new(),
                writable: false,
            },
        }
    }

    /// False when the existing file has an unknown version and is therefore
    /// left alone.
    pub fn is_writable(&self) -> bool {
        self.writable
    }

    /// Appends one record (ST-01) and applies the size limit (ST-03).
    pub fn record(&mut self, record: RunRecord) {
        self.runs.push(record);
        self.compact(MAX_RECORDS);
    }

    /// ST-03: when more than `limit` records exist, the oldest surplus
    /// records are merged into one record per month and feature, dated at
    /// the first instant of that month.
    fn compact(&mut self, limit: usize) {
        if self.runs.len() <= limit {
            return;
        }
        self.runs.sort_by_key(|r| r.time());
        let surplus = self.runs.len() - limit;
        // Merging replaces `surplus + merged` records by `merged` records, so
        // take enough old records for the result to fit.
        let mut take = surplus;
        loop {
            let old = self.runs.get(..take).unwrap_or(&[]);
            let groups: std::collections::BTreeSet<(Option<DateTime<Utc>>, RunKind)> = old
                .iter()
                .map(|r| (r.time().and_then(month_start), r.kind))
                .collect();
            let after = self.runs.len() - take + groups.len();
            if after <= limit || take >= self.runs.len() {
                break;
            }
            take = (take + (after - limit)).min(self.runs.len());
        }
        let rest = self.runs.split_off(take);
        let mut merged: BTreeMap<(String, RunKind), RunRecord> = BTreeMap::new();
        for r in self.runs.drain(..) {
            let stamp = r
                .time()
                .and_then(month_start)
                .map(format_utc)
                .unwrap_or_else(|| r.time_utc.clone());
            let target = merged
                .entry((stamp.clone(), r.kind))
                .or_insert_with(|| RunRecord {
                    time_utc: stamp,
                    kind: r.kind,
                    bytes_freed: 0,
                    items_removed: 0,
                    items_skipped: 0,
                    categories: BTreeMap::new(),
                });
            target.bytes_freed = target.bytes_freed.saturating_add(r.bytes_freed);
            target.items_removed = target.items_removed.saturating_add(r.items_removed);
            target.items_skipped = target.items_skipped.saturating_add(r.items_skipped);
            for (id, n) in r.categories {
                let c = target.categories.entry(id).or_default();
                c.bytes = c.bytes.saturating_add(n.bytes);
                c.removed = c.removed.saturating_add(n.removed);
                c.skipped = c.skipped.saturating_add(n.skipped);
            }
        }
        self.runs = merged.into_values().collect();
        self.runs.extend(rest);
        self.runs.sort_by_key(|r| r.time());
    }

    /// Writes `stats.json` (F-03, F-05).
    pub fn save(&self, data: &DataDir) -> Result<(), EngineError> {
        if !self.writable {
            return Err(EngineError::Refused(String::from(
                "The statistics file was written by another version of CleanCraft and is left unchanged.",
            )));
        }
        write_json_atomic(
            &data.stats_file(),
            &StatsFile {
                format: FORMAT.to_owned(),
                version: VERSION,
                runs: self.runs.clone(),
            },
        )
    }

    /// "Reset statistics": removes all records.
    pub fn reset(&mut self) {
        self.runs.clear();
    }

    /// Computes the numbers of the statistics page for the moment `now`.
    pub fn summary(&self, now: DateTime<Utc>) -> StatsSummary {
        let mut all_time = Totals::default();
        let mut last_30_days = Totals::default();
        let mut per_kind: BTreeMap<RunKind, Totals> = BTreeMap::new();
        let since = now.checked_sub_signed(Duration::days(30));
        let mut months: Vec<MonthBar> = Vec::new();
        if let Some(this_month) = month_start(now) {
            for back in (0..12u32).rev() {
                if let Some(m) = this_month.checked_sub_months(Months::new(back)) {
                    months.push(MonthBar {
                        year: m.year(),
                        month: m.month(),
                        bytes_freed: 0,
                    });
                }
            }
        }
        for r in &self.runs {
            all_time.add(r);
            per_kind.entry(r.kind).or_default().add(r);
            let Some(t) = r.time() else { continue };
            if since.is_some_and(|s| t >= s) && t <= now {
                last_30_days.add(r);
            }
            if let Some(bar) = months
                .iter_mut()
                .find(|b| b.year == t.year() && b.month == t.month())
            {
                bar.bytes_freed = bar.bytes_freed.saturating_add(r.bytes_freed);
            }
        }
        StatsSummary {
            all_time,
            last_30_days,
            months,
            per_kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::TempDir;

    fn record(time: &str, kind: RunKind, bytes: u64) -> RunRecord {
        let mut categories = BTreeMap::new();
        categories.insert(
            String::from("D-01"),
            CategoryNumbers {
                bytes,
                removed: 2,
                skipped: 1,
            },
        );
        RunRecord::new(parse_utc(time).expect("time"), kind, categories)
    }

    #[test]
    fn file_has_the_documented_shape_and_round_trips() {
        let tmp = TempDir::new("stats");
        let data = DataDir::new(tmp.path());
        let mut store = StatsStore::load(&data);
        store.record(record("2026-12-27T10:15:00Z", RunKind::Quick, 100));
        store.save(&data).expect("save");
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(data.stats_file()).expect("read")).expect("json");
        assert_eq!(json["format"], "cleancraft-stats");
        assert_eq!(json["version"], 1);
        let run = &json["runs"][0];
        assert_eq!(run["kind"], "quick");
        assert_eq!(run["time_utc"], "2026-12-27T10:15:00Z");
        assert_eq!(run["bytes_freed"], 100);
        assert_eq!(run["items_removed"], 2);
        assert_eq!(run["items_skipped"], 1);
        assert_eq!(run["categories"]["D-01"]["bytes"], 100);
        // ST-02: a record has exactly the documented numeric fields.
        let keys: Vec<&str> = run
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "bytes_freed",
                "categories",
                "items_removed",
                "items_skipped",
                "kind",
                "time_utc"
            ]
        );
        assert_eq!(StatsStore::load(&data), store);
    }

    #[test]
    fn surplus_records_are_merged_per_month_without_losing_numbers() {
        let mut store = StatsStore {
            runs: Vec::new(),
            writable: true,
        };
        for day in 1..=20 {
            store.runs.push(record(
                &format!("2026-01-{day:02}T08:00:00Z"),
                RunKind::Disk,
                10,
            ));
        }
        for day in 1..=10 {
            store.runs.push(record(
                &format!("2026-02-{day:02}T08:00:00Z"),
                RunKind::Quick,
                5,
            ));
        }
        let before = store.summary(parse_utc("2026-03-01T00:00:00Z").expect("time"));
        store.compact(12);
        assert!(store.runs.len() <= 12);
        let after = store.summary(parse_utc("2026-03-01T00:00:00Z").expect("time"));
        assert_eq!(after.all_time.bytes_freed, before.all_time.bytes_freed);
        assert_eq!(after.all_time.items_removed, before.all_time.items_removed);
        assert_eq!(after.months, before.months);
        assert_eq!(
            after.per_kind[&RunKind::Disk].bytes_freed,
            before.per_kind[&RunKind::Disk].bytes_freed
        );
        // The newest records are still individual records.
        assert_eq!(
            store.runs.last().expect("last").time_utc,
            "2026-02-10T08:00:00Z"
        );
        // A merged record sits at the start of its month.
        assert_eq!(
            store.runs.first().expect("first").time_utc,
            "2026-01-01T00:00:00Z"
        );
    }

    #[test]
    fn summary_windows() {
        let mut store = StatsStore {
            runs: Vec::new(),
            writable: true,
        };
        store.record(record("2025-11-30T00:00:00Z", RunKind::Disk, 1000));
        store.record(record("2026-11-01T00:00:00Z", RunKind::Browser, 100));
        store.record(record("2026-12-20T00:00:00Z", RunKind::Quick, 10));
        let s = store.summary(parse_utc("2026-12-27T00:00:00Z").expect("time"));
        assert_eq!(s.all_time.bytes_freed, 1110);
        assert_eq!(s.last_30_days.bytes_freed, 10);
        assert_eq!(s.months.len(), 12);
        assert_eq!(s.months.last().expect("december").bytes_freed, 10);
        assert_eq!(s.months.iter().map(|m| m.bytes_freed).sum::<u64>(), 110);
        assert_eq!(s.per_kind.len(), 3);
        store.reset();
        assert_eq!(store.summary(Utc::now()).all_time, Totals::default());
    }

    #[test]
    fn unknown_version_is_left_alone() {
        let tmp = TempDir::new("stats");
        let data = DataDir::new(tmp.path());
        let foreign = br#"{ "format": "cleancraft-stats", "version": 7, "runs": [] }"#;
        std::fs::write(data.stats_file(), foreign).expect("write");
        let store = StatsStore::load(&data);
        assert!(!store.is_writable());
        assert!(store.save(&data).is_err());
        assert_eq!(std::fs::read(data.stats_file()).expect("read"), foreign);
    }
}
