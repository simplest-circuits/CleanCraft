//! One module per page of the navigation, plus the lists several pages
//! share: the files a scan found and the per-item results of a run (G-20).

pub mod about;
pub mod browsers;
pub mod disk;
pub mod programs;
pub mod quick;
pub mod registry;
pub mod settings;
pub mod shortcuts;
pub mod shredder;
pub mod statistics;
pub mod undo;
pub mod worktrees;

use eframe::egui::{self, RichText, ScrollArea, Ui};

use super::i18n::{self, count, engine_text, size, tr, trf, trn};
use super::icons::Icon;
use super::shared::Shared;
use super::theme::palette;
use super::widgets::{self, Col, Tint, Tone};
use crate::engine::common::{ItemOutcome, utc_from_filetime};
use crate::engine::fsclean::{ItemResult, ScanItem};

/// The symbol and the tint of a clean-up category, by its rule id: things
/// of one kind share both, on every page. The tints are the theme's
/// category colours; the red one is left out, because nothing listed here
/// is an alarm.
pub fn category_look(id: &str) -> (Icon, Tint) {
    match id {
        "D-01" | "D-02" => (Icon::FileClock, Tint::Series(5)),
        "D-03" | "D-04" => (Icon::Bug, Tint::Series(6)),
        "D-05" => (Icon::FileX, Tint::Series(7)),
        "D-06" => (Icon::Memory, Tint::Series(7)),
        "D-07" => (Icon::Scroll, Tint::Series(2)),
        "D-08" | "D-09" => (Icon::Download, Tint::Series(1)),
        "D-10" => (Icon::Image, Tint::Series(7)),
        "D-11" => (Icon::Trash, Tint::Series(4)),
        "D-12" => (Icon::Globe, Tint::Series(3)),
        "D-13" => (Icon::HardDrive, Tint::Series(2)),
        // Neighbours in the list get tints that differ.
        "D-15" => (Icon::Package, Tint::Series(1)),
        "D-16" => (Icon::Package, Tint::Series(5)),
        "D-17" => (Icon::Package, Tint::Series(2)),
        "D-18" => (Icon::Message, Tint::Series(6)),
        id if id.starts_with("B-") => (Icon::Globe, Tint::Series(3)),
        _ => (Icon::Package, Tint::Series(7)),
    }
}

/// How many entries of a file list are shown before "and N more" (OC-20).
pub const LIST_LIMIT: usize = 1000;

thread_local! {
    static SCROLL_REQUEST: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// Scrolls the open page to `offset` points from its top when it is drawn
/// next (used by the page renders to show the lower part of a long page).
pub fn request_scroll(offset: f32) {
    SCROLL_REQUEST.with(|request| request.set(Some(offset)));
}

/// The whole page scrolls as one.
pub fn page_scroll(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let mut area = ScrollArea::vertical()
        .id_salt("page")
        .auto_shrink([false, false]);
    if let Some(offset) = SCROLL_REQUEST.with(std::cell::Cell::take) {
        area = area.vertical_scroll_offset(offset);
    }
    area.show(ui, |ui| {
        // Leave room for the scroll bar next to right-aligned content.
        ui.set_width(ui.available_width() - 6.0);
        add(ui);
        ui.add_space(10.0);
    });
}

/// The files of a scanned row: path, size and last-write date; the first
/// 1,000 entries, then "and N more".
pub fn file_list(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    items: &[&ScanItem],
    shared: &Shared,
) {
    if items.is_empty() {
        widgets::weak(ui, tr("No files."));
        return;
    }
    let shown = items.len().min(LIST_LIMIT);
    let widths = widgets::column_widths(
        ui.available_width() - 14.0,
        &[Col::Flex(1.0), Col::Fixed(92.0), Col::Fixed(110.0)],
        ui.spacing().item_spacing.x,
    );
    widgets::header_row(
        ui,
        &widths,
        &[
            (&tr("Path"), false),
            (&tr("Size"), true),
            (&tr("Last changed"), true),
        ],
    );
    ScrollArea::vertical()
        .id_salt(salt)
        .max_height(232.0)
        .auto_shrink([false, true])
        .show_rows(ui, widgets::row_height(ui), shown, |ui, range| {
            for item in items.iter().skip(range.start).take(range.len()) {
                ui.horizontal(|ui| {
                    let mut path = shared.show_path(&item.path);
                    if item.is_folder {
                        path.push('\\');
                    }
                    widgets::text_cell(
                        ui,
                        widths[0],
                        RichText::new(path).text_style(eframe::egui::TextStyle::Button),
                    );
                    widgets::text_cell_right(ui, widths[1], size(item.size));
                    let changed = utc_from_filetime(item.last_write)
                        .map(i18n::date)
                        .unwrap_or_default();
                    widgets::text_cell_right(ui, widths[2], changed);
                });
            }
        });
    if items.len() > shown {
        widgets::weak(
            ui,
            trn((items.len() - shown) as u64, "and {n} more", "and {n} more"),
        );
    }
}

/// The colour that goes with a result of G-20.
pub fn outcome_tone(outcome: ItemOutcome) -> Tone {
    match outcome {
        ItemOutcome::Removed => Tone::Good,
        ItemOutcome::SkippedInUse
        | ItemOutcome::SkippedAccessDenied
        | ItemOutcome::SkippedChanged => Tone::Warn,
        ItemOutcome::Failed(_) => Tone::Danger,
    }
}

/// A result text in the colour of its tone.
pub fn tone_text(ui: &Ui, tone: Tone, text: String) -> RichText {
    let p = palette(ui);
    RichText::new(text).color(match tone {
        Tone::Good => p.good,
        Tone::Warn => p.warn,
        Tone::Danger => p.danger,
        Tone::Info => p.info,
        Tone::Neutral => p.ink_weak,
    })
}

/// The "details" list of G-20: one line per item with its result.
pub fn item_results(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    results: &[ItemResult],
    shared: &Shared,
) {
    if results.is_empty() {
        widgets::weak(ui, tr("No items."));
        return;
    }
    let shown = results.len().min(LIST_LIMIT);
    let widths = widgets::column_widths(
        ui.available_width() - 14.0,
        &[Col::Flex(1.0), Col::Fixed(92.0), Col::Fixed(210.0)],
        ui.spacing().item_spacing.x,
    );
    widgets::header_row(
        ui,
        &widths,
        &[
            (&tr("Path"), false),
            (&tr("Size"), true),
            (&tr("Result"), false),
        ],
    );
    ScrollArea::vertical()
        .id_salt(salt)
        .max_height(232.0)
        .auto_shrink([false, true])
        .show_rows(ui, widgets::row_height(ui), shown, |ui, range| {
            for result in results.iter().skip(range.start).take(range.len()) {
                ui.horizontal(|ui| {
                    widgets::text_cell(
                        ui,
                        widths[0],
                        RichText::new(shared.show(&result.path))
                            .text_style(eframe::egui::TextStyle::Button),
                    );
                    widgets::text_cell_right(ui, widths[1], size(result.size));
                    let text = engine_text(&result.outcome.to_string());
                    let tone = outcome_tone(result.outcome);
                    widgets::cell(ui, widths[2], |ui| {
                        widgets::status(ui, tone, widgets::outcome_icon(tone), text);
                    });
                });
            }
        });
    if results.len() > shown {
        widgets::weak(
            ui,
            trn(
                (results.len() - shown) as u64,
                "and {n} more",
                "and {n} more",
            ),
        );
    }
}

/// The card of a finished run (G-20): the title "Result", space freed,
/// items removed and items skipped, and under them whatever `add` puts
/// there (the buttons of the result). A run that removed something shows
/// the mark of success; one that removed nothing, or was cancelled, a quiet
/// one.
pub fn run_summary(
    ui: &mut Ui,
    bytes_freed: u64,
    removed: u64,
    skipped: u64,
    cancelled: bool,
    add: impl FnOnce(&mut Ui),
) {
    let (tone, icon) = if cancelled {
        (Tone::Neutral, Icon::CircleMinus)
    } else if removed > 0 || bytes_freed > 0 {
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
            (tr("Freed:"), size(bytes_freed)),
            (tr("Items removed:"), count(removed)),
            (tr("Items skipped:"), count(skipped)),
        ],
        |ui| {
            if cancelled {
                widgets::weak(
                    ui,
                    tr("The run was cancelled. What had been removed by then stays removed."),
                );
            }
            ui.add_space(6.0);
            add(ui);
        },
    );
}

/// One line of a finished run: what was cleaned, its three numbers and the
/// button that opens the per-item list.
pub struct ResultRow<'a> {
    /// The symbol of the line.
    pub icon: Icon,
    /// Its tint.
    pub tint: Tint,
    /// What was cleaned.
    pub title: &'a str,
    /// Bytes freed.
    pub freed: u64,
    /// Items removed.
    pub removed: u64,
    /// Items skipped.
    pub skipped: u64,
    /// Why the line was skipped or cut short, ready for display.
    pub note: Option<String>,
    /// The per-item results, if there are any.
    pub results: Option<&'a [ItemResult]>,
    /// True while the per-item list is open.
    pub open: bool,
}

/// Draws a [`ResultRow`]. Returns true when its "Details" button was
/// pressed.
pub fn result_row(
    ui: &mut Ui,
    shared: &Shared,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    row: &ResultRow<'_>,
) -> bool {
    let mut toggled = false;
    let results = row.results.filter(|results| !results.is_empty());
    let tint = if row.note.is_some() && row.removed == 0 {
        Tint::Quiet
    } else {
        row.tint
    };
    ui.horizontal(|ui| {
        ui.set_min_height(widgets::ROW_TILE + 12.0);
        widgets::icon_tile(ui, row.icon, widgets::ROW_TILE, tint);
        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(row.title);
            widgets::weak(
                ui,
                trf(
                    "freed {size}, removed {removed}, skipped {skipped}",
                    &[
                        ("size", &size(row.freed)),
                        ("removed", &count(row.removed)),
                        ("skipped", &count(row.skipped)),
                    ],
                ),
            );
        });
        if results.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if details_button(ui, row.open, row.title).clicked() {
                    toggled = true;
                }
            });
        }
    });
    if let Some(note) = &row.note {
        widgets::note_text(ui, Tone::Warn, note);
    }
    if let Some(results) = results.filter(|_| row.open) {
        ui.indent(("result-row", salt), |ui| {
            item_results(ui, ("result-row-list", salt), results, shared);
        });
    }
    toggled
}

/// The line under a list that has rows greyed out for want of
/// administrator rights (G-07): what the user can do about them.
pub fn administrator_note(ui: &mut Ui) {
    let colour = palette(ui).ink_weak;
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(super::shared::administrator_hint())
                .text_style(eframe::egui::TextStyle::Button)
                .color(colour),
        )
        .wrap(),
    );
}

/// The message of a job that ended without a result.
pub fn lost_job_text() -> String {
    tr("The task ended unexpectedly. Nothing more was changed. Please scan again.")
}

/// A collapsible "Details" block.
pub fn details<R>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::Response {
    egui::CollapsingHeader::new(RichText::new(title).text_style(eframe::egui::TextStyle::Button))
        .id_salt(salt)
        .show(ui, add)
        .header_response
}

/// The collapsible "Details" block of one line of a result. A page shows
/// one per line, so a screen reader is told whose details these are.
pub fn details_of<R>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    subject: &str,
    add: impl FnOnce(&mut Ui) -> R,
) {
    egui::CollapsingHeader::new(
        RichText::new(tr("Details")).text_style(eframe::egui::TextStyle::Button),
    )
    .id_salt(salt)
    .show(ui, add)
    .header_response
    .accessible_name(trf("Details of {name}", &[("name", subject)]));
}

/// The button that opens or closes the per-item details of one line of a
/// result. Every line has one, so its accessible name carries the line's
/// name.
pub fn details_button(ui: &mut Ui, open: bool, subject: &str) -> egui::Response {
    let label = if open {
        tr("Hide details")
    } else {
        tr("Details")
    };
    widgets::small_button(ui, true, &label)
        .accessible_name(trf("Details of {name}", &[("name", subject)]))
}

/// The button that opens or closes the file list of one row. Every row has
/// one, so its accessible name carries the row's name.
pub fn files_button(ui: &mut Ui, open: bool, subject: &str) -> egui::Response {
    let (icon, label, name) = if open {
        (
            Icon::ChevronDown,
            tr("Hide files"),
            trf("Hide the files of {name}", &[("name", subject)]),
        )
    } else {
        (
            Icon::ChevronRight,
            tr("Show files"),
            trf("Show the files of {name}", &[("name", subject)]),
        )
    };
    widgets::icon_button(ui, true, icon, &name, &label)
}
