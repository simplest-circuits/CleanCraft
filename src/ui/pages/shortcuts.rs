//! Broken shortcuts (section 6): scan, a list with nothing ticked, and
//! "Remove selected", which moves the files into the undo store (S-08).

use std::sync::Arc;

use chrono::Utc;
use eframe::egui::{RichText, Ui};

use super::{lost_job_text, outcome_tone, page_scroll};
use crate::engine::common::EngineError;
use crate::engine::records;
use crate::engine::shortcuts::{
    self, BrokenShortcut, ShortcutRemoval, ShortcutScan, remove_shortcuts, scan_shortcuts,
};
use crate::ui::app::Page;
use crate::ui::i18n::{count, engine_text, tr, trf, trn};
use crate::ui::icons::Icon;
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

enum Message {
    Scanned(Box<ShortcutScan>),
    Removed(Box<Result<ShortcutRemoval, EngineError>>),
}

/// The page for broken shortcuts.
#[derive(Default)]
pub struct ShortcutsPage {
    scan: Option<Arc<ShortcutScan>>,
    ticked: Vec<bool>,
    confirm: bool,
    removal: Option<ShortcutRemoval>,
    job: Option<Job<Message>>,
}

/// True if the shortcut can be ticked: shortcuts in all-users folders need
/// administrator rights (S-08, G-07).
pub fn selectable(item: &BrokenShortcut, elevated: bool) -> bool {
    elevated || !item.needs_elevation
}

/// The ticked shortcuts that can be removed, in scan order.
pub fn selected_items(scan: &ShortcutScan, ticked: &[bool], elevated: bool) -> Vec<BrokenShortcut> {
    scan.shortcuts
        .iter()
        .zip(ticked)
        .filter(|(item, ticked)| **ticked && selectable(item, elevated))
        .map(|(item, _)| item.clone())
        .collect()
}

impl ShortcutsPage {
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

    /// Starts the scan (reads only; the shell's repair function is never
    /// called, S-04).
    pub fn start_scan(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        self.removal = None;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.shortcut_env();
            Message::Scanned(Box::new(scan_shortcuts(&env, control)))
        }));
    }

    /// Ticks every shortcut that can be ticked (used by the page renders;
    /// the page itself starts with nothing ticked).
    pub fn tick_all(&mut self, shared: &Shared) {
        if let Some(scan) = &self.scan {
            self.ticked = scan
                .shortcuts
                .iter()
                .map(|item| selectable(item, shared.system.elevated))
                .collect();
        }
    }

    /// Opens the confirmation of "Remove selected".
    pub fn ask_to_remove(&mut self) {
        self.confirm = true;
    }

    /// Moves the ticked shortcuts into the undo store. Called when the
    /// confirmation was accepted.
    pub fn start_removal(&mut self, ui: &Ui, shared: &Shared) {
        let Some(scan) = self.scan.clone() else {
            return;
        };
        let items = selected_items(&scan, &self.ticked, shared.system.elevated);
        let system = Arc::clone(&shared.system);
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.shortcut_env();
            let result = remove_shortcuts(&env, &items, &system.data, Utc::now(), control);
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
                self.ticked = vec![false; scan.shortcuts.len()];
                self.scan = Some(Arc::new(*scan));
            }
            Ok(Message::Removed(result)) => match *result {
                Ok(removal) => {
                    let record = records::shortcuts_record(Utc::now(), &removal);
                    shared.record_run(record, &records::failed_in_shortcuts(&removal));
                    self.removal = Some(removal);
                    self.scan = None;
                }
                Err(error) => {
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
                crate::ui::app::Page::Shortcuts.icon(),
                &tr("Broken shortcuts"),
                &tr(
                    "Finds shortcuts on the desktop, in the start menu and in “Send to” whose target no longer exists. Nothing is ticked for you.",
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
                    Icon::Unlink,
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

    fn scan_ui(&mut self, ui: &mut Ui, shared: &mut Shared, scan: &ShortcutScan) {
        let elevated = shared.system.elevated;
        let selected = selected_items(scan, &self.ticked, elevated).len();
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
                            RichText::new(trf(
                                "{examined} shortcuts examined, {broken} broken",
                                &[
                                    ("examined", &count(scan.examined)),
                                    ("broken", &count(scan.shortcuts.len() as u64)),
                                ],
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
        if scan.shortcuts.is_empty() {
            widgets::empty_state(ui, Icon::CircleCheck, &tr("No broken shortcut was found."));
            return;
        }
        // Two groups: the folders of this account, and the folders all
        // accounts share, where removing needs administrator rights (S-08).
        for all_users in [false, true] {
            let rows: Vec<(usize, &BrokenShortcut)> = scan
                .shortcuts
                .iter()
                .enumerate()
                .filter(|(_, item)| item.needs_elevation == all_users)
                .collect();
            if rows.is_empty() {
                continue;
            }
            let (icon, tint, title) = if all_users {
                (
                    Icon::Monitor,
                    Tint::Series(6),
                    tr("For all accounts of this PC"),
                )
            } else {
                (Icon::User, Tint::Series(5), tr("For this account"))
            };
            widgets::section_tile(ui, icon, tint, &title, Some(&count(rows.len() as u64)));
            widgets::card(ui, |ui| {
                let p = palette(ui);
                let widths = widgets::column_widths(
                    ui.available_width(),
                    &[
                        Col::Fixed(24.0),
                        Col::Flex(0.8),
                        Col::Flex(1.2),
                        Col::Flex(1.3),
                    ],
                    ui.spacing().item_spacing.x,
                );
                widgets::header_row(
                    ui,
                    &widths,
                    &[
                        ("", false),
                        (&tr("Name"), false),
                        (&tr("Folder"), false),
                        (&tr("Missing target"), false),
                    ],
                );
                for (index, item) in rows {
                    let usable = selectable(item, elevated);
                    let ink = if usable { p.ink } else { p.ink_weak };
                    ui.horizontal(|ui| {
                        widgets::cell(ui, widths[0], |ui| {
                            if let Some(ticked) = self.ticked.get_mut(index) {
                                // Two shortcuts can share a name; the path
                                // tells them apart.
                                ui.add_enabled(usable, widgets::Check::without_text(ticked))
                                    .on_hover_text(&item.name)
                                    .accessible_name(shared.show_path(&item.path));
                            }
                        });
                        widgets::text_cell(ui, widths[1], RichText::new(&item.name).color(ink));
                        widgets::text_cell(
                            ui,
                            widths[2],
                            RichText::new(shared.show(&item.folder))
                                .text_style(eframe::egui::TextStyle::Button)
                                .color(ink),
                        );
                        widgets::text_cell(
                            ui,
                            widths[3],
                            RichText::new(shared.show(&item.target))
                                .text_style(eframe::egui::TextStyle::Button)
                                .color(ink),
                        );
                    });
                    if !usable {
                        // G-07: locked, which is no fault of the shortcut.
                        ui.horizontal(|ui| {
                            ui.add_space(widths[0] + ui.spacing().item_spacing.x);
                            widgets::status(
                                ui,
                                Tone::Neutral,
                                Icon::Lock,
                                tr("needs administrator rights"),
                            );
                        });
                        ui.add_space(2.0);
                    }
                }
            });
        }
        if scan
            .shortcuts
            .iter()
            .any(|item| !selectable(item, elevated))
        {
            super::administrator_note(ui);
        }
    }

    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(scan) = self.scan.clone() else {
            self.confirm = false;
            return;
        };
        let selected = selected_items(&scan, &self.ticked, shared.system.elevated);
        let choice = widgets::dialog(
            ui.ctx(),
            "shortcut-confirm",
            &trn(
                selected.len() as u64,
                "Remove {n} shortcut?",
                "Remove {n} shortcuts?",
            ),
            |ui| {
                let names: Vec<String> = selected
                    .iter()
                    .take(12)
                    .map(|item| item.name.clone())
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
                widgets::note_text(ui, Tone::Info, &tr(shortcuts::CONFIRM_TEXT));
            },
            |ui| widgets::confirm_buttons(ui, &tr("Remove"), !selected.is_empty(), false),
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
        let (tone, icon) = if removal.cancelled {
            (Tone::Neutral, Icon::CircleMinus)
        } else if removal.moved > 0 {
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
                (tr("Moved to the undo store:"), count(removal.moved)),
                (tr("Not moved:"), count(removal.skipped)),
            ],
            |ui| {
                widgets::fact(ui, &tr("Backup:"), &shared.show_path(&removal.backup_dir));
                if removal.cancelled {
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
        widgets::card(ui, |ui| {
            let widths = widgets::column_widths(
                ui.available_width(),
                &[Col::Flex(1.0), Col::Fixed(240.0)],
                ui.spacing().item_spacing.x,
            );
            widgets::header_row(
                ui,
                &widths,
                &[(&tr("Shortcut"), false), (&tr("Result"), false)],
            );
            for result in &removal.results {
                ui.horizontal(|ui| {
                    widgets::text_cell(
                        ui,
                        widths[0],
                        RichText::new(shared.show(&result.path))
                            .text_style(eframe::egui::TextStyle::Button),
                    );
                    let tone = result.outcome.map_or(Tone::Neutral, outcome_tone);
                    widgets::cell(ui, widths[1], |ui| {
                        widgets::status(
                            ui,
                            tone,
                            widgets::outcome_icon(tone),
                            engine_text(&result.text()),
                        );
                    });
                });
            }
        });
        if again {
            self.start_scan(ui, shared);
        } else if close {
            self.removal = None;
        }
    }
}
