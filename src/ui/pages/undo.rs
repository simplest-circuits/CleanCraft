//! Undo centre (section 9): the backup sets of registry and shortcut
//! removals, newest first, with "Restore all", "Restore selected",
//! "Delete backup" and "Open folder".

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui::{RichText, Ui};

use super::{lost_job_text, page_scroll};
use crate::engine::common::{EngineError, parse_utc};
use crate::engine::registry::{self, backup::RestoreReport};
use crate::engine::undo::{
    BackupKind, BackupSet, BackupState, UndoEntry, delete_backup_set, list_backup_sets, restore_set,
};
use crate::ui::i18n::{self, count, engine_text, tr, trf, trn};
use crate::ui::icons::Icon;
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

enum Message {
    Listed(Vec<BackupSet>),
    Restored(String, Box<Result<RestoreReport, EngineError>>),
    Deleted(Result<(), EngineError>),
}

/// The undo centre.
pub struct UndoPage {
    sets: Option<Vec<BackupSet>>,
    stale: bool,
    selected: Option<String>,
    ticked: BTreeSet<u32>,
    confirm_delete: bool,
    last_restore: Option<(String, RestoreReport)>,
    job: Option<Job<Message>>,
}

impl Default for UndoPage {
    fn default() -> UndoPage {
        UndoPage {
            sets: None,
            stale: true,
            selected: None,
            ticked: BTreeSet::new(),
            confirm_delete: false,
            last_restore: None,
            job: None,
        }
    }
}

/// The entry numbers "Restore selected" passes on: ticked, and still
/// restorable.
pub fn restorable_ticked(set: &BackupSet, ticked: &BTreeSet<u32>) -> Vec<u32> {
    set.entries
        .iter()
        .filter(|entry| entry.can_restore && ticked.contains(&entry.n))
        .map(|entry| entry.n)
        .collect()
}

/// How many entries of a set can still be restored.
pub fn restorable_count(set: &BackupSet) -> usize {
    set.entries.iter().filter(|entry| entry.can_restore).count()
}

fn state_tone(state: BackupState) -> Tone {
    match state {
        BackupState::Complete => Tone::Info,
        BackupState::PartlyRestored => Tone::Warn,
        BackupState::Restored => Tone::Good,
        BackupState::Damaged => Tone::Danger,
    }
}

/// The symbol that goes with the state of a backup.
fn state_icon(state: BackupState) -> Icon {
    match state {
        BackupState::Complete => Icon::Database,
        BackupState::PartlyRestored => Icon::CircleMinus,
        BackupState::Restored => Icon::CircleCheck,
        BackupState::Damaged => Icon::CircleX,
    }
}

/// The symbol and the tint of what a backup holds: those of its page.
fn kind_look(kind: BackupKind) -> (Icon, Tint) {
    match kind {
        BackupKind::Registry => (Icon::FolderTree, Tint::Series(7)),
        BackupKind::Shortcuts => (Icon::Unlink, Tint::Series(6)),
    }
}

fn created_text(set: &BackupSet) -> String {
    set.created_utc
        .as_deref()
        .and_then(parse_utc)
        .map(i18n::date_time)
        .unwrap_or_else(|| set.id.clone())
}

impl UndoPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm_delete = false;
    }

    /// True while the list is read or a restore or delete runs.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Asks the running job to stop.
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.cancel();
        }
    }

    /// Reads the list again the next time the page is drawn.
    pub fn refresh(&mut self) {
        self.stale = true;
    }

    /// Selects the newest set (used by the page renders).
    pub fn select_first(&mut self) {
        self.select(0);
    }

    /// Selects a set by its place in the list, newest first (used by the
    /// page renders).
    pub fn select(&mut self, index: usize) {
        if let Some(set) = self.sets.as_ref().and_then(|sets| sets.get(index)) {
            self.selected = Some(set.id.clone());
            self.ticked.clear();
        }
    }

    /// Opens the confirmation of "Delete backup".
    pub fn ask_to_delete(&mut self) {
        self.confirm_delete = self.selected.is_some();
    }

    fn selected_set(&self) -> Option<&BackupSet> {
        let id = self.selected.as_deref()?;
        self.sets.as_ref()?.iter().find(|set| set.id == id)
    }

    fn start_listing(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        self.stale = false;
        self.job = Some(Job::start(ui.ctx(), move |_control| {
            Message::Listed(list_backup_sets(&system.data))
        }));
    }

    /// Restores the selected set: all entries, or only the numbers given.
    pub fn start_restore(&mut self, ui: &Ui, shared: &Shared, only: Option<Vec<u32>>) {
        let Some(set) = self.selected_set().cloned() else {
            return;
        };
        let system = Arc::clone(&shared.system);
        self.last_restore = None;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let notify = system.association_notifier();
            let result = restore_set(
                &set,
                only.as_deref(),
                &system.reg,
                system.elevated,
                &|| notify(),
                control,
            );
            Message::Restored(set.id.clone(), Box::new(result))
        }));
    }

    fn start_delete(&mut self, ui: &Ui, shared: &Shared) {
        let Some(set) = self.selected_set().cloned() else {
            return;
        };
        let system = Arc::clone(&shared.system);
        self.job = Some(Job::start(ui.ctx(), move |_control| {
            Message::Deleted(delete_backup_set(&system.data, &set))
        }));
    }

    /// Takes the result of the page's task if it has ended. The window
    /// calls this at the start of every frame, whichever page is open
    /// (`App::collect_finished`), and nothing else does: a result is taken
    /// once, and the page shows it the next time it is drawn.
    pub fn collect(&mut self, shared: &mut Shared) {
        if let Some(result) = self.job.as_mut().and_then(Job::poll) {
            self.job = None;
            match result {
                Ok(Message::Listed(sets)) => {
                    if !sets
                        .iter()
                        .any(|set| Some(&set.id) == self.selected.as_ref())
                    {
                        self.selected = None;
                        self.ticked.clear();
                    }
                    self.sets = Some(sets);
                }
                Ok(Message::Restored(id, result)) => {
                    match *result {
                        Ok(report) => self.last_restore = Some((id, report)),
                        Err(error) => shared.notices.push(Notice::warn(texts::error_text(&error))),
                    }
                    self.ticked.clear();
                    self.stale = true;
                }
                Ok(Message::Deleted(result)) => {
                    if let Err(error) = result {
                        shared.notices.push(Notice::warn(texts::error_text(&error)));
                    }
                    self.selected = None;
                    self.ticked.clear();
                    self.last_restore = None;
                    self.stale = true;
                }
                Err(()) => {
                    self.stale = true;
                    shared.notices.push(Notice::warn(lost_job_text()));
                }
            }
        }
    }

    /// What only the open page does at the start of its frame: it reads
    /// the list of backups again when it is out of date. Reading is a task
    /// like any other, so it waits while another one runs, and it is
    /// started here only: once, when the page is shown.
    fn follow_up(&mut self, ui: &Ui, shared: &Shared) {
        if self.stale && self.job.is_none() && !shared.busy {
            self.start_listing(ui, shared);
        }
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        self.follow_up(ui, shared);
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::Undo.icon(),
                &tr("Undo centre"),
                &tr(
                    "Removed registry entries and shortcuts are kept here as backups and can be put back. Disk clean-up, browser clean-up and shredding cannot be undone.",
                ),
            );
            if let Some(job) = &self.job
                && let Some(progress) = job.progress()
            {
                let stop = widgets::progress_strip(
                    ui,
                    Some(&progress),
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
            let Some(sets) = self.sets.clone() else {
                ui.horizontal(|ui| {
                    widgets::busy_mark(ui, 18.0);
                    widgets::weak(ui, tr("Reading the backups…"));
                });
                return;
            };
            if sets.is_empty() {
                widgets::card(ui, |ui| {
                    widgets::empty_state(
                        ui,
                        Icon::Undo,
                        &tr(
                            "There is no backup yet. A backup is written each time registry entries or shortcuts are removed.",
                        ),
                    );
                });
                return;
            }
            self.sets_ui(ui, &sets);
            if let Some(set) = self.selected_set().cloned() {
                self.set_ui(ui, shared, &set);
            } else {
                widgets::weak(ui, tr("Select a backup to see its entries."));
            }
        });
        if self.confirm_delete {
            self.confirm_delete_ui(ui, shared);
        }
    }

    /// The list of sets: date, kind, number of entries, state.
    fn sets_ui(&mut self, ui: &mut Ui, sets: &[BackupSet]) {
        widgets::card(ui, |ui| {
            let widths = widgets::column_widths(
                ui.available_width(),
                &[
                    Col::Fixed(96.0),
                    Col::Flex(1.0),
                    Col::Flex(1.0),
                    Col::Fixed(110.0),
                    Col::Fixed(190.0),
                ],
                ui.spacing().item_spacing.x,
            );
            widgets::header_row(
                ui,
                &widths,
                &[
                    ("", false),
                    (&tr("Date"), false),
                    (&tr("Kind"), false),
                    (&tr("Entries"), true),
                    (&tr("State"), false),
                ],
            );
            for set in sets {
                let selected = self.selected.as_deref() == Some(set.id.as_str());
                let kind = match set.kind {
                    BackupKind::Registry => tr("Registry entries"),
                    BackupKind::Shortcuts => tr("Shortcuts"),
                };
                ui.horizontal(|ui| {
                    widgets::cell(ui, widths[0], |ui| {
                        let label = if selected {
                            tr("Selected")
                        } else {
                            tr("Select")
                        };
                        // One button per backup: named with its row.
                        let name = format!("{label} — {} — {kind}", created_text(set));
                        if widgets::choice_button(ui, selected, &label)
                            .accessible_name(name)
                            .clicked()
                            && !selected
                        {
                            self.selected = Some(set.id.clone());
                            self.ticked.clear();
                            self.last_restore = None;
                        }
                    });
                    widgets::text_cell(ui, widths[1], created_text(set));
                    widgets::cell(ui, widths[2], |ui| {
                        let (icon, tint) = kind_look(set.kind);
                        widgets::icon_tile(ui, icon, 22.0, tint);
                        ui.label(kind);
                    });
                    widgets::text_cell_right(ui, widths[3], count(set.entries.len() as u64));
                    widgets::cell(ui, widths[4], |ui| {
                        widgets::badge_with(
                            ui,
                            state_tone(set.state),
                            Some(state_icon(set.state)),
                            &tr(set.state.label()),
                        );
                    });
                });
            }
        });
    }

    /// The entries of the selected set and its actions.
    fn set_ui(&mut self, ui: &mut Ui, shared: &mut Shared, set: &BackupSet) {
        let (icon, tint) = kind_look(set.kind);
        widgets::section_tile(
            ui,
            icon,
            tint,
            &trf("Backup of {date}", &[("date", &created_text(set))]),
            None,
        );
        widgets::weak(ui, shared.show_path(&set.dir));
        let idle = self.job.is_none() && !shared.busy;
        let open = restorable_count(set);
        let chosen = restorable_ticked(set, &self.ticked);
        ui.horizontal_wrapped(|ui| {
            if set.state != BackupState::Damaged {
                if widgets::primary_button_with(
                    ui,
                    idle && open > 0,
                    Icon::Undo,
                    &tr("Restore all"),
                )
                .clicked()
                {
                    self.start_restore(ui, shared, None);
                }
                let label = trf(
                    "Restore selected ({n})",
                    &[("n", &count(chosen.len() as u64))],
                );
                if widgets::button(ui, idle && !chosen.is_empty(), &label).clicked() {
                    self.start_restore(ui, shared, Some(chosen.clone()));
                }
            }
            let demo = shared.system.is_demo();
            if shared.system.can_open_folders() {
                let folder = widgets::button_with(ui, !demo, Icon::FolderOpen, &tr("Open folder"));
                let folder = if demo {
                    folder.on_disabled_hover_text(tr("Not available in demo mode."))
                } else {
                    folder
                };
                if folder.clicked()
                    && let Err(error) = shared.system.open_folder(&set.dir)
                {
                    shared.notices.push(Notice::warn(texts::error_text(&error)));
                }
            } else {
                // Elevated: no other program is started. The path is shown
                // above; this button puts it on the clipboard.
                let copy = widgets::button_with(ui, true, Icon::Files, &tr("Copy folder path"))
                    .on_hover_text(tr(crate::engine::system::OPEN_FOLDER_ELEVATED));
                if copy.clicked() {
                    ui.ctx().copy_text(shared.show_path(&set.dir));
                }
            }
            if widgets::danger_button(ui, idle, &tr("Delete backup…")).clicked() {
                self.ask_to_delete();
            }
        });
        if set.state == BackupState::Damaged {
            // U-01: a damaged set can only be looked at in its folder.
            widgets::note_text(
                ui,
                Tone::Danger,
                &tr(
                    "This backup cannot be read, so nothing can be restored from it. You can look at its folder or delete it.",
                ),
            );
            return;
        }
        if set.kind == BackupKind::Registry {
            widgets::weak(ui, tr(registry::RESTORE_LIMIT_NOTE));
        }
        if let Some((id, report)) = &self.last_restore
            && *id == set.id
        {
            let all = !report.cancelled && report.items.iter().all(|item| item.restored);
            let tone = if all && report.restored > 0 {
                Tone::Good
            } else {
                Tone::Info
            };
            widgets::note_box(ui, tone, |ui| {
                ui.label(
                    RichText::new(trn(
                        report.restored,
                        "{n} entry was restored.",
                        "{n} entries were restored.",
                    ))
                    .family(crate::ui::theme::semibold()),
                );
                if report.cancelled {
                    ui.label(tr(
                        "The run was cancelled. What had been restored by then stays restored.",
                    ));
                }
                for item in report.items.iter().filter(|item| !item.restored) {
                    ui.label(format!(
                        "{}: {}",
                        shared.show(&texts::undo_label(&item.label)),
                        shared.show(&engine_text(&item.result))
                    ));
                }
            });
        }
        ui.add_space(2.0);
        widgets::card(ui, |ui| {
            let widths = widgets::column_widths(
                ui.available_width(),
                &[
                    Col::Fixed(24.0),
                    Col::Flex(2.6),
                    Col::Fixed(150.0),
                    Col::Flex(1.0),
                ],
                ui.spacing().item_spacing.x,
            );
            widgets::header_row(
                ui,
                &widths,
                &[
                    ("", false),
                    (&tr("Entry"), false),
                    (&tr("Removal"), false),
                    (&tr("Restore"), false),
                ],
            );
            for entry in &set.entries {
                self.entry_row(ui, shared, &widths, entry);
            }
        });
    }

    fn entry_row(&mut self, ui: &mut Ui, shared: &Shared, widths: &[f32], entry: &UndoEntry) {
        let p = palette(ui);
        ui.horizontal(|ui| {
            widgets::cell(ui, widths[0], |ui| {
                let mut on = self.ticked.contains(&entry.n);
                let label = shared.show(&texts::undo_label(&entry.label));
                if ui
                    .add_enabled(entry.can_restore, widgets::Check::without_text(&mut on))
                    .on_hover_text(label.as_str())
                    .accessible_name(label)
                    .changed()
                {
                    if on {
                        self.ticked.insert(entry.n);
                    } else {
                        self.ticked.remove(&entry.n);
                    }
                }
            });
            let ink = if entry.can_restore { p.ink } else { p.ink_weak };
            widgets::text_cell(
                ui,
                widths[1],
                RichText::new(shared.show(&texts::undo_label(&entry.label)))
                    .text_style(eframe::egui::TextStyle::Button)
                    .color(ink),
            );
            widgets::text_cell(
                ui,
                widths[2],
                RichText::new(engine_text(&entry.result)).color(ink),
            );
            let restore = match (&entry.restore_result, entry.restored) {
                (Some(result), true) => Some((Tone::Good, shared.show(&engine_text(result)))),
                (Some(result), false) => Some((Tone::Warn, shared.show(&engine_text(result)))),
                (None, true) => Some((Tone::Good, tr("restored"))),
                (None, false) => None,
            };
            widgets::cell(ui, widths[3], |ui| {
                if let Some((tone, text)) = restore {
                    widgets::status(ui, tone, widgets::outcome_icon(tone), text);
                }
            });
        });
    }

    fn confirm_delete_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(set) = self.selected_set().cloned() else {
            self.confirm_delete = false;
            return;
        };
        let open = restorable_count(&set) as u64;
        let choice = widgets::dialog(
            ui.ctx(),
            "undo-delete",
            &tr("Delete this backup?"),
            |ui| {
                ui.label(trf("Backup of {date}", &[("date", &created_text(&set))]));
                widgets::note_box(ui, Tone::Danger, |ui| {
                    ui.label(
                        RichText::new(tr(
                            "The backup is deleted permanently. Its entries can then no longer be restored.",
                        ))
                        .family(crate::ui::theme::semibold()),
                    );
                    if open > 0 {
                        ui.label(trn(
                            open,
                            "{n} entry of this backup has not been restored.",
                            "{n} entries of this backup have not been restored.",
                        ));
                    }
                });
            },
            |ui| widgets::confirm_buttons(ui, &tr("Delete backup"), true, true),
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm_delete = false,
            DialogChoice::Confirmed => {
                self.confirm_delete = false;
                self.start_delete(ui, shared);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn entry(n: u32, can_restore: bool) -> UndoEntry {
        UndoEntry {
            n,
            label: format!("entry {n}"),
            result: String::from("removed"),
            can_restore,
            restored: !can_restore,
            restore_result: None,
        }
    }

    #[test]
    fn only_ticked_entries_that_can_be_restored_are_passed_on() {
        let set = BackupSet {
            kind: BackupKind::Registry,
            id: String::from("20260101T000000Z-0000"),
            dir: PathBuf::from("x"),
            created_utc: None,
            state: BackupState::PartlyRestored,
            entries: vec![entry(1, true), entry(2, false), entry(3, true)],
        };
        let ticked: BTreeSet<u32> = [1, 2, 9].into_iter().collect();
        assert_eq!(restorable_ticked(&set, &ticked), vec![1]);
        assert_eq!(restorable_count(&set), 2);
        assert!(restorable_ticked(&set, &BTreeSet::new()).is_empty());
    }
}
