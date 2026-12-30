//! The button "Update" in the bar at the top (section 19): one press looks
//! for a newer release on GitHub and puts it in place. Nothing is asked of
//! GitHub without that press.

use std::sync::Arc;

use eframe::egui;

use super::i18n::{tr, trf};
use super::icons::Icon;
use super::shared::{Notice, Shared};
use super::worker::Job;
use crate::engine::common::Progress;
use crate::engine::update::{self, GitHub, RELEASES_PAGE, UpdateError, UpdateOutcome, Version};

/// What the button shows and does at the moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonState {
    /// False while something else runs, and in demo mode.
    pub enabled: bool,
    /// The symbol before the words.
    pub icon: Icon,
    /// The words.
    pub text: String,
    /// What the pointer shows over it.
    pub hint: String,
}

/// The update of the running program.
#[derive(Default)]
pub struct Updater {
    job: Option<Job<Result<UpdateOutcome, UpdateError>>>,
    /// The new version is in place; this program is the old one still.
    replaced: bool,
}

impl Updater {
    /// True while the update is looked for or downloaded.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Asks a running download to stop.
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.cancel();
        }
    }

    /// The button for this frame.
    pub fn button(&self, shared: &Shared) -> ButtonState {
        if let Some(job) = &self.job {
            return ButtonState {
                enabled: !job.cancel_requested(),
                icon: Icon::X,
                text: running_text(job.progress().as_ref()),
                hint: tr("Press again to cancel the update."),
            };
        }
        let hint = if shared.system.is_demo() {
            tr("Demo mode makes no connection, so there is no update here.")
        } else if self.replaced {
            tr("The new version is in place. Close CleanCraft and open it again to use it.")
        } else if shared.busy {
            Shared::busy_hint()
        } else {
            tr(
                "Looks for a newer version on GitHub. If there is one, it is downloaded, checked and installed right away. CleanCraft connects to the internet only when you press this button.",
            )
        };
        ButtonState {
            enabled: !shared.system.is_demo() && !self.replaced && !shared.busy,
            icon: Icon::Download,
            text: tr("Update"),
            hint,
        }
    }

    /// A press on the button: starts the update, or stops the running one.
    pub fn press(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        if self.job.is_some() {
            self.cancel();
            return;
        }
        // Demo mode has none.
        if shared.system.is_demo() || self.replaced || shared.busy {
            return;
        }
        let Some(env) = shared.system.update_env() else {
            return;
        };
        let system = Arc::clone(&shared.system);
        self.job = Some(Job::start(ctx, move |control| {
            update::update(&env, &GitHub, system.launcher(), control)
        }));
    }

    /// Takes a finished update. Returns true if CleanCraft has to close now
    /// because Windows Installer is replacing it.
    pub fn collect(&mut self, shared: &mut Shared) -> bool {
        let Some(result) = self.job.as_mut().and_then(Job::poll) else {
            return false;
        };
        self.job = None;
        let result = result.unwrap_or(Err(UpdateError::UnexpectedAnswer));
        self.replaced = matches!(result, Ok(UpdateOutcome::Replaced(_)));
        shared.notices.push(match &result {
            Ok(outcome) => Notice::info(outcome_text(outcome)),
            Err(UpdateError::Cancelled) => Notice::info(tr("The update was cancelled.")),
            Err(error) => Notice::warn(error_text(error)),
        });
        matches!(result, Ok(UpdateOutcome::InstallerStarted(_)))
    }
}

/// Deletes what an earlier update left (UP-06).
pub fn clean_up(shared: &Shared) {
    if let Some(env) = shared.system.update_env() {
        update::clean_up(&env);
    }
}

fn running_text(progress: Option<&Progress>) -> String {
    match progress {
        Some(p) if p.bytes_total > 0 => {
            let percent = p.bytes_done.min(p.bytes_total) * 100 / p.bytes_total;
            trf(
                "Downloading: {percent} %",
                &[("percent", &percent.to_string())],
            )
        }
        _ => tr("Looking for an update…"),
    }
}

fn outcome_text(outcome: &UpdateOutcome) -> String {
    match outcome {
        UpdateOutcome::UpToDate => trf(
            "CleanCraft is up to date. This is version {version}.",
            &[("version", &Version::current().to_string())],
        ),
        UpdateOutcome::InstallerStarted(version) => trf(
            "Version {version} is being installed. CleanCraft closes now and opens again afterwards.",
            &[("version", &version.to_string())],
        ),
        UpdateOutcome::Replaced(version) => trf(
            "Version {version} is in place. Close CleanCraft and open it again to use it.",
            &[("version", &version.to_string())],
        ),
    }
}

fn error_text(error: &UpdateError) -> String {
    let code = |code: &u32| code.to_string();
    let what = match error {
        UpdateError::NoConnection(number) => trf(
            "GitHub could not be reached (Windows error {code}).",
            &[("code", &code(number))],
        ),
        UpdateError::Refused(403 | 429) => {
            tr("GitHub takes no more requests from this connection for now. Try again in an hour.")
        }
        UpdateError::Refused(status) => trf(
            "GitHub did not give the update (status {code}).",
            &[("code", &code(status))],
        ),
        UpdateError::UnexpectedAnswer => tr("The newest version could not be read."),
        UpdateError::WrongContent => {
            tr("The downloaded file did not match its checksum. It was deleted.")
        }
        UpdateError::CannotWrite(number) => trf(
            "The update could not be stored (Windows error {code}).",
            &[("code", &code(number))],
        ),
        UpdateError::CannotStart(number) => trf(
            "Windows Installer could not be started (Windows error {code}).",
            &[("code", &code(number))],
        ),
        UpdateError::Cancelled => tr("The update was cancelled."),
    };
    let rest = trf(
        "CleanCraft was not changed. All versions are at {address}.",
        &[("address", RELEASES_PAGE)],
    );
    format!("{what} {rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::common::Stage;

    #[test]
    fn the_button_says_how_far_the_download_is() {
        assert_eq!(running_text(None), tr("Looking for an update…"));
        let mut progress = Progress::items(Stage::Downloading, update::FEATURE, 0, None);
        progress.bytes_total = 200;
        progress.bytes_done = 85;
        assert!(running_text(Some(&progress)).contains("42"));
        progress.bytes_done = 900;
        assert!(running_text(Some(&progress)).contains("100"));
    }

    #[test]
    fn every_failure_says_that_nothing_changed_and_where_to_look() {
        for error in [
            UpdateError::NoConnection(12_007),
            UpdateError::Refused(404),
            UpdateError::Refused(403),
            UpdateError::UnexpectedAnswer,
            UpdateError::WrongContent,
            UpdateError::CannotWrite(5),
            UpdateError::CannotStart(5),
        ] {
            assert!(error_text(&error).contains(RELEASES_PAGE), "{error:?}");
        }
    }
}
