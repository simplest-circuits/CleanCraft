//! Old worktrees of AI coding tools (section 18): scan, a list with
//! nothing ticked, and "Remove selected", which deletes the folders for
//! good after a confirmation. Worktrees with work in them are shown with
//! the reason why they stay.

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::Utc;
use eframe::egui::{Align, Layout, RichText, TextStyle, Ui};

use super::{details_button, item_results, lost_job_text, page_scroll, run_summary};
use crate::engine::common::utc_from_filetime;
use crate::engine::fsclean::CleanReport;
use crate::engine::records;
use crate::engine::worktrees::{
    Blocker, FolderKind, Worktree, WorktreeScan, remove_worktrees, scan_worktrees,
};
use crate::ui::app::Page;
use crate::ui::i18n::{count, date, size, tr, trf, trn};
use crate::ui::icons::Icon;
use crate::ui::shared::{Notice, Shared};
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

enum Message {
    Scanned(Box<WorktreeScan>),
    Removed(Box<CleanReport>),
}

/// The page for old worktrees.
#[derive(Default)]
pub struct WorktreesPage {
    scan: Option<Arc<WorktreeScan>>,
    ticked: Vec<bool>,
    open: BTreeSet<usize>,
    confirm: bool,
    removal: Option<CleanReport>,
    job: Option<Job<Message>>,
}

/// The ticked worktrees that can be removed, in scan order.
pub fn selected_items(scan: &WorktreeScan, ticked: &[bool]) -> Vec<Worktree> {
    scan.worktrees
        .iter()
        .zip(ticked)
        .filter(|(item, ticked)| **ticked && item.removable())
        .map(|(item, _)| item.clone())
        .collect()
}

/// Why a worktree stays, in words.
pub fn blocker_text(blocker: &Blocker) -> String {
    match blocker {
        Blocker::Locked => tr("Locked: a session may still be running in it"),
        Blocker::RecentlyUsed => tr("Used recently"),
        Blocker::OperationRunning => tr("A merge, rebase or similar operation is not finished"),
        Blocker::Changes { changed, untracked } => trf(
            "Has work that is not committed ({changed} changed, {untracked} new)",
            &[
                ("changed", &count(*changed)),
                ("untracked", &count(*untracked)),
            ],
        ),
        Blocker::HiddenFiles => tr("Holds files whose changes Git was told to ignore"),
        Blocker::UnsavedCommits => tr("Holds commits that are on no branch"),
        Blocker::OwnReferences => tr("Holds Git references of its own"),
        Blocker::NestedRepository => tr("Holds another repository"),
        Blocker::NotLocal => tr("Holds files that are not stored on this PC"),
        Blocker::NotRegistered => tr("No repository knows this folder, so it was not checked"),
        Blocker::OutsidePaths => {
            tr("Its repository uses files in another place, so it was not checked")
        }
        Blocker::Unreadable(_) => tr("Could not be checked"),
    }
}

/// The second column: the repository, or what the folder is.
fn origin_text(item: &Worktree) -> String {
    match item.kind {
        FolderKind::Empty => tr("Empty folder"),
        FolderKind::Unfinished => tr("Rest of an unfinished removal"),
        FolderKind::Worktree | FolderKind::Unknown => {
            item.repository_name().unwrap_or_else(|| tr("Unknown"))
        }
    }
}

impl WorktreesPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm = false;
    }

    /// True while a scan or removal runs.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Asks the running job to stop.
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.cancel();
        }
    }

    /// Starts the scan (reads only).
    pub fn start_scan(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        self.removal = None;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.worktree_env(&settings, Utc::now());
            Message::Scanned(Box::new(scan_worktrees(&env, control)))
        }));
    }

    /// Ticks every worktree that can be removed, or none.
    pub fn tick_all(&mut self, on: bool) {
        if let Some(scan) = &self.scan {
            self.ticked = scan
                .worktrees
                .iter()
                .map(|item| on && item.removable())
                .collect();
        }
    }

    /// Opens the details of every row (used by the page renders).
    pub fn open_all(&mut self) {
        let rows = self.scan.as_ref().map_or(0, |scan| scan.worktrees.len());
        self.open = (0..rows).collect();
    }

    /// Opens the confirmation of "Remove selected".
    pub fn ask_to_remove(&mut self) {
        self.confirm = true;
    }

    /// Deletes the ticked worktrees. Called when the confirmation was
    /// accepted.
    pub fn start_removal(&mut self, ui: &Ui, shared: &Shared) {
        let Some(scan) = self.scan.clone() else {
            return;
        };
        let items = selected_items(&scan, &self.ticked);
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.worktree_env(&settings, Utc::now());
            Message::Removed(Box::new(remove_worktrees(&env, &items, control)))
        }));
    }

    /// Takes the result of the page's task if it has ended (see
    /// `App::collect_finished`).
    pub fn collect(&mut self, shared: &mut Shared) {
        let Some(result) = self.job.as_mut().and_then(Job::poll) else {
            return;
        };
        self.job = None;
        match result {
            Ok(Message::Scanned(scan)) => {
                self.ticked = vec![false; scan.worktrees.len()];
                self.open.clear();
                self.scan = Some(Arc::new(*scan));
            }
            Ok(Message::Removed(report)) => {
                let record = records::worktrees_record(Utc::now(), &report);
                shared.record_run(record, &records::failed_in_worktrees(&report));
                self.removal = Some(*report);
                self.scan = None;
            }
            Err(()) => {
                self.scan = None;
                shared.notices.push(Notice::warn(lost_job_text()));
            }
        }
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                Page::Worktrees.icon(),
                &tr("Old worktrees"),
                &tr(
                    "Finds the Git worktrees that sessions of Claude Code, Cursor, Codex, Windsurf and Grok left behind. Worktrees with unsaved work are never offered. Nothing is ticked for you.",
                ),
            );
            if let Some(job) = &self.job {
                let stop = widgets::progress_strip(
                    ui,
                    job.progress().as_ref(),
                    &tr("Working…"),
                    job.cancel_requested(),
                    &tr("Cancel"),
                    &|text| shared.show(text),
                );
                if stop {
                    job.cancel();
                }
                return;
            }
            if self.removal.is_some() {
                self.removal_ui(ui, shared);
                return;
            }
            let Some(scan) = self.scan.clone() else {
                if widgets::scan_invitation(
                    ui,
                    Page::Worktrees.icon(),
                    &tr("Not scanned yet"),
                    &tr("A scan only reads. Nothing is removed before you confirm it."),
                    !shared.busy,
                    &Shared::busy_hint(),
                ) {
                    self.start_scan(ui, shared);
                }
                return;
            };
            self.scan_ui(ui, shared, &scan);
        });
        if self.confirm {
            self.confirm_ui(ui, shared);
        }
    }

    fn scan_ui(&mut self, ui: &mut Ui, shared: &mut Shared, scan: &WorktreeScan) {
        let selected = selected_items(scan, &self.ticked);
        let removable = scan.worktrees.iter().filter(|w| w.removable()).count();
        let mut remove = false;
        let mut again = false;
        widgets::hero_card(ui, |ui| {
            ui.horizontal(|ui| {
                let label = trf(
                    "Remove selected ({n})",
                    &[("n", &count(selected.len() as u64))],
                );
                remove = widgets::primary_button_with(
                    ui,
                    !selected.is_empty() && !shared.busy,
                    Icon::Trash,
                    &label,
                )
                .clicked();
                if removable > 0 {
                    let all = selected.len() == removable;
                    let label = if all {
                        tr("Select none")
                    } else {
                        tr("Select all")
                    };
                    if widgets::button(ui, true, &label).clicked() {
                        self.tick_all(!all);
                    }
                }
                again = widgets::button_with(ui, !shared.busy, Icon::Refresh, &tr("Scan again"))
                    .clicked();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = if selected.is_empty() {
                        trf(
                            "{size} can be freed",
                            &[("size", &size(scan.removable_size()))],
                        )
                    } else {
                        let bytes = selected.iter().map(|w| w.size).sum();
                        trf("{size} selected", &[("size", &size(bytes))])
                    };
                    ui.label(RichText::new(text).family(crate::ui::theme::semibold()));
                });
            });
        });
        if remove {
            self.ask_to_remove();
        } else if again {
            self.start_scan(ui, shared);
        }
        if scan.cancelled {
            widgets::weak(
                ui,
                tr("The scan was cancelled. The list may not be complete."),
            );
        }
        if scan.worktrees.is_empty() {
            widgets::empty_state(
                ui,
                Icon::CircleCheck,
                &tr("No worktree of an AI coding tool was found."),
            );
            return;
        }
        self.group_ui(ui, shared, scan, true);
        self.group_ui(ui, shared, scan, false);
    }

    /// One of the two groups: what can go, and what stays with the reason.
    fn group_ui(&mut self, ui: &mut Ui, shared: &Shared, scan: &WorktreeScan, removable: bool) {
        let rows: Vec<(usize, &Worktree)> = scan
            .worktrees
            .iter()
            .enumerate()
            .filter(|(_, item)| item.removable() == removable)
            .collect();
        if rows.is_empty() {
            return;
        }
        let (icon, tint, title) = if removable {
            (Icon::Trash, Tint::Series(5), tr("Can be removed"))
        } else {
            (Icon::ShieldCheck, Tint::Series(3), tr("Stays"))
        };
        widgets::section_tile(ui, icon, tint, &title, Some(&count(rows.len() as u64)));
        widgets::card(ui, |ui| {
            let widths = widgets::column_widths(
                ui.available_width(),
                &[
                    Col::Fixed(24.0),
                    Col::Flex(1.3),
                    Col::Flex(0.9),
                    Col::Flex(0.7),
                    Col::Fixed(88.0),
                    Col::Fixed(84.0),
                    Col::Fixed(144.0),
                ],
                ui.spacing().item_spacing.x,
            );
            widgets::header_row(
                ui,
                &widths,
                &[
                    ("", false),
                    (&tr("Worktree"), false),
                    (&tr("Repository"), false),
                    (&tr("Tool"), false),
                    (&tr("Last used"), false),
                    (&tr("Size"), true),
                    ("", false),
                ],
            );
            for (index, item) in rows {
                self.row_ui(ui, shared, &widths, index, item);
            }
        });
    }

    fn row_ui(
        &mut self,
        ui: &mut Ui,
        shared: &Shared,
        widths: &[f32],
        index: usize,
        item: &Worktree,
    ) {
        let &[check, name, repository, tool, used, bytes, more] = widths else {
            return;
        };
        let p = palette(ui);
        let ink = if item.removable() { p.ink } else { p.ink_weak };
        let small = |text: String| RichText::new(text).text_style(TextStyle::Button).color(ink);
        let is_open = self.open.contains(&index);
        ui.horizontal(|ui| {
            widgets::cell(ui, check, |ui| {
                if let Some(ticked) = self.ticked.get_mut(index)
                    && item.removable()
                {
                    // Two worktrees can share a name; the path tells them
                    // apart.
                    ui.add(widgets::Check::without_text(ticked))
                        .on_hover_text(item.name())
                        .accessible_name(shared.show_path(&item.path));
                }
            });
            widgets::text_cell(ui, name, RichText::new(item.name()).color(ink));
            widgets::text_cell(ui, repository, small(origin_text(item)));
            widgets::text_cell(ui, tool, small(item.tool.name().to_owned()));
            let day = utc_from_filetime(item.last_used).map_or_else(|| tr("Unknown"), date);
            widgets::text_cell(ui, used, small(day));
            widgets::text_cell_right(ui, bytes, small(size(item.size)));
            widgets::cell_right(ui, more, |ui| {
                let subject = shared.show_path(&item.path);
                if details_button(ui, is_open, &subject).clicked() {
                    if is_open {
                        self.open.remove(&index);
                    } else {
                        self.open.insert(index);
                    }
                }
            });
        });
        let indent = check + ui.spacing().item_spacing.x;
        if let Some(blocker) = &item.blocker {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                let (tone, icon) = match blocker {
                    Blocker::RecentlyUsed => (Tone::Neutral, Icon::Clock),
                    Blocker::Locked => (Tone::Neutral, Icon::Lock),
                    _ => (Tone::Warn, Icon::TriangleAlert),
                };
                widgets::status(ui, tone, icon, blocker_text(blocker));
            });
            ui.add_space(2.0);
        }
        if is_open {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.vertical(|ui| details_ui(ui, shared, item));
            });
            ui.add_space(4.0);
        }
    }

    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(scan) = self.scan.clone() else {
            self.confirm = false;
            return;
        };
        let selected = selected_items(&scan, &self.ticked);
        let choice = widgets::dialog(
            ui.ctx(),
            "worktree-confirm",
            &trn(
                selected.len() as u64,
                "Remove {n} worktree for good?",
                "Remove {n} worktrees for good?",
            ),
            |ui| {
                let names: Vec<String> = selected
                    .iter()
                    .take(12)
                    .map(|item| format!("{} ({})", item.name(), size(item.size)))
                    .collect();
                widgets::bullets(ui, &names);
                if selected.len() > names.len() {
                    widgets::weak(
                        ui,
                        trn(
                            (selected.len() - names.len()) as u64,
                            "and {n} more",
                            "and {n} more",
                        ),
                    );
                }
                ui.add_space(4.0);
                widgets::note_text(
                    ui,
                    Tone::Warn,
                    &tr(
                        "The folders are deleted for good, with the files in them that Git ignores (for example .env and node_modules). This cannot be undone.",
                    ),
                );
                widgets::note_text(
                    ui,
                    Tone::Info,
                    &tr(
                        "Branches, commits and the chats of the tools stay. A session that is opened again later no longer finds its folder.",
                    ),
                );
            },
            |ui| widgets::confirm_buttons(ui, &tr("Remove"), !selected.is_empty(), true),
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm = false,
            DialogChoice::Confirmed => {
                self.confirm = false;
                self.start_removal(ui, shared);
            }
        }
    }

    fn removal_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(removal) = &self.removal else {
            return;
        };
        let mut again = false;
        let mut close = false;
        run_summary(
            ui,
            removal.bytes_freed,
            removal.removed,
            removal.skipped,
            removal.cancelled,
            |ui| {
                ui.horizontal(|ui| {
                    again =
                        widgets::button_with(ui, !shared.busy, Icon::Refresh, &tr("Scan again"))
                            .clicked();
                    close = widgets::button(ui, true, &tr("Close result")).clicked();
                });
            },
        );
        ui.add_space(4.0);
        widgets::card(ui, |ui| {
            item_results(ui, "worktree-results", &removal.results, shared);
        });
        if again {
            self.start_scan(ui, shared);
        } else if close {
            self.removal = None;
        }
    }
}

/// What the "Details" button of a row opens.
fn details_ui(ui: &mut Ui, shared: &Shared, item: &Worktree) {
    widgets::fact(ui, &tr("Folder:"), &shared.show_path(&item.path));
    if let Some(repository) = &item.repository {
        widgets::fact(ui, &tr("Repository:"), &shared.show_path(repository));
    }
    match (&item.branch, item.kind) {
        (Some(branch), _) => widgets::fact(ui, &tr("Branch:"), branch),
        (None, FolderKind::Worktree) => widgets::fact(ui, &tr("Branch:"), &tr("none")),
        _ => {}
    }
    widgets::fact(ui, &tr("Files:"), &count(item.files));
    if let Some(Blocker::Unreadable(reason)) = &item.blocker {
        widgets::fact(ui, &tr("Reason:"), &shared.show(reason));
    }
    if !item.ignored.is_empty() {
        widgets::weak(ui, tr("Ignored by Git and deleted with the worktree:"));
        widgets::bullets(ui, &item.ignored);
    }
}
