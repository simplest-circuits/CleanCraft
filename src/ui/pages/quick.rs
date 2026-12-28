//! Quick clean (section 2): one "Scan", then "Clean now" for the safe
//! categories, with "Review details" to untick groups.

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use eframe::egui::{Align, Layout, Rect, RichText, Ui, Vec2};

use super::{
    ResultRow, category_look, file_list, files_button, lost_job_text, page_scroll, result_row,
};
use crate::engine::disk::CategoryStatus;
use crate::engine::quick::{QuickReport, QuickScan, clean_quick, scan_quick};
use crate::engine::stats::RunKind;
use crate::ui::app::Page;
use crate::ui::i18n::{self, count, size, tr, trf, trn};
use crate::ui::icons::{self, Icon};
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Tint};
use crate::ui::worker::Job;

enum Message {
    Scanned(Box<QuickScan>, DateTime<Utc>),
    Cleaned(QuickReport),
}

/// The quick-clean page.
#[derive(Default)]
pub struct QuickPage {
    scan: Option<Arc<QuickScan>>,
    scanned_at: Option<DateTime<Utc>>,
    ticked: Vec<bool>,
    review: bool,
    expanded: BTreeSet<usize>,
    report: Option<(QuickReport, bool)>,
    /// Counts the scans and results shown, so that each one settles into
    /// place once.
    shown: u64,
    job: Option<Job<Message>>,
}

/// The size "Clean now" would free: the ticked, cleanable groups.
pub fn ticked_size(scan: &QuickScan, ticked: &[bool]) -> u64 {
    scan.groups
        .iter()
        .zip(ticked)
        .filter(|(group, ticked)| group.cleanable && **ticked)
        .map(|(group, _)| group.size)
        .sum()
}

/// The indices `clean_quick` gets: ticked and cleanable.
pub fn ticked_indices(scan: &QuickScan, ticked: &[bool]) -> Vec<usize> {
    scan.groups
        .iter()
        .zip(ticked)
        .enumerate()
        .filter(|(_, (group, ticked))| group.cleanable && **ticked)
        .map(|(index, _)| index)
        .collect()
}

/// Q-01: all cleanable groups start ticked.
pub fn initial_ticks(scan: &QuickScan) -> Vec<bool> {
    let all = scan.all_ticked();
    (0..scan.groups.len())
        .map(|index| all.contains(&index))
        .collect()
}

impl QuickPage {
    /// Shows or hides the check boxes and file lists of "Review details".
    pub fn set_review(&mut self, review: bool) {
        self.review = review;
    }

    /// Opens the file list of one group.
    pub fn expand(&mut self, group: usize) {
        self.expanded.insert(group);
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

    /// Shows a finished report (used by the banner of the automatic
    /// clean-up, A-05).
    pub fn show_report(&mut self, report: QuickReport, automatic: bool) {
        self.report = Some((report, automatic));
        self.shown += 1;
        self.expanded.clear();
        self.scan = None;
    }

    /// Starts the scan (G-02: reads only).
    pub fn start_scan(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        self.report = None;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let now = Utc::now();
            let disk_env = system.disk_env(&settings, now);
            let browser_env = system.browser_env(&settings, now);
            let scan = scan_quick(&disk_env, system.ops(), &browser_env, control);
            Message::Scanned(Box::new(scan), now)
        }));
    }

    /// "Clean now" (Q-02): no second confirmation.
    pub fn start_clean(&mut self, ui: &Ui, shared: &Shared) {
        let (Some(scan), Some(scanned_at)) = (self.scan.clone(), self.scanned_at) else {
            return;
        };
        let ticked = ticked_indices(&scan, &self.ticked);
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        self.job = Some(Job::start(ui.ctx(), move |control| {
            // The environment of the scan, built the same way (G-14).
            let disk_env = system.disk_env(&settings, scanned_at);
            let browser_env = system.browser_env(&settings, scanned_at);
            Message::Cleaned(clean_quick(
                &scan,
                &ticked,
                &disk_env,
                system.ops(),
                &browser_env,
                control,
            ))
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
                self.review = false;
                self.scan = Some(Arc::new(*scan));
                self.scanned_at = Some(at);
                self.shown += 1;
            }
            Ok(Message::Cleaned(report)) => {
                let record = report.record(Utc::now(), RunKind::Quick);
                shared.record_run(record, &report.failed_items());
                self.report = Some((report, false));
                self.shown += 1;
                self.expanded.clear();
                // What was scanned is gone or stale now.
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
                crate::ui::app::Page::Quick.icon(),
                &tr("Quick clean"),
                &tr(
                    "Finds what is safe to remove: temporary files, archived error reports and browser caches. A scan only reads; nothing is removed before you press “Clean now”.",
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
            if self.report.is_some() {
                self.report_ui(ui, shared);
            } else {
                match self.scan.clone() {
                    None => self.start_ui(ui, shared),
                    Some(scan) => self.scan_ui(ui, shared, &scan),
                }
            }
            overview(ui, shared);
        });
    }

    fn start_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let mut scan = false;
        widgets::hero_card(ui, |ui| {
            ui.horizontal(|ui| {
                let rect = ring_space(ui);
                widgets::ring(ui, rect.center(), RING / 2.0 - 8.0, RING_WIDTH, &[]);
                let p = palette(ui);
                icons::paint(ui, Icon::Search, rect.center(), 40.0, p.accent_on_soft);
                ui.add_space(20.0);
                beside_ring(ui, |ui| {
                    ui.label(
                        RichText::new(tr("Not scanned yet"))
                            .text_style(crate::ui::theme::title_style()),
                    );
                    widgets::weak(
                        ui,
                        tr("The scan looks at the safe categories only and changes nothing."),
                    );
                    ui.add_space(10.0);
                    scan = widgets::hero_button(ui, !shared.busy, Icon::Search, &tr("Scan"))
                        .on_disabled_hover_text(Shared::busy_hint())
                        .clicked();
                });
            });
        });
        if scan {
            self.start_scan(ui, shared);
        }
        // What a scan looks at, so that the page says before the first
        // click what "safe" covers (Q-01).
        ui.add_space(6.0);
        widgets::card(ui, |ui| {
            ui.label(
                RichText::new(tr("What the scan looks at"))
                    .text_style(crate::ui::theme::title_style()),
            );
            ui.add_space(4.0);
            ui.columns(3, |columns| {
                let kinds = [
                    (
                        "D-01",
                        tr("Temporary files"),
                        tr("Older files that programs left in your temporary folder."),
                    ),
                    (
                        "D-03",
                        tr("Archived error reports"),
                        tr("Older error reports that Windows keeps in its archive."),
                    ),
                    (
                        "B-20",
                        tr("Browser caches"),
                        tr("Copies of web content that a browser loads again when it needs them."),
                    ),
                ];
                for (column, (rule, name, what)) in columns.iter_mut().zip(kinds) {
                    let (icon, tint) = category_look(rule);
                    column.horizontal_top(|ui| {
                        widgets::icon_tile(ui, icon, widgets::ROW_TILE, tint);
                        ui.add_space(2.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(name);
                            ui.add(
                                eframe::egui::Label::new(
                                    RichText::new(what)
                                        .text_style(eframe::egui::TextStyle::Button)
                                        .color(palette(ui).ink_weak),
                                )
                                .wrap(),
                            );
                        });
                    });
                }
            });
        });
    }

    fn scan_ui(&mut self, ui: &mut Ui, shared: &mut Shared, scan: &QuickScan) {
        let total = ticked_size(scan, &self.ticked);
        let indices = ticked_indices(scan, &self.ticked);
        let items: u64 = indices
            .iter()
            .filter_map(|index| scan.groups.get(*index))
            .map(|group| group.items)
            .sum();
        // Something is ticked and holds at least one item.
        let anything = !indices.is_empty() && items > 0;
        // The scan itself found nothing (as opposed to: nothing is ticked).
        let found_nothing = scan.groups.iter().all(|group| group.items == 0);
        // The ring: one arc per ticked group, in the group's tint.
        let parts: Vec<(f32, eframe::egui::Color32)> = indices
            .iter()
            .filter_map(|index| scan.groups.get(*index))
            .map(|group| {
                let (ink, _) = widgets::tint_colours(ui, category_look(&group.rule).1);
                (group.size as f32, ink)
            })
            .collect();
        let mut clean = false;
        let mut again = false;
        widgets::hero_card(ui, |ui| {
            ui.horizontal(|ui| {
                let rect = ring_space(ui);
                // The ring closes once when a scan arrives (not while
                // Windows' animation effects are off).
                let grown = widgets::settle(ui, ("quick-ring", self.shown), 0.5).max(0.02);
                let mut arcs = parts.clone();
                if grown < 1.0 {
                    let all: f32 = parts.iter().map(|(share, _)| *share).sum();
                    arcs.push((all * (1.0 - grown) / grown, eframe::egui::Color32::TRANSPARENT));
                }
                widgets::ring(ui, rect.center(), RING / 2.0 - 8.0, RING_WIDTH, &arcs);
                let p = palette(ui);
                if anything {
                    ring_text(
                        ui,
                        rect,
                        RichText::new(size(total))
                            .size(p.figure)
                            .family(crate::ui::theme::semibold())
                            .color(p.accent_ink),
                        &trn(items, "{n} item", "{n} items"),
                    );
                } else {
                    // Nothing found is a good result, not an empty page.
                    let ink = if found_nothing { p.good } else { p.ink_weak };
                    icons::paint(ui, Icon::CircleCheck, rect.center(), 40.0, ink);
                }
                ui.add_space(20.0);
                beside_ring(ui, |ui| {
                    let title = if anything {
                        tr("Can be freed")
                    } else {
                        tr("Nothing to clean")
                    };
                    ui.label(RichText::new(title).text_style(crate::ui::theme::title_style()));
                    if !anything && found_nothing {
                        widgets::weak(ui, tr("The scan found nothing in the safe categories."));
                    } else {
                        widgets::weak(
                            ui,
                            tr(
                                "Removes everything that is ticked. Deletion is permanent; the files are not moved to the recycle bin.",
                            ),
                        );
                    }
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if anything {
                            let label = trf("Clean now — {size}", &[("size", &size(total))]);
                            clean = widgets::hero_button(ui, !shared.busy, Icon::Brush, &label)
                                .on_disabled_hover_text(Shared::busy_hint())
                                .clicked();
                        }
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if !scan.groups.is_empty() {
                                    let (icon, label) = if self.review {
                                        (Icon::List, tr("Hide details"))
                                    } else {
                                        (Icon::ListChecks, tr("Review details"))
                                    };
                                    if widgets::button_with(ui, true, icon, &label).clicked() {
                                        self.review = !self.review;
                                    }
                                }
                                again = widgets::button_with(
                                    ui,
                                    !shared.busy,
                                    Icon::Refresh,
                                    &tr("Scan again"),
                                )
                                .clicked();
                            });
                        });
                    });
                });
            });
        });
        if clean {
            self.start_clean(ui, shared);
        } else if again {
            self.start_scan(ui, shared);
        }
        if scan.groups.is_empty() {
            return;
        }
        ui.add_space(6.0);
        let largest = scan
            .groups
            .iter()
            .filter(|group| group.cleanable)
            .map(|group| group.size)
            .max()
            .unwrap_or(0);
        widgets::card(ui, |ui| {
            for (index, group) in scan.groups.iter().enumerate() {
                if index > 0 {
                    widgets::thin_line(ui);
                }
                self.group_row(ui, shared, scan, index, group, largest);
            }
        });
        let needs_administrator = CategoryStatus::NeedsAdministrator.note();
        if scan
            .groups
            .iter()
            .any(|group| group.note.is_some() && group.note.as_deref() == needs_administrator)
        {
            super::administrator_note(ui);
        }
    }

    fn group_row(
        &mut self,
        ui: &mut Ui,
        shared: &Shared,
        scan: &QuickScan,
        index: usize,
        group: &crate::engine::quick::QuickGroup,
        largest: u64,
    ) {
        let p = palette(ui);
        let title = shared.show(&texts::quick_title(&group.title));
        let (icon, tint) = category_look(&group.rule);
        let tint = if group.cleanable { tint } else { Tint::Quiet };
        ui.horizontal(|ui| {
            ui.set_min_height(widgets::ROW_TILE + 6.0);
            let mut titled = false;
            if self.review && group.cleanable {
                if let Some(ticked) = self.ticked.get_mut(index) {
                    ui.add(widgets::Check::with_tile(
                        ticked,
                        icon,
                        tint,
                        title.as_str(),
                    ));
                    titled = true;
                }
            } else if self.review {
                widgets::check_room(ui);
            }
            if !titled {
                widgets::icon_tile(ui, icon, widgets::ROW_TILE, tint);
                ui.add_space(2.0);
                let name = if group.cleanable {
                    RichText::new(title.as_str())
                } else {
                    // G-07, Q-03: greyed out, no check box, not in the total.
                    RichText::new(title.as_str()).color(p.ink_weak)
                };
                match &group.note {
                    None => {
                        ui.label(name);
                    }
                    Some(note) => {
                        // Why the line is not cleaned, in full, under its title.
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(name);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                icons::show(ui, Icon::CircleMinus, 13.0, p.warn);
                                ui.add(
                                    eframe::egui::Label::new(
                                        RichText::new(shared.show(&texts::quick_note(note)))
                                            .text_style(eframe::egui::TextStyle::Button)
                                            .color(p.warn),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    }
                }
            }
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    if self.review && group.cleanable && group.items > 0 {
                        let open = self.expanded.contains(&index);
                        if files_button(ui, open, &title).clicked() {
                            if open {
                                self.expanded.remove(&index);
                            } else {
                                self.expanded.insert(index);
                            }
                        }
                    } else if self.review {
                        widgets::icon_button_room(ui);
                    }
                    if group.note.is_none() {
                        widgets::cell_right(ui, 74.0, |ui| {
                            ui.label(
                                RichText::new(size(group.size))
                                    .family(crate::ui::theme::semibold()),
                            );
                        });
                        widgets::cell_right(ui, 92.0, |ui| {
                            widgets::weak(ui, trn(group.items, "{n} item", "{n} items"));
                        });
                        let share = if largest > 0 {
                            group.size as f32 / largest as f32
                        } else {
                            0.0
                        };
                        let (ink, _) = widgets::tint_colours(ui, tint);
                        widgets::share_bar(ui, 120.0, share, ink);
                    }
                },
            );
        });
        if self.review && self.expanded.contains(&index) {
            ui.indent(("quick-files", index), |ui| {
                file_list(ui, ("quick-file-list", index), &scan.items(index), shared);
            });
        }
    }

    fn report_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some((report, automatic)) = &self.report else {
            return;
        };
        let mut again = false;
        let mut close = false;
        widgets::hero_card(ui, |ui| {
            ui.horizontal(|ui| {
                let rect = ring_space(ui);
                let p = palette(ui);
                let done = report.bytes_freed > 0 || report.removed > 0;
                let colour = if done { p.good } else { p.ink_weak };
                widgets::ring(ui, rect.center(), RING / 2.0 - 8.0, RING_WIDTH, &[(1.0, colour)]);
                let mark = if report.cancelled {
                    Icon::CircleMinus
                } else if done {
                    Icon::Check
                } else {
                    Icon::CircleCheck
                };
                if done {
                    ui.painter().circle_filled(
                        rect.center(),
                        RING / 2.0 - 8.0 - RING_WIDTH / 2.0 - 7.0,
                        p.good_soft,
                    );
                }
                icons::paint(ui, mark, rect.center(), 56.0, colour);
                ui.add_space(20.0);
                beside_ring(ui, |ui| {
                    let title = if *automatic {
                        tr("Result of the automatic clean-up")
                    } else {
                        tr("Result")
                    };
                    ui.label(RichText::new(title).text_style(crate::ui::theme::title_style()));
                    // The figure counts up to its value once; the buttons
                    // work from the first frame.
                    let counted = widgets::settle(ui, ("quick-freed", self.shown), 0.6);
                    let freed_shown = if counted < 1.0 {
                        (report.bytes_freed as f64 * f64::from(counted)) as u64
                    } else {
                        report.bytes_freed
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Freed:")).color(p.ink_weak));
                        ui.label(
                            RichText::new(size(freed_shown))
                                .size(p.figure)
                                .family(crate::ui::theme::semibold())
                                .color(p.accent_ink),
                        );
                        ui.add_space(14.0);
                        ui.label(RichText::new(tr("Items removed:")).color(p.ink_weak));
                        ui.label(
                            RichText::new(count(report.removed))
                                .family(crate::ui::theme::semibold()),
                        );
                        ui.add_space(14.0);
                        ui.label(RichText::new(tr("Items skipped:")).color(p.ink_weak));
                        ui.label(
                            RichText::new(count(report.skipped))
                                .family(crate::ui::theme::semibold()),
                        );
                    });
                    if report.cancelled {
                        widgets::weak(
                            ui,
                            tr(
                                "The run was cancelled. What had been removed by then stays removed.",
                            ),
                        );
                    }
                    if report.groups.is_empty() {
                        widgets::weak(ui, tr("Nothing was cleaned."));
                    }
                    ui.add_space(10.0);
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
            });
        });
        let mut toggled = None;
        if !report.groups.is_empty() {
            ui.add_space(6.0);
            widgets::card(ui, |ui| {
                for (index, group) in report.groups.iter().enumerate() {
                    if index > 0 {
                        widgets::thin_line(ui);
                    }
                    let title = shared.show(&texts::quick_title(&group.title));
                    let (icon, tint) = category_look(&group.rule);
                    let results = group
                        .disk
                        .as_ref()
                        .map(|disk| disk.report.results.as_slice())
                        .or_else(|| {
                            group
                                .browser
                                .as_ref()
                                .and_then(|row| row.details.as_ref())
                                .map(|report| report.results.as_slice())
                        });
                    let row = ResultRow {
                        icon,
                        tint,
                        title: &title,
                        freed: group.bytes_freed,
                        removed: group.removed,
                        skipped: group.skipped,
                        note: group
                            .note
                            .as_ref()
                            .map(|note| shared.show(&texts::quick_note(note))),
                        results,
                        open: self.expanded.contains(&index),
                    };
                    if result_row(ui, shared, ("quick", index), &row) {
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
            self.report = None;
        }
    }
}

/// The side of the square the ring of the page stands in.
const RING: f32 = 148.0;
/// The width of the ring's line.
const RING_WIDTH: f32 = 12.0;

/// Takes the square of the ring from the layout.
fn ring_space(ui: &mut Ui) -> Rect {
    ui.allocate_exact_size(Vec2::splat(RING), eframe::egui::Sense::hover())
        .0
}

/// What stands to the right of the ring, centred on the ring's height. Its
/// own height is only known after it is drawn, so the height of the frame
/// before places it.
fn beside_ring(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with("beside-ring");
    let last: Option<f32> = ui.data(|data| data.get_temp(id));
    ui.vertical(|ui| {
        ui.add_space(((RING - last.unwrap_or(RING)) / 2.0).max(0.0));
        let top = ui.cursor().top();
        add(ui);
        let height = ui.min_rect().bottom() - top;
        if last.is_none_or(|last| (last - height).abs() > 0.5) {
            ui.data_mut(|data| data.insert_temp(id, height));
            ui.ctx().request_repaint();
        }
    });
}

/// Two centred lines in the middle of the ring: the figure and what it
/// counts. They are labels, so a screen reader reads them.
fn ring_text(ui: &mut Ui, ring: Rect, figure: RichText, below: &str) {
    let weak = palette(ui).ink_weak;
    let room = Rect::from_center_size(ring.center(), Vec2::new(RING - 40.0, 46.0));
    let mut inner = ui.new_child(
        eframe::egui::UiBuilder::new()
            .max_rect(room)
            .layout(Layout::top_down(Align::Center)),
    );
    inner.spacing_mut().item_spacing.y = 0.0;
    inner.label(figure);
    inner.label(RichText::new(below).small().color(weak));
}

/// What stands under the page's main matter in every state: the last
/// clean-up and the sum so far, both from the statistics, and the ways to
/// the two pages that clean more than the safe categories.
fn overview(ui: &mut Ui, shared: &mut Shared) {
    ui.add_space(10.0);
    let summary = shared.stats.summary(Utc::now());
    let last = shared.stats.runs.last();
    ui.columns(3, |columns| {
        if let [first, second, third] = columns {
            widgets::card(first, |ui| {
                ui.set_min_height(TILE);
                match last.and_then(|run| {
                    DateTime::parse_from_rfc3339(&run.time_utc)
                        .ok()
                        .map(|time| (time.with_timezone(&Utc), run.bytes_freed))
                }) {
                    Some((time, freed)) => widgets::key_figure(
                        ui,
                        Icon::CalendarClock,
                        Tint::Accent,
                        &tr("Last clean-up"),
                        &i18n::date_time(time),
                        &trf("{size} freed", &[("size", &size(freed))]),
                    ),
                    None => widgets::key_figure(
                        ui,
                        Icon::CalendarClock,
                        Tint::Quiet,
                        &tr("Last clean-up"),
                        &tr("None yet"),
                        "",
                    ),
                }
            });
            widgets::card(second, |ui| {
                ui.set_min_height(TILE);
                widgets::key_figure(
                    ui,
                    Icon::ChartColumn,
                    Tint::Accent,
                    &tr("Freed so far"),
                    &size(summary.all_time.bytes_freed),
                    &trn(summary.all_time.runs, "in {n} clean-up", "in {n} clean-ups"),
                );
            });
            widgets::card(third, |ui| {
                ui.set_min_height(TILE);
                ui.spacing_mut().item_spacing.y = 0.0;
                for page in [Page::Disk, Page::Browsers] {
                    let label = trf("Open “{page}”", &[("page", &page.title())]);
                    if widgets::link_row(ui, page.icon(), &label).clicked() {
                        shared.navigate = Some(page);
                    }
                }
            });
        }
    });
}

/// The least height of the tiles under the page's main matter.
const TILE: f32 = 60.0;
