//! Broken registry entries (section 5): the notice of R-01, a scan, a
//! list grouped by category with nothing ticked, and "Remove selected"
//! with a backup first (R-08).

use std::sync::Arc;

use chrono::Utc;
use eframe::egui::{RichText, Ui};

use super::{lost_job_text, outcome_tone, page_scroll};
use crate::engine::common::EngineError;
use crate::engine::records;
use crate::engine::registry::backup::{
    RegItemResult, RemovalReport, begin_restore_point, end_restore_point, remove_entries,
};
use crate::engine::registry::{self, RegCategory, RegEntry, RegistryScan, scan_registry};
use crate::ui::app::Page;
use crate::ui::i18n::{count, engine_text, tr, trf, trn};
use crate::ui::icons::Icon;
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

enum Message {
    Scanned(Box<RegistryScan>),
    /// No restore point could be made; nothing was removed yet (R-25).
    RestorePointFailed(String),
    Removed(Box<Result<RemovalReport, EngineError>>),
}

/// The page for broken registry entries.
#[derive(Default)]
pub struct RegistryPage {
    scan: Option<Arc<RegistryScan>>,
    ticked: Vec<bool>,
    confirm: bool,
    restore_point: bool,
    restore_point_failed: Option<String>,
    report: Option<RemovalReport>,
    job: Option<Job<Message>>,
}

/// True if the entry can be ticked: entries under `HKEY_LOCAL_MACHINE`
/// need administrator rights (R-07, G-07).
pub fn selectable(entry: &RegEntry, elevated: bool) -> bool {
    elevated || !entry.needs_elevation
}

/// The ticked entries that can be removed, in scan order.
pub fn selected_entries(scan: &RegistryScan, ticked: &[bool], elevated: bool) -> Vec<RegEntry> {
    scan.entries
        .iter()
        .zip(ticked)
        .filter(|(entry, ticked)| **ticked && selectable(entry, elevated))
        .map(|(entry, _)| entry.clone())
        .collect()
}

impl RegistryPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm = false;
        self.restore_point_failed = None;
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
        self.report = None;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.registry_env();
            Message::Scanned(Box::new(scan_registry(&env, control)))
        }));
    }

    /// Ticks every entry that can be ticked (used by the page renders; the
    /// page itself starts with nothing ticked, R-03).
    pub fn tick_all(&mut self, shared: &Shared) {
        if let Some(scan) = &self.scan {
            self.ticked = scan
                .entries
                .iter()
                .map(|entry| selectable(entry, shared.system.elevated))
                .collect();
        }
    }

    /// Opens the confirmation of "Remove selected".
    pub fn ask_to_remove(&mut self) {
        self.confirm = true;
        self.restore_point = false;
    }

    /// Writes the backup and removes the ticked entries. Called when the
    /// confirmation was accepted.
    pub fn start_removal(&mut self, ui: &Ui, shared: &Shared, with_restore_point: bool) {
        let Some(scan) = self.scan.clone() else {
            return;
        };
        let entries = selected_entries(&scan, &self.ticked, shared.system.elevated);
        let system = Arc::clone(&shared.system);
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let open = if with_restore_point {
                match begin_restore_point(system.restore_points(), system.elevated) {
                    Ok(open) => Some(open),
                    Err(text) => return Message::RestorePointFailed(text),
                }
            } else {
                None
            };
            let env = system.registry_env();
            let context = system.removal_context(Utc::now());
            let result = remove_entries(&env, &entries, &context, control);
            if let Some(open) = open {
                end_restore_point(system.restore_points(), open);
            }
            Message::Removed(Box::new(result))
        }));
    }

    /// Takes the result of the page's task if it has ended. The window
    /// calls this at the start of every frame, whichever page is open
    /// (`App::collect_finished`), and nothing else does: a result is taken
    /// once, and the page shows it the next time it is drawn.
    pub fn collect(&mut self, shared: &mut Shared) {
        let Some(result) = self.job.as_mut().and_then(Job::poll) else {
            return;
        };
        self.job = None;
        match result {
            Ok(Message::Scanned(scan)) => {
                // R-03: nothing is ticked after a scan.
                self.ticked = vec![false; scan.entries.len()];
                self.scan = Some(Arc::new(*scan));
            }
            Ok(Message::RestorePointFailed(text)) => self.restore_point_failed = Some(text),
            Ok(Message::Removed(result)) => match *result {
                Ok(report) => {
                    let record = records::registry_record(Utc::now(), &report);
                    shared.record_run(record, &records::failed_in_registry(&report));
                    self.report = Some(report);
                    self.scan = None;
                }
                Err(error) => {
                    // Nothing was removed: the backup comes first (R-08).
                    shared.notices.push(Notice::warn(trf(
                        "Nothing was removed. {reason}",
                        &[("reason", &texts::error_text(&error))],
                    )));
                }
            },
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
                crate::ui::app::Page::Registry.icon(),
                &tr("Broken registry entries"),
                &tr(
                    "Lists registry entries that point to a file that no longer exists. Nothing is ticked for you.",
                ),
            );
            // R-01: the notice is always on the page.
            widgets::note_text(ui, Tone::Warn, &tr(registry::NOTICE));
            ui.add_space(4.0);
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
            if self.report.is_some() {
                self.report_ui(ui, shared);
                return;
            }
            let Some(scan) = self.scan.clone() else {
                if widgets::scan_invitation(
                    ui,
                    Icon::FolderTree,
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
        if self.restore_point_failed.is_some() {
            self.restore_point_failed_ui(ui, shared);
        }
    }

    fn scan_ui(&mut self, ui: &mut Ui, shared: &mut Shared, scan: &RegistryScan) {
        let elevated = shared.system.elevated;
        let selected = selected_entries(scan, &self.ticked, elevated).len();
        let mut remove = false;
        let mut again = false;
        widgets::hero_card(ui, |ui| {
            ui.horizontal(|ui| {
                let label = trf("Remove selected ({n})", &[("n", &count(selected as u64))]);
                remove = widgets::primary_button_with(
                    ui,
                    selected > 0 && !shared.busy,
                    Icon::Trash,
                    &label,
                )
                .clicked();
                again = widgets::button_with(ui, !shared.busy, Icon::Refresh, &tr("Scan again"))
                    .clicked();
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(trn(
                                scan.entries.len() as u64,
                                "{n} entry found",
                                "{n} entries found",
                            ))
                            .family(crate::ui::theme::semibold()),
                        );
                    },
                );
            });
        });
        if remove {
            self.ask_to_remove();
        } else if again {
            self.start_scan(ui, shared);
        }
        if scan.entries.is_empty() {
            widgets::empty_state(
                ui,
                Icon::CircleCheck,
                &tr("No broken registry entry was found."),
            );
            return;
        }
        for category in RegCategory::ALL {
            if scan.count(category) == 0 {
                continue;
            }
            let (icon, tint) = category_look(category);
            widgets::section_tile(
                ui,
                icon,
                tint,
                &tr(category.title()),
                Some(&count(scan.count(category) as u64)),
            );
            widgets::card(ui, |ui| {
                let mut first = true;
                for (index, entry) in scan.entries.iter().enumerate() {
                    if entry.category != category {
                        continue;
                    }
                    if !std::mem::take(&mut first) {
                        widgets::thin_line(ui);
                    }
                    self.entry_row(ui, shared, index, entry, elevated);
                }
            });
        }
        if scan
            .entries
            .iter()
            .any(|entry| !selectable(entry, elevated))
        {
            super::administrator_note(ui);
        }
    }

    /// One entry: the key on the first line with its check box, then the
    /// value name and data, then the reason. The lines wrap, so that long
    /// keys and paths can be read in full.
    fn entry_row(
        &mut self,
        ui: &mut Ui,
        shared: &Shared,
        index: usize,
        entry: &RegEntry,
        elevated: bool,
    ) {
        let p = palette(ui);
        let usable = selectable(entry, elevated);
        let ink = if usable { p.ink } else { p.ink_weak };
        let key = shared.show(&texts::reg_key_text(&entry.key_display()));
        let value = shared.show(&texts::reg_value_text(&entry.value_display()));
        ui.horizontal_top(|ui| {
            if let Some(ticked) = self.ticked.get_mut(index) {
                // The check box has no text of its own: it is named with
                // the entry it stands for.
                let name = if value.is_empty() {
                    key.clone()
                } else {
                    format!("{key} — {value}")
                };
                ui.add_enabled(usable, widgets::Check::without_text(ticked))
                    .on_hover_text(tr("Tick to remove this entry"))
                    .on_disabled_hover_text(tr("needs administrator rights"))
                    .accessible_name(name);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                fact_line(ui, &tr("Key:"), &key, ink);
                if !value.is_empty() {
                    fact_line(ui, &tr("Value name:"), &value, ink);
                }
                if !entry.data.is_empty() {
                    fact_line(ui, &tr("Data:"), &shared.show(&entry.data), ink);
                }
                let mut reason = shared.show(&engine_text(&entry.reason));
                if let Some(warning) = &entry.warning {
                    reason.push_str(" — ");
                    reason.push_str(&engine_text(warning));
                }
                fact_line(ui, &tr("Reason:"), &reason, ink);
                if !usable {
                    // G-07: locked, which is no fault of the entry.
                    widgets::status(
                        ui,
                        Tone::Neutral,
                        Icon::Lock,
                        tr("needs administrator rights"),
                    );
                }
            });
        });
    }

    /// The confirmation: repeats the notice (R-01), names the backup and
    /// offers the restore point when elevated (R-25).
    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(scan) = self.scan.clone() else {
            self.confirm = false;
            return;
        };
        let elevated = shared.system.elevated;
        let selected = selected_entries(&scan, &self.ticked, elevated);
        let undo_dir = shared.show_path(&shared.system.data.registry_undo_dir());
        let restore_point = &mut self.restore_point;
        let choice = widgets::dialog(
            ui.ctx(),
            "registry-confirm",
            &trn(
                selected.len() as u64,
                "Remove {n} registry entry?",
                "Remove {n} registry entries?",
            ),
            |ui| {
                widgets::note_text(ui, Tone::Warn, &tr(registry::NOTICE));
                ui.add_space(4.0);
                ui.label(trf(
                    "Before anything is removed, a backup is written to a new folder in {folder}. If the backup cannot be written and read back, nothing is removed. You can put the entries back in the undo centre.",
                    &[("folder", &undo_dir)],
                ));
                let warnings: Vec<String> = selected
                    .iter()
                    .filter_map(|entry| entry.warning.as_ref())
                    .map(|warning| engine_text(warning))
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                if !warnings.is_empty() {
                    ui.add_space(4.0);
                    widgets::bullets(ui, &warnings);
                }
                if elevated {
                    ui.add_space(6.0);
                    ui.add(widgets::Check::new(restore_point, tr("Create a Windows restore point first")))
                        .on_hover_text(tr(
                            "Slow: Windows saves the whole registry. Windows may skip it if a restore point was made in the last 24 hours.",
                        ));
                }
            },
            |ui| {
                widgets::confirm_buttons(ui, &tr("Back up and remove"), !selected.is_empty(), true)
            },
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm = false,
            DialogChoice::Confirmed => {
                self.confirm = false;
                let with_restore_point = self.restore_point && elevated;
                self.start_removal(ui, shared, with_restore_point);
            }
        }
    }

    /// R-25: no restore point was made; the user may continue or cancel.
    fn restore_point_failed_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(text) = self.restore_point_failed.clone() else {
            return;
        };
        let choice = widgets::dialog(
            ui.ctx(),
            "registry-restore-point",
            &tr("No restore point"),
            |ui| {
                ui.label(engine_text(&text));
                ui.label(tr(
                    "Nothing was removed so far. You can continue without a restore point; the backup for the undo centre is written in either case.",
                ));
            },
            // The question can wait for its answer while another page is
            // open, and another task may have been started there since:
            // the removal starts only when nothing else runs.
            |ui| {
                widgets::confirm_buttons(
                    ui,
                    &tr("Continue without restore point"),
                    !shared.busy,
                    true,
                )
            },
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.restore_point_failed = None,
            DialogChoice::Confirmed => {
                self.restore_point_failed = None;
                self.start_removal(ui, shared, false);
            }
        }
    }

    fn report_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(report) = &self.report else {
            return;
        };
        let mut again = false;
        let mut close = false;
        let (tone, icon) = if report.cancelled {
            (Tone::Neutral, Icon::CircleMinus)
        } else if report.removed > 0 {
            (Tone::Good, Icon::Check)
        } else {
            (Tone::Neutral, Icon::CircleCheck)
        };
        widgets::result_card(
            ui,
            tone,
            icon,
            &tr("Result"),
            &[
                (tr("Removed:"), count(report.removed)),
                (tr("Not removed:"), count(report.skipped)),
            ],
            |ui| {
                widgets::fact(ui, &tr("Backup:"), &shared.show_path(&report.backup_dir));
                if report.cancelled {
                    widgets::weak(
                        ui,
                        tr("The run was cancelled. What had been removed by then stays removed."),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button_with(ui, true, Icon::Undo, &tr("Open undo centre"))
                        .clicked()
                    {
                        shared.navigate = Some(Page::Undo);
                    }
                    again =
                        widgets::button_with(ui, !shared.busy, Icon::Refresh, &tr("Scan again"))
                            .clicked();
                    close = widgets::button(ui, true, &tr("Close result")).clicked();
                });
            },
        );
        ui.add_space(4.0);
        // R-22 while CleanCraft runs with administrator rights: the same
        // note for every deleted key, said once instead of on each row.
        let no_reg_files = report
            .results
            .iter()
            .any(|item| item.note.as_deref() == Some(registry::backup::NO_REG_FILE_ELEVATED));
        if no_reg_files {
            widgets::note_text(ui, Tone::Info, &tr(registry::backup::NO_REG_FILE_ELEVATED));
        }
        widgets::card(ui, |ui| {
            let widths = widgets::column_widths(
                ui.available_width(),
                &[Col::Flex(1.0), Col::Fixed(170.0), Col::Fixed(220.0)],
                ui.spacing().item_spacing.x,
            );
            widgets::header_row(
                ui,
                &widths,
                &[
                    (&tr("Key"), false),
                    (&tr("Value name"), false),
                    (&tr("Result"), false),
                ],
            );
            for item in &report.results {
                result_row(ui, shared, &widths, item);
            }
        });
        if again {
            self.start_scan(ui, shared);
        } else if close {
            self.report = None;
        }
    }
}

fn result_row(ui: &mut Ui, shared: &Shared, widths: &[f32], item: &RegItemResult) {
    ui.horizontal(|ui| {
        widgets::text_cell(
            ui,
            widths[0],
            RichText::new(shared.show(&texts::reg_key_text(&item.key)))
                .text_style(eframe::egui::TextStyle::Button),
        );
        widgets::text_cell(
            ui,
            widths[1],
            RichText::new(shared.show(&texts::reg_value_text(&item.value)))
                .text_style(eframe::egui::TextStyle::Button),
        );
        let (tone, mut text) = match item.outcome {
            Some(outcome) => (outcome_tone(outcome), engine_text(&outcome.to_string())),
            None => (Tone::Neutral, tr("not removed")),
        };
        let note = item
            .note
            .as_ref()
            .filter(|note| note.as_str() != registry::backup::NO_REG_FILE_ELEVATED);
        if let Some(note) = note {
            text.push_str(" — ");
            text.push_str(&shared.show(&engine_text(note)));
        }
        widgets::cell(ui, widths[2], |ui| {
            widgets::status(ui, tone, widgets::outcome_icon(tone), text);
        });
    });
}

/// The symbol and the tint of a group of registry entries.
fn category_look(category: RegCategory) -> (Icon, Tint) {
    match category {
        RegCategory::ApplicationPaths => (Icon::AppWindow, Tint::Series(5)),
        RegCategory::StartupPrograms => (Icon::LogIn, Tint::Series(1)),
        RegCategory::SharedFileCounters => (Icon::Files, Tint::Series(4)),
        RegCategory::UninstallEntries => (Icon::Package, Tint::Series(7)),
        RegCategory::UserFileAssociations => (Icon::Link, Tint::Series(6)),
    }
}

/// "Label: text" in small type; the text wraps.
fn fact_line(ui: &mut Ui, label: &str, text: &str, ink: eframe::egui::Color32) {
    let weak = palette(ui).ink_weak;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.allocate_ui_with_layout(
            eframe::egui::vec2(96.0, 16.0),
            eframe::egui::Layout::left_to_right(eframe::egui::Align::Min),
            |ui| {
                ui.set_min_width(96.0);
                ui.label(RichText::new(label).small().color(weak));
            },
        );
        ui.add(
            eframe::egui::Label::new(
                RichText::new(text)
                    .text_style(eframe::egui::TextStyle::Button)
                    .color(ink),
            )
            .wrap(),
        );
    });
}
