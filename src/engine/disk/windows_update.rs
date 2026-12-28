//! Procedure D-20: the Windows Update download cache.
//!
//! Follows Microsoft's troubleshooting procedure, restricted to the
//! `Download` folder: (1) note whether `wuauserv` and `bits` are running,
//! (2) stop those that are and wait up to 30 s each, aborting if one does
//! not stop or reports dependent services, (3) delete the folder content
//! under G-12..G-20, (4) start again exactly the services that were running.
//! Step 4 runs even if step 3 fails or is cancelled.

use std::time::Duration;

use super::SystemOps;
use crate::engine::common::Control;
use crate::engine::fsclean::CleanReport;
use crate::engine::win;

/// The services the procedure stops.
pub const SERVICES: [&str; 2] = ["wuauserv", "bits"];

/// How long to wait for one service to stop (OC-36).
pub const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// Restarts the stopped services when it goes out of scope, so that step 4
/// cannot be skipped.
struct Restart<'a> {
    ops: &'a dyn SystemOps,
    stopped: Vec<&'static str>,
    failures: Vec<String>,
}

impl Restart<'_> {
    fn restart(&mut self) {
        for name in std::mem::take(&mut self.stopped) {
            match self.ops.service_start(name) {
                Ok(()) | Err(win::ERROR_SERVICE_ALREADY_RUNNING) => {}
                Err(code) => self.failures.push(format!(
                    "The service {name} could not be started again (Windows error {code})."
                )),
            }
        }
    }
}

impl Drop for Restart<'_> {
    fn drop(&mut self) {
        self.restart();
    }
}

/// Runs the procedure around `delete`, which performs step 3. Returns the
/// report of step 3 (`None` if the category was aborted before deleting) and
/// a note for the user when something did not go as planned.
pub fn run(
    ops: &dyn SystemOps,
    control: &mut Control<'_>,
    delete: impl FnOnce(&mut Control<'_>) -> CleanReport,
) -> (Option<CleanReport>, Option<String>) {
    // Step 1
    let mut running: Vec<&'static str> = Vec::new();
    for name in SERVICES {
        match ops.service_running(name) {
            Ok(true) => running.push(name),
            Ok(false) | Err(win::ERROR_SERVICE_DOES_NOT_EXIST) => {}
            Err(code) => {
                return (
                    None,
                    Some(format!(
                        "Not cleaned: the state of the service {name} could not be read (Windows error {code})."
                    )),
                );
            }
        }
    }
    // Step 2
    let mut restart = Restart {
        ops,
        stopped: Vec::new(),
        failures: Vec::new(),
    };
    for name in running {
        match ops.service_stop(name, STOP_TIMEOUT) {
            Ok(()) | Err(win::ERROR_SERVICE_NOT_ACTIVE) => restart.stopped.push(name),
            Err(code) => {
                let why = match code {
                    win::ERROR_DEPENDENT_SERVICES_RUNNING => {
                        String::from("other running services depend on it")
                    }
                    win::ERROR_TIMEOUT => String::from("it did not stop within 30 seconds"),
                    other => format!("Windows error {other}"),
                };
                // Services already stopped are started again before leaving.
                restart.restart();
                let mut note =
                    format!("Not cleaned: the service {name} could not be stopped ({why}).");
                for failure in &restart.failures {
                    note.push(' ');
                    note.push_str(failure);
                }
                return (None, Some(note));
            }
        }
    }
    // Step 3
    let report = delete(control);
    // Step 4
    restart.restart();
    let note = if restart.failures.is_empty() {
        None
    } else {
        Some(restart.failures.join(" "))
    };
    (Some(report), note)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOps, fixture};
    use super::super::{CategoryStatus, clean_category, scan_categories};
    use super::*;
    use crate::engine::common::ItemOutcome;
    use crate::engine::testutil::{with_control, write_file};
    use std::cell::RefCell;

    fn calls(ops: &FakeOps) -> Vec<String> {
        ops.calls.borrow().clone()
    }

    #[test]
    fn only_running_services_are_stopped_and_started_again() {
        let f = fixture();
        let download = f.env.windows.join("SoftwareDistribution").join("Download");
        write_file(&download.join("pkg").join("update.cab"), b"12345678");
        let data_store = f.env.windows.join("SoftwareDistribution").join("DataStore");
        write_file(&data_store.join("DataStore.edb"), b"history");
        let ops = FakeOps {
            running: RefCell::new(vec![String::from("wuauserv")]),
            ..FakeOps::default()
        };
        let scan = with_control(|c| scan_categories(&["D-08"], &f.env, &ops, c));
        let row = &scan.categories[0];
        assert_eq!(row.status, CategoryStatus::Ready);
        assert!(row.needs_elevation);
        assert!(row.confirm_note.is_some());
        let cleaned = with_control(|c| clean_category(row, &f.env, &ops, c));
        assert_eq!(calls(&ops), ["stop wuauserv", "start wuauserv"]);
        assert_eq!(cleaned.report.bytes_freed, 8);
        assert!(download.exists(), "the Download folder itself stays");
        assert!(!download.join("pkg").exists());
        assert!(
            data_store.join("DataStore.edb").exists(),
            "the data store is left alone"
        );
        assert_eq!(*ops.running.borrow(), ["wuauserv"]);
    }

    #[test]
    fn a_service_that_does_not_stop_aborts_and_restarts_the_others() {
        let f = fixture();
        let file = f
            .env
            .windows
            .join("SoftwareDistribution")
            .join("Download")
            .join("update.cab");
        write_file(&file, b"1234");
        let ops = FakeOps {
            running: RefCell::new(vec![String::from("wuauserv"), String::from("bits")]),
            stop_fails: vec![(String::from("bits"), win::ERROR_DEPENDENT_SERVICES_RUNNING)],
            ..FakeOps::default()
        };
        let scan = with_control(|c| scan_categories(&["D-08"], &f.env, &ops, c));
        let cleaned = with_control(|c| clean_category(&scan.categories[0], &f.env, &ops, c));
        assert_eq!(
            calls(&ops),
            ["stop wuauserv", "stop bits", "start wuauserv"]
        );
        assert!(file.exists());
        assert_eq!(cleaned.report.removed, 0);
        assert_eq!(cleaned.report.results[0].outcome, ItemOutcome::SkippedInUse);
        assert!(cleaned.note.expect("note").contains("depend"));
    }

    #[test]
    fn services_are_restarted_when_the_delete_step_is_cancelled() {
        let ops = FakeOps {
            running: RefCell::new(vec![String::from("bits")]),
            ..FakeOps::default()
        };
        let (report, note) = with_control(|c| {
            run(&ops, c, |_| CleanReport {
                cancelled: true,
                ..CleanReport::default()
            })
        });
        assert!(report.expect("report").cancelled);
        assert!(note.is_none());
        assert_eq!(calls(&ops), ["stop bits", "start bits"]);
    }

    #[test]
    fn nothing_is_stopped_or_started_when_no_service_runs() {
        let ops = FakeOps::default();
        let (report, _) = with_control(|c| run(&ops, c, |_| CleanReport::default()));
        assert!(report.is_some());
        assert!(calls(&ops).is_empty());
    }
}
