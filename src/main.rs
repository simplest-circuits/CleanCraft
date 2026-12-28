//! CleanCraft: the program.
//!
//! ```text
//! cleancraft                       opens the window
//! cleancraft --demo                opens the window on invented demo data
//! cleancraft --scan-report <file>  scans without a window and writes totals
//! ```
//!
//! `--demo` builds a temporary fixture (folders, browser profiles, registry
//! entries under `HKCU\Software\CleanCraftDemo`), runs the whole interface
//! against it and removes it on exit; nothing else on the PC is read for
//! display or changed.
//!
//! `--scan-report` runs every scan (rule G-02: a scan only reads) and writes
//! totals per category, counts and sizes without any names, to `<file>` as
//! JSON.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]
// No console window: the program is a desktop application. The command
// line attaches to the console it was started from.
#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use chrono::Utc;
use cleancraft::engine::common::{Control, Progress};
use cleancraft::engine::datafiles::write_json_atomic;
use cleancraft::engine::report::{ReportInputs, build_scan_report};
use cleancraft::engine::settings::SettingsStore;
use cleancraft::engine::system::{self, System, WindowsOps};
use cleancraft::ui::run::{run_window, show_failure};

const USAGE: &str = "Usage:\n\
  cleancraft                       opens the window\n\
  cleancraft --demo                opens the window on invented demo data\n\
  cleancraft --scan-report <file>  scans this PC without changing anything and\n\
                                   writes the totals per category (counts and\n\
                                   sizes, no names) to <file> as JSON";

/// The command line, parsed.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Window,
    Demo,
    ScanReport(PathBuf),
    Help,
}

fn parse(args: &[String]) -> Result<Command, String> {
    match args {
        [] => Ok(Command::Window),
        [flag] if flag == "--demo" => Ok(Command::Demo),
        [flag] if flag == "--help" || flag == "-h" || flag == "/?" => Ok(Command::Help),
        [flag, file] if flag == "--scan-report" && !file.is_empty() => {
            Ok(Command::ScanReport(PathBuf::from(file)))
        }
        [flag] if flag == "--scan-report" => Err(String::from("--scan-report needs a file name.")),
        _ => Err(String::from("Unknown command.")),
    }
}

fn scan_report(file: &Path) -> Result<(), String> {
    let system = System::detect().map_err(|e| e.to_string())?;
    // The age limits and the keep list come from the user's settings; the
    // settings file is only read.
    let settings = SettingsStore::load(&system.data).settings;
    let now = Utc::now();
    let disk = system.disk_env(&settings, now);
    let browser = system.browser_env(&settings, now);
    let registry = system.registry_env();
    let shortcuts = system.shortcut_env();
    let programs = system.programs_env();
    let inputs = ReportInputs {
        disk: &disk,
        ops: &WindowsOps,
        browser: &browser,
        registry: &registry,
        shortcuts: &shortcuts,
        programs: &programs,
    };
    let cancel = AtomicBool::new(false);
    let mut quiet = |_: &Progress| {};
    let mut control = Control::new(&cancel, &mut quiet);
    let report = build_scan_report(&inputs, Utc::now(), &mut control);
    write_json_atomic(file, &report).map_err(|e| e.to_string())
}

fn window(demo: bool) -> ExitCode {
    match run_window(demo) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            show_failure(&message);
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = parse(&args);
    if !matches!(command, Ok(Command::Window | Command::Demo)) {
        // Messages of the command line go to the console that started it.
        system::attach_parent_console();
    }
    match command {
        Ok(Command::Window) => window(false),
        Ok(Command::Demo) => window(true),
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::ScanReport(file)) => match scan_report(&file) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("cleancraft: {message}");
                ExitCode::FAILURE
            }
        },
        Err(message) => {
            eprintln!("cleancraft: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_command_line_knows_the_window_the_demo_and_the_scan_report() {
        assert_eq!(parse(&args(&[])), Ok(Command::Window));
        assert_eq!(parse(&args(&["--demo"])), Ok(Command::Demo));
        assert_eq!(
            parse(&args(&["--scan-report", "out.json"])),
            Ok(Command::ScanReport(PathBuf::from("out.json")))
        );
        assert_eq!(parse(&args(&["--help"])), Ok(Command::Help));
        for bad in [
            &["--scan-report"][..],
            &["--scan-report", ""],
            &["--scan-report", "a.json", "extra"],
            &["--demo", "extra"],
            &["--clean"],
            &["out.json"],
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
