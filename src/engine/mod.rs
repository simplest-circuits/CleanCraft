//! The CleanCraft engine.
//!
//! See `docs/engine-api.md` for how the interface uses these modules.
pub mod browser;
pub mod common;
pub mod datafiles;
pub mod demo;
pub mod disk;
pub mod fsclean;
pub mod programs;
pub mod quick;
pub mod records;
pub mod registry;
pub mod report;
pub mod settings;
pub mod shortcuts;
pub mod shredder;
pub mod stats;
pub mod system;
pub mod target;
#[cfg(test)]
pub(crate) mod testutil;
pub mod undo;
pub mod update;
pub mod win;
pub mod worktrees;

#[cfg(test)]
mod tests {
    use serde::Serialize;

    fn result_type<T: Send + Serialize>() {}
    fn shared<T: Send + Sync>() {}

    /// Results cross from the worker thread to the interface and can be
    /// written out; the environment built at start can be shared.
    #[test]
    fn result_types_are_send_and_serialize() {
        result_type::<super::common::Progress>();
        result_type::<super::common::ItemOutcome>();
        result_type::<super::fsclean::CleanReport>();
        result_type::<super::disk::DiskScan>();
        result_type::<super::disk::CategoryClean>();
        result_type::<super::browser::BrowserScan>();
        result_type::<super::browser::RowResult>();
        result_type::<super::browser::CookieSites>();
        result_type::<super::registry::RegistryScan>();
        result_type::<super::registry::backup::RemovalReport>();
        result_type::<super::registry::backup::RestoreReport>();
        result_type::<super::registry::backup::OpenRestorePoint>();
        result_type::<super::shortcuts::ShortcutScan>();
        result_type::<super::shortcuts::ShortcutRemoval>();
        result_type::<super::worktrees::WorktreeScan>();
        result_type::<super::programs::Program>();
        result_type::<super::programs::UninstallPlan>();
        result_type::<super::programs::UninstallError>();
        result_type::<super::shredder::ShredItem>();
        result_type::<super::shredder::ShredReport>();
        result_type::<super::undo::BackupSet>();
        result_type::<super::quick::QuickScan>();
        result_type::<super::quick::QuickReport>();
        result_type::<super::report::ScanReport>();
        result_type::<super::stats::StatsSummary>();
        result_type::<super::stats::RunRecord>();
        result_type::<super::settings::Settings>();
        result_type::<super::common::EngineError>();
        shared::<super::system::System>();
        shared::<super::disk::DiskEnv>();
        shared::<super::browser::BrowserEnv>();
        shared::<super::worktrees::WorktreeEnv>();
        shared::<super::datafiles::DataDir>();
    }
}
