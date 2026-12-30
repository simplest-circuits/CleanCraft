//! Statistics (section 10): totals, space freed per month, a table per
//! feature and "Reset statistics".

use chrono::Utc;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Ui, Vec2};

use super::page_scroll;
use crate::engine::stats::{MonthBar, RunKind, StatsSummary};
use crate::ui::i18n::{count, size, tr, trf};
use crate::ui::icons::Icon;
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};

/// The statistics page.
#[derive(Default)]
pub struct StatisticsPage {
    confirm_reset: bool,
}

/// The name of a kind of run.
pub fn kind_title(kind: RunKind) -> String {
    match kind {
        RunKind::Quick => tr("Quick clean"),
        RunKind::Disk => tr("Disk clean-up"),
        RunKind::Browser => tr("Browser clean-up"),
        RunKind::Registry => tr("Broken registry entries"),
        RunKind::Shortcuts => tr("Broken shortcuts"),
        RunKind::Worktrees => tr("Old worktrees"),
        RunKind::Shredder => tr("Data shredder"),
        RunKind::Automatic => tr("Automatic clean-up"),
    }
}

const KINDS: [RunKind; 8] = [
    RunKind::Quick,
    RunKind::Automatic,
    RunKind::Disk,
    RunKind::Browser,
    RunKind::Registry,
    RunKind::Shortcuts,
    RunKind::Worktrees,
    RunKind::Shredder,
];

/// The label under a month bar: month and two-digit year in numbers, which
/// read the same in every language.
pub fn month_label(bar: &MonthBar) -> String {
    format!("{:02}/{:02}", bar.month, bar.year.rem_euclid(100))
}

/// The height of each bar as a share of the tallest one.
pub fn bar_shares(months: &[MonthBar]) -> Vec<f32> {
    let max = months.iter().map(|m| m.bytes_freed).max().unwrap_or(0);
    months
        .iter()
        .map(|m| {
            if max == 0 {
                0.0
            } else {
                (m.bytes_freed as f64 / max as f64) as f32
            }
        })
        .collect()
}

/// The symbol and the tint of a kind of run: the symbol of its page, and a
/// tint of its own for the bar and the table.
pub fn kind_look(kind: RunKind) -> (Icon, Tint) {
    match kind {
        RunKind::Quick => (Icon::Brush, Tint::Series(3)),
        RunKind::Automatic => (Icon::Timer, Tint::Series(2)),
        RunKind::Disk => (Icon::HardDrive, Tint::Series(5)),
        RunKind::Browser => (Icon::Globe, Tint::Series(4)),
        RunKind::Registry => (Icon::FolderTree, Tint::Series(7)),
        RunKind::Shortcuts => (Icon::Unlink, Tint::Series(6)),
        RunKind::Worktrees => (Icon::Files, Tint::Series(0)),
        RunKind::Shredder => (Icon::Shredder, Tint::Series(1)),
    }
}

/// The key figures at the top of the page, four tiles in a row.
fn key_figures(ui: &mut Ui, summary: &StatsSummary) {
    let all = &summary.all_time;
    let recent = &summary.last_30_days;
    ui.columns(4, |columns| {
        let tiles: [(Icon, String, String, String); 4] = [
            (
                Icon::ChartColumn,
                tr("All time"),
                size(all.bytes_freed),
                tr("space freed"),
            ),
            (
                Icon::Calendar,
                tr("Last 30 days"),
                size(recent.bytes_freed),
                tr("space freed"),
            ),
            (
                Icon::Trash,
                tr("Items removed"),
                count(all.items_removed),
                trf("{n} skipped", &[("n", &count(all.items_skipped))]),
            ),
            (
                Icon::ListChecks,
                tr("Runs"),
                count(all.runs),
                trf("{n} in the last 30 days", &[("n", &count(recent.runs))]),
            ),
        ];
        for (column, (icon, label, value, below)) in columns.iter_mut().zip(tiles) {
            widgets::card(column, |ui| {
                ui.set_min_height(56.0);
                widgets::key_figure(ui, icon, Tint::Accent, &label, &value, &below);
            });
        }
    });
}

impl StatisticsPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm_reset = false;
    }

    /// Opens the confirmation of "Reset statistics".
    pub fn ask_to_reset(&mut self) {
        self.confirm_reset = true;
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let summary = shared.stats.summary(Utc::now());
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::Statistics.icon(),
                &tr("Statistics"),
                &tr(
                    "What CleanCraft has cleaned on this PC. Only numbers are kept: no file names, paths, site names or registry data.",
                ),
            );
            key_figures(ui, &summary);
            widgets::section_with(
                ui,
                Icon::ChartColumn,
                &tr("Space freed per month, last 12 months"),
            );
            widgets::card(ui, |ui| chart(ui, &summary.months));
            widgets::section_with(ui, Icon::LayoutGrid, &tr("By feature"));
            widgets::card(ui, |ui| feature_table(ui, &summary));
            ui.add_space(8.0);
            let enabled = shared.stats.is_writable() && summary.all_time.runs > 0 && !shared.busy;
            if widgets::danger_button(ui, enabled, &tr("Reset statistics…")).clicked() {
                self.ask_to_reset();
            }
        });
        if self.confirm_reset {
            let choice = widgets::dialog(
                ui.ctx(),
                "stats-reset",
                &tr("Reset statistics?"),
                |ui| {
                    ui.label(tr(
                        "All recorded numbers are deleted. Settings and undo backups are not touched.",
                    ));
                    widgets::note_text(ui, Tone::Danger, &tr("This cannot be undone."));
                },
                |ui| widgets::confirm_buttons(ui, &tr("Reset statistics"), true, true),
            );
            match choice {
                DialogChoice::Open => {}
                DialogChoice::Dismissed => self.confirm_reset = false,
                DialogChoice::Confirmed => {
                    self.confirm_reset = false;
                    shared.stats.reset();
                    if let Err(error) = shared.stats.save(&shared.system.data) {
                        shared.notices.push(Notice::warn(texts::error_text(&error)));
                    }
                }
            }
        }
    }
}

/// The bar chart: one bar per month, its value above and the month below.
fn chart(ui: &mut Ui, months: &[MonthBar]) {
    let p = palette(ui);
    if months.iter().all(|m| m.bytes_freed == 0) {
        widgets::empty_state(
            ui,
            Icon::ChartColumn,
            &tr("Nothing was cleaned in the last 12 months."),
        );
        return;
    }
    let shares = bar_shares(months);
    let height = 200.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let top = rect.top() + 22.0;
    let base = rect.bottom() - 20.0;
    let slot = rect.width() / months.len().max(1) as f32;
    let painter = ui.painter().clone();
    // Quiet lines at a quarter, a half, three quarters and the whole of
    // the tallest month, then the base line.
    for step in 1..=4 {
        let y = base - (base - top) * step as f32 / 4.0;
        painter.hline(rect.x_range(), y, egui::Stroke::new(1.0, p.divider));
    }
    painter.hline(rect.x_range(), base, egui::Stroke::new(1.0, p.border));
    // The bars rise once when the page is first shown (not while Windows'
    // animation effects are off).
    let risen = widgets::settle(ui, "statistics-chart", 0.5);
    let last = months.len().saturating_sub(1);
    for (index, (bar, share)) in months.iter().zip(&shares).enumerate() {
        let centre = rect.left() + slot * (index as f32 + 0.5);
        let width = (slot * 0.56).clamp(10.0, 46.0);
        let bar_height = if bar.bytes_freed == 0 {
            0.0
        } else {
            ((base - top) * share * risen).max(2.0)
        };
        let bar_rect = Rect::from_min_max(
            egui::pos2(centre - width / 2.0, base - bar_height),
            egui::pos2(centre + width / 2.0, base),
        );
        // The running month in the full accent, the months before it a
        // little quieter; the label under the bar says which is which.
        let fill = if index == last {
            p.chart
        } else {
            p.chart_quiet
        };
        let corners = egui::CornerRadius {
            nw: 4,
            ne: 4,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(bar_rect, corners, fill);
        painter.text(
            egui::pos2(centre, base + 4.0),
            Align2::CENTER_TOP,
            month_label(bar),
            FontId::proportional(12.0),
            p.ink_weak,
        );
        if bar.bytes_freed > 0 {
            painter.text(
                egui::pos2(centre, bar_rect.top() - 3.0),
                Align2::CENTER_BOTTOM,
                size(bar.bytes_freed),
                FontId::proportional(11.5),
                p.ink,
            );
        }
        // The same numbers for the pointer and for screen readers.
        let slot_rect = Rect::from_min_max(
            egui::pos2(centre - slot / 2.0, rect.top()),
            egui::pos2(centre + slot / 2.0, rect.bottom()),
        );
        ui.interact(
            slot_rect,
            ui.scope_id().with(("month", index)),
            Sense::hover(),
        )
        .on_hover_text(trf(
            "{month}: {size}",
            &[
                ("month", &month_label(bar)),
                ("size", &size(bar.bytes_freed)),
            ],
        ));
    }
}

fn feature_table(ui: &mut Ui, summary: &StatsSummary) {
    // Where the freed space came from, as one bar; each part has the tint
    // of its row's tile and says its name under the pointer.
    let freed: Vec<(RunKind, u64)> = KINDS
        .iter()
        .map(|kind| {
            let totals = summary.per_kind.get(kind).copied().unwrap_or_default();
            (*kind, totals.bytes_freed)
        })
        .collect();
    if freed.iter().any(|(_, bytes)| *bytes > 0) {
        let parts: Vec<(f32, egui::Color32)> = freed
            .iter()
            .map(|(kind, bytes)| {
                let (ink, _) = widgets::tint_colours(ui, kind_look(*kind).1);
                (*bytes as f32, ink)
            })
            .collect();
        let width = ui.available_width();
        let drawn = widgets::segment_bar(ui, width, 10.0, &parts);
        for (index, ((kind, bytes), part)) in freed.iter().zip(drawn).enumerate() {
            if let Some(part) = part {
                ui.interact(
                    part.expand2(egui::vec2(0.0, 4.0)),
                    ui.scope_id().with(("feature-part", index)),
                    Sense::hover(),
                )
                .on_hover_text(trf(
                    "{name}: {size}",
                    &[("name", &kind_title(*kind)), ("size", &size(*bytes))],
                ));
            }
        }
        ui.add_space(6.0);
    }
    let widths = widgets::column_widths(
        ui.available_width(),
        &[
            Col::Flex(1.0),
            Col::Fixed(70.0),
            Col::Fixed(170.0),
            Col::Fixed(150.0),
            Col::Fixed(180.0),
        ],
        ui.spacing().item_spacing.x,
    );
    widgets::header_row(
        ui,
        &widths,
        &[
            (&tr("Feature"), false),
            (&tr("Runs"), true),
            (&tr("Space freed"), true),
            (&tr("Items removed"), true),
            (&tr("Items skipped"), true),
        ],
    );
    for kind in KINDS {
        let totals = summary.per_kind.get(&kind).copied().unwrap_or_default();
        let (icon, tint) = kind_look(kind);
        // A feature that never ran keeps a grey tile.
        let tint = if totals.runs == 0 { Tint::Quiet } else { tint };
        ui.horizontal(|ui| {
            widgets::cell(ui, widths[0], |ui| {
                widgets::icon_tile(ui, icon, 22.0, tint);
                ui.label(kind_title(kind));
            });
            widgets::text_cell_right(ui, widths[1], count(totals.runs));
            widgets::text_cell_right(ui, widths[2], size(totals.bytes_freed));
            widgets::text_cell_right(ui, widths[3], count(totals.items_removed));
            widgets::text_cell_right(ui, widths[4], count(totals.items_skipped));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_are_scaled_to_the_tallest_month() {
        let months = vec![
            MonthBar {
                year: 2026,
                month: 1,
                bytes_freed: 50,
            },
            MonthBar {
                year: 2026,
                month: 2,
                bytes_freed: 200,
            },
            MonthBar {
                year: 2026,
                month: 3,
                bytes_freed: 0,
            },
        ];
        assert_eq!(bar_shares(&months), vec![0.25, 1.0, 0.0]);
        assert_eq!(
            bar_shares(&[MonthBar {
                year: 2026,
                month: 3,
                bytes_freed: 0
            }]),
            vec![0.0]
        );
        assert_eq!(month_label(&months[0]), "01/26");
    }
}
