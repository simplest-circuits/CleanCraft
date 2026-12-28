//! Disk clean-up (section 3): scan, a list of categories in three groups,
//! "Clean selected" with the confirmation of G-16.

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use eframe::egui::{Align, Layout, RichText, Ui};

use super::{
    ResultRow, category_look, file_list, files_button, lost_job_text, page_scroll, result_row,
    run_summary,
};
use crate::engine::disk::{
    CategoryClean, CategoryKind, CategoryScan, CategoryStatus, DiskScan, Group, Rating,
    clean_category, scan_disk,
};
use crate::engine::fsclean::ScanItem;
use crate::engine::records;
use crate::engine::undo::NO_UNDO_NOTE;
use crate::ui::i18n::{engine_text, size, tr, trf, trn};
use crate::ui::icons::{self, Icon};
use crate::ui::shared::{Notice, Shared};
use crate::ui::theme::palette;
use crate::ui::widgets::{self, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

enum Message {
    Scanned(Box<DiskScan>, DateTime<Utc>),
    Cleaned(Vec<CategoryClean>),
}

/// The disk clean-up page.
#[derive(Default)]
pub struct DiskPage {
    scan: Option<Arc<DiskScan>>,
    scanned_at: Option<DateTime<Utc>>,
    ticked: Vec<bool>,
    expanded: BTreeSet<usize>,
    confirm: bool,
    results: Option<Vec<CategoryClean>>,
    job: Option<Job<Message>>,
}

/// True if a row can be ticked at all: ready and not empty.
pub fn selectable(row: &CategoryScan) -> bool {
    row.status == CategoryStatus::Ready && row.items > 0
}

/// The ticks after a scan: safe rows start ticked, review-first rows
/// unticked (G-06); rows that cannot be cleaned are never ticked (G-07).
pub fn initial_ticks(scan: &DiskScan) -> Vec<bool> {
    scan.categories
        .iter()
        .map(|row| row.preselected() && selectable(row))
        .collect()
}

/// The ticked rows that will be cleaned, with their indices.
pub fn selected_rows<'a>(scan: &'a DiskScan, ticked: &[bool]) -> Vec<(usize, &'a CategoryScan)> {
    scan.categories
        .iter()
        .enumerate()
        .filter(|(index, row)| selectable(row) && ticked.get(*index).copied().unwrap_or(false))
        .collect()
}

fn group_icon(group: Group) -> Icon {
    match group {
        Group::Windows => Icon::Monitor,
        Group::Programs => Icon::Package,
        Group::RecycleBin => Icon::Trash,
    }
}

fn group_title(group: Group) -> String {
    match group {
        Group::Windows => tr("Windows"),
        Group::Programs => tr("Programs"),
        Group::RecycleBin => tr("Recycle bin"),
    }
}

/// The badge of rule G-06.
pub fn rating_badge(ui: &mut Ui, rating: Rating) {
    let tone = match rating {
        Rating::Safe => Tone::Good,
        Rating::ReviewFirst => Tone::Warn,
    };
    let hover = match rating {
        Rating::Safe => {
            tr("Rebuilt by its owner when needed; holds no settings, sign-ins or documents.")
        }
        Rating::ReviewFirst => tr("You may miss this data. Look at the list before you tick it."),
    };
    let icon = match rating {
        Rating::Safe => Icon::CircleCheck,
        Rating::ReviewFirst => Icon::Eye,
    };
    widgets::badge_with(ui, tone, Some(icon), &tr(rating.label())).on_hover_text(hover);
}

impl DiskPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm = false;
    }

    /// Opens the file list of one row.
    pub fn expand(&mut self, row: usize) {
        self.expanded.insert(row);
    }

    /// Ticks every row that can be cleaned, the review-first rows too
    /// (used by the page renders on the demo data).
    pub fn tick_all(&mut self) {
        if let Some(scan) = &self.scan {
            self.ticked = scan.categories.iter().map(selectable).collect();
        }
    }

    /// True while a scan or clean runs.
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
        self.results = None;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let now = Utc::now();
            let env = system.disk_env(&settings, now);
            Message::Scanned(Box::new(scan_disk(&env, system.ops(), control)), now)
        }));
    }

    /// Opens the confirmation of "Clean selected".
    pub fn ask_to_clean(&mut self) {
        self.confirm = true;
    }

    /// Cleans the ticked rows. Called when the confirmation was accepted.
    pub fn start_clean(&mut self, ui: &Ui, shared: &Shared) {
        let (Some(scan), Some(scanned_at)) = (self.scan.clone(), self.scanned_at) else {
            return;
        };
        let rows: Vec<CategoryScan> = selected_rows(&scan, &self.ticked)
            .into_iter()
            .map(|(_, row)| row.clone())
            .collect();
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.disk_env(&settings, scanned_at);
            let mut results = Vec::new();
            for row in &rows {
                if control.cancelled() {
                    break;
                }
                results.push(clean_category(row, &env, system.ops(), control));
            }
            Message::Cleaned(results)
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
            Ok(Message::Scanned(scan, at)) => {
                self.ticked = initial_ticks(&scan);
                self.expanded.clear();
                self.scan = Some(Arc::new(*scan));
                self.scanned_at = Some(at);
            }
            Ok(Message::Cleaned(results)) => {
                let record = records::disk_record(Utc::now(), &results);
                shared.record_run(record, &records::failed_in_disk(&results));
                self.results = Some(results);
                self.expanded.clear();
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
                crate::ui::app::Page::Disk.icon(),
                &tr("Disk clean-up"),
                &tr(
                    "Lists files that Windows and programs left behind. Safe categories start ticked; categories marked “review first” are for you to decide.",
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
            if self.results.is_some() {
                self.results_ui(ui, shared);
                return;
            }
            let Some(scan) = self.scan.clone() else {
                let mut scan = false;
                widgets::hero_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::icon_tile(ui, Icon::Search, 52.0, Tint::Accent);
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(tr("Not scanned yet"))
                                    .text_style(crate::ui::theme::title_style()),
                            );
                            widgets::weak(
                                ui,
                                tr("A scan only reads. Nothing is removed before you confirm it."),
                            );
                            ui.add_space(8.0);
                            scan = widgets::primary_button_with(
                                ui,
                                !shared.busy,
                                Icon::Search,
                                &tr("Scan"),
                            )
                            .on_disabled_hover_text(Shared::busy_hint())
                            .clicked();
                        });
                    });
                });
                if scan {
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

    fn scan_ui(&mut self, ui: &mut Ui, shared: &mut Shared, scan: &DiskScan) {
        let selected = selected_rows(scan, &self.ticked);
        let total: u64 = selected.iter().map(|(_, row)| row.size).sum();
        // What the scan found, one part per category that can be cleaned.
        let ready: Vec<&CategoryScan> = scan
            .categories
            .iter()
            .filter(|row| selectable(row))
            .collect();
        // Each part has the colour of its row's symbol tile.
        let found: Vec<(f32, eframe::egui::Color32)> = ready
            .iter()
            .map(|row| {
                let (ink, _) = widgets::tint_colours(ui, category_look(&row.id).1);
                (row.size as f32, ink)
            })
            .collect();
        let mut clean = false;
        let mut again = false;
        widgets::hero_card(ui, |ui| {
            let p = palette(ui);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(tr("Selected")).small().color(p.ink_weak));
                    ui.label(
                        RichText::new(size(total))
                            .size(p.figure)
                            .family(crate::ui::theme::semibold())
                            .color(p.accent_ink),
                    );
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new(tr("Found in all ready categories"))
                            .small()
                            .color(p.ink_weak),
                    );
                    ui.label(
                        RichText::new(size(scan.total_size()))
                            .size(p.figure)
                            .family(crate::ui::theme::semibold()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    again =
                        widgets::button_with(ui, !shared.busy, Icon::Refresh, &tr("Scan again"))
                            .clicked();
                    let label = trf("Clean selected — {size}", &[("size", &size(total))]);
                    clean = widgets::primary_button_with(
                        ui,
                        !selected.is_empty() && !shared.busy,
                        Icon::Brush,
                        &label,
                    )
                    .clicked();
                });
            });
            ui.add_space(10.0);
            let width = ui.available_width();
            let parts = widgets::segment_bar(ui, width, 10.0, &found);
            // Under the pointer a part says which category it is.
            for (index, (row, part)) in ready.iter().zip(parts).enumerate() {
                if let Some(part) = part {
                    ui.interact(
                        part.expand2(eframe::egui::vec2(0.0, 4.0)),
                        ui.scope_id().with(("disk-part", index)),
                        eframe::egui::Sense::hover(),
                    )
                    .on_hover_text(trf(
                        "{name}: {size}",
                        &[("name", &engine_text(&row.name)), ("size", &size(row.size))],
                    ));
                }
            }
        });
        if clean {
            self.ask_to_clean();
        } else if again {
            self.start_scan(ui, shared);
        }
        for group in [Group::Windows, Group::Programs, Group::RecycleBin] {
            let rows: Vec<(usize, &CategoryScan)> = scan
                .categories
                .iter()
                .enumerate()
                .filter(|(_, row)| row.group == group && row.status != CategoryStatus::NotPresent)
                .collect();
            if rows.is_empty() {
                continue;
            }
            widgets::section_with(ui, group_icon(group), &group_title(group));
            widgets::card(ui, |ui| {
                for (position, (index, row)) in rows.into_iter().enumerate() {
                    if position > 0 {
                        widgets::thin_line(ui);
                    }
                    self.row_ui(ui, shared, index, row);
                }
            });
        }
        if scan
            .categories
            .iter()
            .any(|row| row.status == CategoryStatus::NeedsAdministrator)
        {
            super::administrator_note(ui);
        }
    }

    fn row_ui(&mut self, ui: &mut Ui, shared: &Shared, index: usize, row: &CategoryScan) {
        let p = palette(ui);
        let name = engine_text(&row.name);
        let (icon, tint) = category_look(&row.id);
        ui.horizontal(|ui| {
            ui.set_min_height(widgets::ROW_TILE + 4.0);
            let ticked = if selectable(row) {
                self.ticked.get_mut(index)
            } else {
                None
            };
            let response = match ticked {
                Some(ticked) => {
                    ui.add(widgets::Check::with_tile(ticked, icon, tint, name.as_str()))
                }
                None => {
                    // G-07 and empty rows: greyed out, no check box.
                    widgets::check_room(ui);
                    widgets::icon_tile(ui, icon, widgets::ROW_TILE, Tint::Quiet);
                    ui.label(RichText::new(name.as_str()).color(p.ink_weak))
                }
            };
            if let Some(description) = &row.description {
                response.on_hover_text(description);
            }
            rating_badge(ui, row.rating);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(note) = row.status.note() {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    // A locked row is no fault: its words are quiet. A row
                    // that was skipped for another reason says so in the
                    // colour of a hint.
                    let (mark, ink) = if row.status == CategoryStatus::NeedsAdministrator {
                        (Icon::Lock, p.ink_weak)
                    } else {
                        (Icon::CircleMinus, p.warn)
                    };
                    ui.label(RichText::new(tr(note)).color(ink));
                    icons::show(ui, mark, 14.0, ink);
                    return;
                }
                if row.items == 0 {
                    widgets::weak(ui, tr("nothing found"));
                    return;
                }
                if row.kind != CategoryKind::InternetCache {
                    let open = self.expanded.contains(&index);
                    if files_button(ui, open, &name).clicked() {
                        if open {
                            self.expanded.remove(&index);
                        } else {
                            self.expanded.insert(index);
                        }
                    }
                } else {
                    widgets::icon_button_room(ui);
                }
                widgets::cell_right(ui, 74.0, |ui| {
                    ui.label(RichText::new(size(row.size)).family(crate::ui::theme::semibold()));
                });
                widgets::cell_right(ui, 92.0, |ui| {
                    widgets::weak(ui, trn(row.items, "{n} item", "{n} items"));
                });
            });
        });
        if self.expanded.contains(&index) && row.status == CategoryStatus::Ready {
            ui.indent(("disk-files", index), |ui| {
                if row.kind == CategoryKind::RecycleBin {
                    for drive in &row.drives {
                        ui.horizontal(|ui| {
                            ui.label(&drive.root);
                            widgets::weak(ui, trn(drive.items, "{n} item", "{n} items"));
                            ui.label(size(drive.size));
                        });
                    }
                } else {
                    let items: Vec<&ScanItem> =
                        row.parts.iter().flat_map(|part| &part.scan.items).collect();
                    file_list(ui, ("disk-file-list", index), &items, shared);
                }
            });
        }
    }

    /// The confirmation of "Clean selected": the ticked categories, the
    /// total, the sentence of G-16 and the note of U-04.
    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(scan) = self.scan.clone() else {
            self.confirm = false;
            return;
        };
        let selected = selected_rows(&scan, &self.ticked);
        let total: u64 = selected.iter().map(|(_, row)| row.size).sum();
        let choice = widgets::dialog(
            ui.ctx(),
            "disk-confirm",
            &tr("Clean the selected categories?"),
            |ui| {
                for (_, row) in &selected {
                    ui.horizontal(|ui| {
                        ui.label(format!("• {}", engine_text(&row.name)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(size(row.size));
                        });
                    });
                }
                ui.add_space(4.0);
                widgets::fact(ui, &tr("Total:"), &size(total));
                ui.add_space(4.0);
                widgets::note_box(ui, Tone::Danger, |ui| {
                    ui.label(
                        RichText::new(tr(
                            "Deletion is permanent. The files are not moved to the recycle bin.",
                        ))
                        .family(crate::ui::theme::semibold()),
                    );
                    ui.label(tr(NO_UNDO_NOTE));
                });
                for (_, row) in &selected {
                    if let Some(note) = &row.confirm_note {
                        widgets::note_text(ui, Tone::Warn, &engine_text(note));
                    }
                }
            },
            |ui| {
                widgets::confirm_buttons(ui, &tr("Delete permanently"), !selected.is_empty(), true)
            },
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm = false,
            DialogChoice::Confirmed => {
                self.confirm = false;
                self.start_clean(ui, shared);
            }
        }
    }

    fn results_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(results) = &self.results else {
            return;
        };
        let freed: u64 = results.iter().map(|r| r.report.bytes_freed).sum();
        let removed: u64 = results.iter().map(|r| r.report.removed).sum();
        let skipped: u64 = results.iter().map(|r| r.report.skipped).sum();
        let cancelled = results.iter().any(|r| r.report.cancelled);
        let mut again = false;
        let mut close = false;
        run_summary(ui, freed, removed, skipped, cancelled, |ui| {
            ui.horizontal(|ui| {
                again = widgets::primary_button_with(
                    ui,
                    !shared.busy,
                    Icon::Refresh,
                    &tr("Scan again"),
                )
                .clicked();
                close = widgets::button(ui, true, &tr("Close result")).clicked();
            });
        });
        let mut toggled = None;
        if !results.is_empty() {
            ui.add_space(6.0);
            widgets::card(ui, |ui| {
                for (index, result) in results.iter().enumerate() {
                    if index > 0 {
                        widgets::thin_line(ui);
                    }
                    let name = engine_text(&result.name);
                    let (icon, tint) = category_look(&result.id);
                    let row = ResultRow {
                        icon,
                        tint,
                        title: &name,
                        freed: result.report.bytes_freed,
                        removed: result.report.removed,
                        skipped: result.report.skipped,
                        note: result
                            .note
                            .as_ref()
                            .map(|note| shared.show(&engine_text(note))),
                        results: Some(&result.report.results),
                        open: self.expanded.contains(&index),
                    };
                    if result_row(ui, shared, ("disk", index), &row) {
                        toggled = Some(index);
                    }
                }
            });
        }
        if let Some(index) = toggled
            && !self.expanded.remove(&index)
        {
            self.expanded.insert(index);
        }
        if again {
            self.start_scan(ui, shared);
        } else if close {
            self.results = None;
        }
    }
}
