//! Programs (section 7): the list of installed programs and "Uninstall…",
//! which starts the program's own uninstaller after a confirmation.

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{RichText, TextEdit, Ui};

use super::page_scroll;
use crate::engine::programs::{
    self, Program, UninstallError, Uninstaller, list_programs, plan_uninstall,
};
use crate::ui::i18n::{self, engine_text, size, tr, trf, trn};
use crate::ui::icons::{self, Icon};
use crate::ui::shared::{Notice, Shared};
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

/// One line of the table.
#[derive(Debug, Clone)]
pub struct Row {
    /// The entry.
    pub program: Program,
    /// Why "Uninstall…" cannot be used (P-04, P-05), in English.
    pub unavailable: Option<String>,
    /// True if the only reason is that CleanCraft runs with administrator
    /// rights (P-05): the page says that once, not on every row.
    pub locked_by_rights: bool,
}

/// The columns the table can be sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    /// `DisplayName`.
    Name,
    /// `Publisher`.
    Publisher,
    /// `DisplayVersion`.
    Version,
    /// `InstallDate`.
    Installed,
    /// `EstimatedSize`.
    Size,
}

enum Message {
    Listed(Vec<Row>),
    Started(Box<Uninstaller>, Program, Result<(), UninstallError>),
}

/// The programs page.
pub struct ProgramsPage {
    rows: Option<Vec<Row>>,
    search: String,
    sort: SortBy,
    ascending: bool,
    /// Show only the rows whose uninstaller CleanCraft can start.
    startable_only: bool,
    confirm: Option<Program>,
    uninstaller: Option<Box<Uninstaller>>,
    running: Option<String>,
    /// Programs whose uninstaller Windows refused to start without
    /// elevation, with the reason in English. Their rows stay disabled for
    /// the session and say why.
    refused: Vec<(Program, String)>,
    job: Option<Job<Message>>,
}

impl Default for ProgramsPage {
    fn default() -> ProgramsPage {
        ProgramsPage {
            rows: None,
            search: String::new(),
            sort: SortBy::Name,
            ascending: true,
            startable_only: false,
            confirm: None,
            uninstaller: Some(Box::new(Uninstaller::new())),
            running: None,
            refused: Vec::new(),
            job: None,
        }
    }
}

fn text_order(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

/// The rows that match `search` (in name or publisher, any case), sorted.
/// Rows without a value in the sorted column come last in either
/// direction.
pub fn visible_rows<'a>(
    rows: &'a [Row],
    search: &str,
    sort: SortBy,
    ascending: bool,
) -> Vec<&'a Row> {
    let needle = search.trim().to_lowercase();
    let mut shown: Vec<&Row> = rows
        .iter()
        .filter(|row| {
            needle.is_empty()
                || row.program.name.to_lowercase().contains(&needle)
                || row
                    .program
                    .publisher
                    .as_deref()
                    .is_some_and(|publisher| publisher.to_lowercase().contains(&needle))
        })
        .collect();
    fn optional<T>(
        a: Option<T>,
        b: Option<T>,
        ascending: bool,
        order: impl Fn(&T, &T) -> Ordering,
    ) -> Ordering {
        match (a, b) {
            (Some(a), Some(b)) => {
                let o = order(&a, &b);
                if ascending { o } else { o.reverse() }
            }
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
    shown.sort_by(|a, b| {
        let (a, b) = (&a.program, &b.program);
        let by_name = || text_order(&a.name, &b.name);
        let first = match sort {
            SortBy::Name => {
                let o = by_name();
                if ascending { o } else { o.reverse() }
            }
            SortBy::Publisher => optional(
                a.publisher.as_deref(),
                b.publisher.as_deref(),
                ascending,
                |a, b| text_order(a, b),
            ),
            SortBy::Version => optional(
                a.version.as_deref(),
                b.version.as_deref(),
                ascending,
                |a, b| text_order(a, b),
            ),
            SortBy::Installed => optional(a.install_date, b.install_date, ascending, Ord::cmp),
            SortBy::Size => optional(a.size_kb, b.size_kb, ascending, Ord::cmp),
        };
        first.then_with(by_name)
    });
    shown
}

impl ProgramsPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm = None;
    }

    /// True while the list is read or an uninstaller is being started.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Reads the list (reads only).
    pub fn start_listing(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        self.job = Some(Job::start(ui.ctx(), move |_control| {
            let env = system.programs_env();
            let rows = list_programs(&env)
                .into_iter()
                .map(|program| {
                    let refusal = plan_uninstall(&env, &program).err();
                    Row {
                        locked_by_rights: refusal == Some(UninstallError::RunningElevated),
                        unavailable: refusal.map(|error| error.to_string()),
                        program,
                    }
                })
                .collect();
            Message::Listed(rows)
        }));
    }

    /// Opens the confirmation for the first program that can be
    /// uninstalled (used by the page renders).
    pub fn ask_about_first(&mut self) {
        if let Some(rows) = &self.rows {
            self.confirm = visible_rows(rows, "", SortBy::Name, true)
                .into_iter()
                .find(|row| row.unavailable.is_none())
                .map(|row| row.program.clone());
        }
    }

    /// P-05: starts the program's own uninstaller.
    fn start_uninstaller(&mut self, ui: &Ui, shared: &Shared, program: Program) {
        let Some(mut uninstaller) = self.uninstaller.take() else {
            return;
        };
        let system = Arc::clone(&shared.system);
        self.job = Some(Job::start(ui.ctx(), move |_control| {
            let env = system.programs_env();
            let result = uninstaller
                .start(&env, &program, system.launcher())
                .map(|_| ());
            Message::Started(uninstaller, program, result)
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
                Ok(Message::Listed(mut rows)) => {
                    for row in &mut rows {
                        if let Some((_, why)) = self.refused.iter().find(|(p, _)| *p == row.program)
                        {
                            row.unavailable = Some(why.clone());
                            row.locked_by_rights = false;
                        }
                    }
                    self.rows = Some(rows);
                }
                Ok(Message::Started(uninstaller, program, result)) => {
                    self.uninstaller = Some(uninstaller);
                    match result {
                        Ok(()) => self.running = Some(program.name),
                        Err(error) => {
                            let text = error.to_string();
                            shared.notices.push(Notice::warn(trf(
                                "The uninstaller of {name} was not started. {reason}",
                                &[("name", &program.name), ("reason", &engine_text(&text))],
                            )));
                            if error.is_lasting() {
                                // The row says why from now on.
                                for row in self.rows.iter_mut().flatten() {
                                    if row.program == program {
                                        row.unavailable = Some(text.clone());
                                        row.locked_by_rights = false;
                                    }
                                }
                                self.refused.push((program, text));
                            }
                        }
                    }
                }
                Err(()) => {
                    // The uninstaller state went with the worker; start anew.
                    self.uninstaller = Some(Box::new(Uninstaller::new()));
                    shared
                        .notices
                        .push(Notice::warn(tr("The task ended unexpectedly.")));
                }
            }
        }
    }

    /// What only the open page does at the start of its frame: it reads
    /// the list when there is none yet, and again when an uninstaller has
    /// ended. Reading is a task like any other, so it waits while another
    /// one runs, and it is started here only: once, when the page is shown.
    fn follow_up(&mut self, ui: &Ui, shared: &Shared) {
        // P-06: while the uninstaller runs the row says so; when it has
        // ended the list is read again.
        if self.running.is_some()
            && let Some(uninstaller) = &self.uninstaller
        {
            if uninstaller.is_running() {
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            } else if self.job.is_none() && !shared.busy {
                self.running = None;
                self.start_listing(ui, shared);
            }
        }
        if self.rows.is_none() && self.job.is_none() && !shared.busy {
            self.start_listing(ui, shared);
        }
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        self.follow_up(ui, shared);
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::Programs.icon(),
                &tr("Programs"),
                &tr("The programs that are installed on this PC, as Windows lists them."),
            );
            let Some(rows) = self.rows.clone() else {
                ui.horizontal(|ui| {
                    widgets::busy_mark(ui, 18.0);
                    widgets::weak(ui, tr("Reading the list of programs…"));
                });
                return;
            };
            let startable = rows.iter().filter(|row| row.unavailable.is_none()).count();
            if shared.system.elevated {
                // P-05 as the usual state: the reason once, and the way
                // Windows offers for everything else, in words. No link:
                // CleanCraft starts no other program while it runs this
                // way.
                widgets::card(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        widgets::icon_tile(ui, Icon::Shield, 36.0, Tint::Accent);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(
                                RichText::new(tr(
                                    "With administrator rights, only Windows Installer uninstallers are started here",
                                ))
                                .text_style(crate::ui::theme::title_style()),
                            );
                            ui.label(engine_text(&UninstallError::RunningElevated.to_string()));
                            widgets::weak(
                                ui,
                                tr(
                                    "The way there: open the Start menu, choose Settings, then Apps, then Installed apps. Find the program in the list and choose Uninstall there.",
                                ),
                            );
                            ui.label(
                                RichText::new(trn(
                                    startable as u64,
                                    "{n} program of this list can be started here.",
                                    "{n} programs of this list can be started here.",
                                ))
                                .family(crate::ui::theme::semibold()),
                            );
                        });
                    });
                });
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                let label = ui.label(tr("Search:"));
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text(tr("Name or publisher"))
                        .desired_width(240.0),
                )
                .labelled_by(label.id);
                if !self.search.is_empty()
                    && widgets::small_button(ui, true, &tr("Clear")).clicked()
                {
                    self.search.clear();
                }
                ui.add_space(6.0);
                // Rows that can be started are one click away.
                if widgets::choice_button(ui, !self.startable_only, &tr("All programs")).clicked() {
                    self.startable_only = false;
                }
                let only = trf(
                    "Can be started here ({n})",
                    &[("n", &i18n::count(startable as u64))],
                );
                if widgets::choice_button(ui, self.startable_only, &only).clicked() {
                    self.startable_only = true;
                }
                let shown = self.shown_rows(&rows).len();
                widgets::weak(
                    ui,
                    trf(
                        "{shown} of {total} programs",
                        &[
                            ("shown", &i18n::count(shown as u64)),
                            ("total", &i18n::count(rows.len() as u64)),
                        ],
                    ),
                );
            });
            ui.add_space(4.0);
            self.table_ui(ui, shared, &rows);
            ui.add_space(6.0);
            // P-06: what the feature does and does not do.
            widgets::note_text(ui, Tone::Info, &tr(programs::NOTE));
        });
        if self.confirm.is_some() {
            self.confirm_ui(ui, shared);
        }
    }

    fn sort_header(&mut self, ui: &mut Ui, width: f32, label: &str, column: SortBy, right: bool) {
        let p = palette(ui);
        let active = self.sort == column;
        let ascending = self.ascending;
        let text = RichText::new(label)
            .small()
            .family(crate::ui::theme::semibold())
            .color(if active { p.accent_ink } else { p.ink_weak });
        let hover = match (active, ascending) {
            (true, true) => tr("Sorted by this column, ascending. Click to reverse."),
            (true, false) => tr("Sorted by this column, descending. Click to reverse."),
            (false, _) => tr("Sort by this column"),
        };
        let add = |ui: &mut Ui| {
            // Room for the mark of the sorted column.
            if right && active {
                ui.add_space(12.0);
            }
            let response = ui
                .add(eframe::egui::Button::new(text).frame(false))
                .on_hover_text(hover);
            if active {
                // A small triangle: up for ascending, down for descending.
                let rect = response.rect;
                let x = rect.right() + 8.0;
                let (y, half) = (rect.center().y, 3.5);
                let points = if ascending {
                    vec![
                        eframe::egui::pos2(x - half, y + half),
                        eframe::egui::pos2(x + half, y + half),
                        eframe::egui::pos2(x, y - half),
                    ]
                } else {
                    vec![
                        eframe::egui::pos2(x - half, y - half),
                        eframe::egui::pos2(x + half, y - half),
                        eframe::egui::pos2(x, y + half),
                    ]
                };
                ui.painter().add(eframe::egui::Shape::convex_polygon(
                    points,
                    p.accent_ink,
                    eframe::egui::Stroke::NONE,
                ));
            }
            response
        };
        let response = if right {
            widgets::cell_right(ui, width, add)
        } else {
            widgets::cell(ui, width, add)
        };
        if response.clicked() {
            if active {
                self.ascending = !self.ascending;
            } else {
                self.sort = column;
                self.ascending = true;
            }
        }
    }

    /// The rows the table shows: the search, the sort and the choice
    /// between all rows and the ones that can be started.
    fn shown_rows<'a>(&self, rows: &'a [Row]) -> Vec<&'a Row> {
        let mut shown = visible_rows(rows, &self.search, self.sort, self.ascending);
        if self.startable_only {
            shown.retain(|row| row.unavailable.is_none());
        }
        shown
    }

    /// Shows only the rows that can be started (used by the page renders).
    pub fn show_startable_only(&mut self, on: bool) {
        self.startable_only = on;
    }

    fn table_ui(&mut self, ui: &mut Ui, shared: &mut Shared, rows: &[Row]) {
        let shown = self.shown_rows(rows);
        widgets::card(ui, |ui| {
            let p = palette(ui);
            let widths = widgets::column_widths(
                ui.available_width(),
                &[
                    Col::Flex(1.3),
                    Col::Flex(1.0),
                    Col::Fixed(96.0),
                    Col::Fixed(104.0),
                    Col::Fixed(88.0),
                    Col::Fixed(176.0),
                ],
                ui.spacing().item_spacing.x,
            );
            ui.horizontal(|ui| {
                self.sort_header(ui, widths[0], &tr("Name"), SortBy::Name, false);
                self.sort_header(ui, widths[1], &tr("Publisher"), SortBy::Publisher, false);
                self.sort_header(ui, widths[2], &tr("Version"), SortBy::Version, false);
                self.sort_header(ui, widths[3], &tr("Installed on"), SortBy::Installed, false);
                self.sort_header(ui, widths[4], &tr("Size"), SortBy::Size, true);
                widgets::text_cell(ui, widths[5], "");
            });
            widgets::thin_line(ui);
            if shown.is_empty() {
                let text = if rows.is_empty() {
                    tr("Windows lists no installed programs.")
                } else if self.startable_only && self.search.trim().is_empty() {
                    tr("No program of this list can be started here.")
                } else {
                    tr("No program matches the search.")
                };
                widgets::empty_state(ui, Icon::Package, &text);
            }
            for row in shown {
                let program = &row.program;
                let running = self.running.as_deref() == Some(program.name.as_str());
                ui.horizontal(|ui| {
                    widgets::text_cell(
                        ui,
                        widths[0],
                        RichText::new(&program.name).family(crate::ui::theme::semibold()),
                    );
                    widgets::text_cell(
                        ui,
                        widths[1],
                        program.publisher.clone().unwrap_or_default(),
                    );
                    widgets::text_cell(ui, widths[2], program.version.clone().unwrap_or_default());
                    let date = program
                        .install_date
                        .map(i18n::calendar_date)
                        .unwrap_or_default();
                    widgets::text_cell(ui, widths[3], date);
                    let bytes = program
                        .size_kb
                        .map(|kb| size(kb.saturating_mul(1024)))
                        .unwrap_or_default();
                    widgets::text_cell_right(ui, widths[4], bytes);
                    widgets::cell_right(ui, widths[5], |ui| {
                        if running {
                            ui.label(RichText::new(tr("uninstaller running")).color(p.accent_ink));
                            widgets::busy_mark(ui, 14.0);
                            return;
                        }
                        let free = self.running.is_none() && self.job.is_none() && !shared.busy;
                        let enabled = row.unavailable.is_none() && free;
                        // One button per row: its accessible name says
                        // which program it uninstalls.
                        let named = match &program.version {
                            Some(version) if !version.is_empty() => {
                                format!("{} {version}", program.name)
                            }
                            _ => program.name.clone(),
                        };
                        let response = widgets::small_button(ui, enabled, &tr("Uninstall…"))
                            .accessible_name(trf("Uninstall {name}…", &[("name", &named)]));
                        let response = match &row.unavailable {
                            Some(why) => response.on_disabled_hover_text(engine_text(why)),
                            None if !free => response
                                .on_disabled_hover_text(tr("Another uninstaller is still running")),
                            None => response,
                        };
                        if response.clicked() {
                            self.confirm = Some(program.clone());
                        }
                        if row.locked_by_rights {
                            // Why the button is grey, at a glance; the
                            // words are in the note above and under the
                            // pointer.
                            icons::show(ui, Icon::Lock, 14.0, p.ink_weak);
                        }
                    });
                });
                // P-05: an uninstaller that cannot be started says why on
                // the row.
                if let Some(why) = row
                    .unavailable
                    .as_ref()
                    .filter(|_| program.can_uninstall() && !row.locked_by_rights)
                {
                    ui.horizontal_top(|ui| {
                        ui.add_space(14.0);
                        ui.add(
                            eframe::egui::Label::new(
                                RichText::new(engine_text(why)).small().color(p.warn),
                            )
                            .wrap(),
                        );
                    });
                }
            }
        });
    }

    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(program) = self.confirm.clone() else {
            return;
        };
        let demo = shared.system.is_demo();
        let choice = widgets::dialog(
            ui.ctx(),
            "program-confirm",
            &trf(
                "Start the uninstaller of {name}?",
                &[("name", &program.name)],
            ),
            |ui| {
                ui.label(tr(programs::NOTE));
                ui.label(tr(
                    "The uninstaller opens in its own window and asks its own questions. It gets the rights CleanCraft has. If Windows reports that it needs administrator rights, CleanCraft does not start it.",
                ));
                if demo {
                    widgets::note_text(
                        ui,
                        Tone::Info,
                        &tr(
                            "Demo mode: no program is started. The row only shows “uninstaller running” for a few seconds.",
                        ),
                    );
                }
            },
            |ui| widgets::confirm_buttons(ui, &tr("Start uninstaller"), true, false),
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm = None,
            DialogChoice::Confirmed => {
                self.confirm = None;
                self.start_uninstaller(ui, shared, program);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn row(
        name: &str,
        publisher: Option<&str>,
        size_kb: Option<u64>,
        date: Option<(i32, u32, u32)>,
    ) -> Row {
        Row {
            program: Program {
                name: name.to_owned(),
                publisher: publisher.map(str::to_owned),
                version: None,
                install_date: date.and_then(|(y, m, d)| NaiveDate::from_ymd_opt(y, m, d)),
                size_kb,
                uninstall: crate::engine::programs::UninstallMethod::Disabled(String::from("x")),
            },
            unavailable: None,
            locked_by_rights: false,
        }
    }

    fn names(rows: &[&Row]) -> Vec<String> {
        rows.iter().map(|r| r.program.name.clone()).collect()
    }

    #[test]
    fn search_matches_name_and_publisher_in_any_case() {
        let rows = vec![
            row("Example Notes", Some("Invented Works"), None, None),
            row("Sample Viewer", Some("Placeholder Studio"), None, None),
            row("demo tool", None, None, None),
        ];
        assert_eq!(
            names(&visible_rows(&rows, "NOTES", SortBy::Name, true)),
            ["Example Notes"]
        );
        assert_eq!(
            names(&visible_rows(&rows, " placeholder ", SortBy::Name, true)),
            ["Sample Viewer"]
        );
        assert_eq!(visible_rows(&rows, "", SortBy::Name, true).len(), 3);
        assert!(visible_rows(&rows, "nothing", SortBy::Name, true).is_empty());
    }

    #[test]
    fn sorting_ignores_case_and_puts_missing_values_last() {
        let rows = vec![
            row("beta", Some("Zed"), Some(10), Some((2026, 1, 5))),
            row("Alpha", None, None, None),
            row("Gamma", Some("able"), Some(500), Some((2025, 6, 1))),
        ];
        assert_eq!(
            names(&visible_rows(&rows, "", SortBy::Name, true)),
            ["Alpha", "beta", "Gamma"]
        );
        assert_eq!(
            names(&visible_rows(&rows, "", SortBy::Name, false)),
            ["Gamma", "beta", "Alpha"]
        );
        assert_eq!(
            names(&visible_rows(&rows, "", SortBy::Publisher, true)),
            ["Gamma", "beta", "Alpha"]
        );
        assert_eq!(
            names(&visible_rows(&rows, "", SortBy::Publisher, false)),
            ["beta", "Gamma", "Alpha"]
        );
        assert_eq!(
            names(&visible_rows(&rows, "", SortBy::Size, false)),
            ["Gamma", "beta", "Alpha"]
        );
        assert_eq!(
            names(&visible_rows(&rows, "", SortBy::Installed, true)),
            ["Gamma", "beta", "Alpha"]
        );
    }
}
