//! Data shredder (section 8): a list of files and folders, the method, the
//! honest limits (8.4) and the "Shred" confirmation that needs
//! "I understand".

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use chrono::Utc;
use eframe::egui::{ComboBox, RichText, Ui};

use super::{lost_job_text, page_scroll};
use crate::engine::records;
use crate::engine::shredder::{
    self, Method, ShredItem, ShredOutcome, ShredReport, Warning, inspect, shred,
};
use crate::ui::i18n::{count, engine_text, size, tr, trf, trn};
use crate::ui::icons::{self, Icon};
use crate::ui::shared::{Notice, Shared};
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tone};
use crate::ui::worker::Job;

enum Message {
    Inspected(Vec<ShredItem>),
    Shredded(Method, ShredReport),
}

/// The shredder page.
pub struct ShredderPage {
    paths: Vec<PathBuf>,
    items: Vec<ShredItem>,
    method: Method,
    confirm: bool,
    understood: bool,
    report: Option<ShredReport>,
    job: Option<Job<Message>>,
    pick: Option<Receiver<Option<Vec<PathBuf>>>>,
    inspect_again: bool,
    shredding: bool,
}

/// The items that will be shredded: those without a refusal.
pub fn accepted(items: &[ShredItem]) -> Vec<&ShredItem> {
    items.iter().filter(|item| item.refusal.is_none()).collect()
}

/// Every different warning of the accepted items, for the dialog (M-31).
pub fn warnings_of(items: &[ShredItem]) -> Vec<Warning> {
    let set: BTreeSet<Warning> = accepted(items)
        .iter()
        .flat_map(|item| item.warnings.iter().copied())
        .collect();
    set.into_iter().collect()
}

/// The name of a method in the drop-down. On flash storage the methods
/// with several passes are marked, but stay selectable (M-31).
pub fn method_label(method: Method, flash: bool) -> String {
    let name = tr(method.ui_name());
    if flash && method.not_useful_on_flash() {
        format!("{name} — {}", tr("not useful on this drive"))
    } else {
        name
    }
}

/// Adds paths that are not in the list yet. Returns how many were added.
pub fn add_new_paths(list: &mut Vec<PathBuf>, more: Vec<PathBuf>) -> usize {
    let mut added = 0;
    for path in more {
        let known = list.iter().any(|have| {
            have.to_string_lossy()
                .eq_ignore_ascii_case(&path.to_string_lossy())
        });
        if !known {
            list.push(path);
            added += 1;
        }
    }
    added
}

impl ShredderPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm = false;
    }

    /// The page with the method of the settings preselected (M-10).
    pub fn new(shared: &Shared) -> ShredderPage {
        ShredderPage {
            paths: Vec::new(),
            items: Vec::new(),
            method: Method::from_id(&shared.settings.settings.shredder_method),
            confirm: false,
            understood: false,
            report: None,
            job: None,
            pick: None,
            inspect_again: false,
            shredding: false,
        }
    }

    /// True while files are inspected or shredded.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Asks the running job to stop.
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.cancel();
        }
    }

    /// Adds files or folders to the list. Demo mode accepts only paths
    /// inside the demo data.
    pub fn add_paths(&mut self, shared: &mut Shared, more: Vec<PathBuf>) {
        let (inside, outside): (Vec<PathBuf>, Vec<PathBuf>) = more
            .into_iter()
            .partition(|path| shared.system.accepts_user_path(path));
        if !outside.is_empty() {
            shared.notices.push(Notice::warn(tr(
                "Demo mode only accepts files inside the demo data.",
            )));
        }
        if add_new_paths(&mut self.paths, inside) > 0 {
            self.report = None;
            self.inspect_again = true;
        }
    }

    /// Opens the confirmation of "Shred".
    pub fn ask_to_shred(&mut self) {
        self.confirm = true;
        self.understood = false;
    }

    /// Ticks "I understand" (used by the page renders).
    pub fn set_understood(&mut self, understood: bool) {
        self.understood = understood;
    }

    fn start_inspect(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        let paths = self.paths.clone();
        self.inspect_again = false;
        self.job = Some(Job::start(ui.ctx(), move |_control| {
            let env = system.shred_env();
            Message::Inspected(inspect(&env, &paths))
        }));
    }

    /// Shreds the accepted items. Called when the confirmation was
    /// accepted with "I understand" ticked.
    pub fn start_shred(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        let paths: Vec<PathBuf> = accepted(&self.items)
            .iter()
            .map(|item| item.path.clone())
            .collect();
        let method = self.method;
        // The dialog showed every warning of these items (M-31).
        let warnings_confirmed = true;
        self.shredding = true;
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.shred_env();
            Message::Shredded(
                method,
                shred(&env, &paths, method, warnings_confirmed, control),
            )
        }));
    }

    /// What only the open page does at the start of its frame: it takes
    /// the files the user picked or dropped onto the window, and inspects
    /// what is left in the list after a run. Inspecting is a task like any
    /// other, so it waits while another one runs, and it is started here
    /// only: once, when the page is shown.
    fn follow_up(&mut self, ui: &Ui, shared: &mut Shared) {
        if let Some(pick) = &self.pick {
            match pick.try_recv() {
                Ok(Some(paths)) => {
                    self.pick = None;
                    self.add_paths(shared, paths);
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.pick = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        // Drag and drop onto the window.
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() && self.job.is_none() {
            self.add_paths(shared, dropped);
        }
        if self.inspect_again && self.job.is_none() && !shared.busy {
            self.start_inspect(ui, shared);
        }
    }

    /// Takes the result of the page's task if it has ended. The window
    /// calls this at the start of every frame, whichever page is open
    /// (`App::collect_finished`), and nothing else does: a result is taken
    /// once, and the page shows it the next time it is drawn.
    pub fn collect(&mut self, shared: &mut Shared) {
        if let Some(result) = self.job.as_mut().and_then(Job::poll) {
            self.job = None;
            self.shredding = false;
            match result {
                Ok(Message::Inspected(items)) => self.items = items,
                Ok(Message::Shredded(method, report)) => {
                    let record = records::shredder_record(Utc::now(), method, &report);
                    shared.record_run(record, &records::failed_in_shredder(method, &report));
                    // What is gone leaves the list; what was refused or
                    // failed stays for another look.
                    let gone: BTreeSet<String> = report
                        .results
                        .iter()
                        .filter(|r| r.outcome == ShredOutcome::Shredded)
                        .map(|r| r.path.to_ascii_lowercase())
                        .collect();
                    // A folder has no line of its own in the report: it
                    // is gone when the shredder removed it after its
                    // files (M-26).
                    self.paths.retain(|path| {
                        !gone.contains(&path.to_string_lossy().to_ascii_lowercase())
                            && std::fs::symlink_metadata(path).is_ok()
                    });
                    self.items.clear();
                    self.inspect_again = !self.paths.is_empty();
                    self.report = Some(report);
                }
                Err(()) => {
                    self.inspect_again = !self.paths.is_empty();
                    shared.notices.push(Notice::warn(lost_job_text()));
                }
            }
        }
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        self.follow_up(ui, shared);
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::Shredder.icon(),
                &tr("Data shredder"),
                &tr(
                    "Overwrites the files you choose and then deletes them, so that ordinary undelete tools cannot bring them back from a hard disk.",
                ),
            );
            if let Some(job) = self.job.as_ref().filter(|_| self.shredding) {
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
            }
            self.list_ui(ui, shared);
            self.limits_ui(ui, shared);
        });
        if self.confirm {
            self.confirm_ui(ui, shared);
        }
    }

    fn pick(&mut self, ui: &Ui, folders: bool) {
        let (tx, rx) = mpsc::channel();
        let ctx = ui.ctx().clone();
        let title = if folders {
            tr("Choose folders to shred")
        } else {
            tr("Choose files to shred")
        };
        // The Windows dialog blocks its thread, so it gets its own.
        let spawned = std::thread::Builder::new()
            .name(String::from("cleancraft-picker"))
            .spawn(move || {
                let dialog = rfd::FileDialog::new().set_title(title);
                let picked = if folders {
                    dialog.pick_folders()
                } else {
                    dialog.pick_files()
                };
                let _ = tx.send(picked);
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.pick = Some(rx);
        }
    }

    fn list_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let demo = shared.system.is_demo();
        let idle = self.job.is_none() && self.pick.is_none();
        // With administrator rights Windows does not hand over what is
        // dragged from an Explorer window that has standard rights, so the
        // page does not invite to drag then: the buttons lead.
        let elevated = shared.system.elevated;
        ui.horizontal_wrapped(|ui| {
            if demo {
                if widgets::primary_button_with(ui, idle, Icon::Files, &tr("Add the demo files"))
                    .clicked()
                {
                    let samples = shared.system.demo_shredder_samples();
                    self.add_paths(shared, samples);
                }
            } else {
                if widgets::primary_button_with(ui, idle, Icon::File, &tr("Add files…")).clicked()
                {
                    self.pick(ui, false);
                }
                if widgets::button_with(ui, idle, Icon::Folder, &tr("Add folder…")).clicked() {
                    self.pick(ui, true);
                }
            }
            if widgets::button_with(
                ui,
                idle && !self.paths.is_empty(),
                Icon::X,
                &tr("Clear list"),
            )
            .clicked()
            {
                self.paths.clear();
                self.items.clear();
            }
            if !elevated {
                widgets::weak(
                    ui,
                    tr("You can also drop files and folders onto this window."),
                );
            }
        });
        ui.add_space(4.0);
        if self.paths.is_empty() {
            widgets::card(ui, |ui| {
                widgets::empty_state(ui, Icon::Files, &tr("No file is on the list."));
                if elevated {
                    ui.vertical_centered(|ui| {
                        widgets::weak(
                            ui,
                            tr(
                                "Add files or a folder with the buttons above. Dragging them here from Explorer does not work while CleanCraft runs with administrator rights: Windows does not pass them on to such a window.",
                            ),
                        );
                    });
                    ui.add_space(8.0);
                }
            });
            return;
        }
        if self.items.is_empty() {
            ui.horizontal(|ui| {
                widgets::busy_mark(ui, 18.0);
                widgets::weak(ui, tr("Looking at the files…"));
            });
            return;
        }
        let mut remove = None;
        widgets::card(ui, |ui| {
            let p = palette(ui);
            let widths = widgets::column_widths(
                ui.available_width(),
                &[Col::Flex(1.0), Col::Fixed(110.0), Col::Fixed(110.0)],
                ui.spacing().item_spacing.x,
            );
            widgets::header_row(
                ui,
                &widths,
                &[(&tr("Path"), false), (&tr("Size"), true), ("", false)],
            );
            for (index, item) in self.items.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut path = shared.show_path(&item.path);
                    if item.is_folder {
                        path = format!("{path}\\ ({})", trn(item.files, "{n} file", "{n} files"));
                    }
                    let ink = if item.refusal.is_some() {
                        p.ink_weak
                    } else {
                        p.ink
                    };
                    let name = trf(
                        "Remove {name} from the list",
                        &[("name", &shared.show_path(&item.path))],
                    );
                    widgets::text_cell(
                        ui,
                        widths[0],
                        RichText::new(path)
                            .text_style(eframe::egui::TextStyle::Button)
                            .color(ink),
                    );
                    widgets::text_cell_right(ui, widths[1], size(item.size));
                    widgets::cell_right(ui, widths[2], |ui| {
                        if widgets::small_button(ui, idle, &tr("Remove"))
                            .accessible_name(name)
                            .clicked()
                        {
                            remove = Some(index);
                        }
                    });
                });
                // The warnings of 8.3 for this item, in full, under its row.
                let note = match item.refusal {
                    Some(refusal) => Some((
                        Tone::Danger,
                        Icon::Ban,
                        trf(
                            "will not be shredded: {reason}",
                            &[("reason", &tr(refusal.reason()))],
                        ),
                    )),
                    None if item.warnings.is_empty() => None,
                    None => Some((
                        Tone::Warn,
                        Icon::TriangleAlert,
                        item.warnings
                            .iter()
                            .map(|w| tr(w.text()))
                            .collect::<Vec<_>>()
                            .join(" "),
                    )),
                };
                if let Some((tone, icon, text)) = note {
                    let ink = match tone {
                        Tone::Danger => p.danger,
                        _ => p.warn,
                    };
                    ui.horizontal_top(|ui| {
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.x = 4.0;
                        icons::show(ui, icon, 13.0, ink);
                        ui.add(
                            eframe::egui::Label::new(RichText::new(text).small().color(ink)).wrap(),
                        );
                    });
                    ui.add_space(2.0);
                }
            }
        });
        if let Some(index) = remove
            && let Some(item) = self.items.get(index)
        {
            let gone = item.path.clone();
            self.paths.retain(|path| *path != gone);
            self.items.remove(index);
        }
        let ready_files: u64 = accepted(&self.items).iter().map(|item| item.files).sum();
        let nothing_ready = accepted(&self.items).is_empty();
        let flash = warnings_of(&self.items).contains(&Warning::Flash);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(tr("Method:"));
            let before = self.method;
            ComboBox::from_id_salt("shred-method")
                .selected_text(method_label(self.method, flash))
                .width(360.0)
                .show_ui(ui, |ui| {
                    for method in Method::ALL {
                        ui.selectable_value(&mut self.method, method, method_label(method, flash));
                    }
                })
                .response
                .labelled_by(label.id);
            if self.method != before {
                // The choice is remembered (settings table, section 11).
                shared.settings.settings.shredder_method = self.method.id().to_owned();
                shared.save_settings();
            }
            let label = trf("Shred… ({n})", &[("n", &count(ready_files))]);
            if widgets::danger_button(ui, !nothing_ready && idle && !shared.busy, &label).clicked()
            {
                self.ask_to_shred();
            }
        });
        if let Some(note) = self.method.note() {
            widgets::weak(ui, tr(note));
        }
    }

    /// Section 8: the permanent information box, which summarises 8.4 in
    /// three sentences. The limits in full are in "About and help".
    fn limits_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        ui.add_space(8.0);
        widgets::note_box(ui, Tone::Info, |ui| {
            ui.label(
                RichText::new(tr("What the shredder can and cannot do"))
                    .family(crate::ui::theme::semibold()),
            );
            let lines: Vec<String> = shredder::LIMITS_SUMMARY
                .iter()
                .map(|line| tr(line))
                .collect();
            widgets::bullets(ui, &lines);
            if ui.link(tr("Read all limits in “About and help”")).clicked() {
                shared.navigate = Some(crate::ui::app::Page::About);
            }
        });
    }

    /// The "Shred" dialog: number of files, total size, method, every
    /// warning, the sentence of M-32, and "I understand".
    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let ready = accepted(&self.items);
        let files: u64 = ready.iter().map(|item| item.files).sum();
        let bytes: u64 = ready.iter().map(|item| item.size).sum();
        let warnings = warnings_of(&self.items);
        let flash = warnings.contains(&Warning::Flash);
        let method = self.method;
        let understood = &mut self.understood;
        let ok = *understood && !ready.is_empty();
        let choice = widgets::dialog(
            ui.ctx(),
            "shred-confirm",
            &tr("Shred these files?"),
            |ui| {
                widgets::fact(ui, &tr("Files:"), &count(files));
                widgets::fact(ui, &tr("Total size:"), &size(bytes));
                widgets::fact(ui, &tr("Method:"), &method_label(method, flash));
                for warning in &warnings {
                    widgets::note_text(ui, Tone::Warn, &tr(warning.text()));
                }
                widgets::note_box(ui, Tone::Danger, |ui| {
                    ui.label(
                        RichText::new(tr(shredder::CONFIRM_TEXT))
                            .family(crate::ui::theme::semibold()),
                    );
                });
                ui.add_space(4.0);
                ui.add(widgets::Check::new(understood, tr("I understand")));
            },
            |ui| widgets::confirm_buttons(ui, &tr("Shred"), ok, true),
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm = false,
            DialogChoice::Confirmed => {
                self.confirm = false;
                self.report = None;
                self.start_shred(ui, shared);
                // The list is rebuilt from what is left after the run.
                self.items.clear();
            }
        }
    }

    fn report_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(report) = &self.report else {
            return;
        };
        let mut close = false;
        let (tone, icon) = if report.cancelled {
            (Tone::Neutral, Icon::CircleMinus)
        } else if report.shredded > 0 {
            (Tone::Good, Icon::Check)
        } else {
            (Tone::Neutral, Icon::CircleMinus)
        };
        widgets::result_card(
            ui,
            tone,
            icon,
            &tr("Result"),
            &[
                (tr("Shredded:"), count(report.shredded)),
                (tr("Overwritten:"), size(report.bytes)),
                (tr("Not shredded:"), count(report.not_shredded)),
            ],
            |ui| {
                if report.cancelled {
                    widgets::weak(
                        ui,
                        tr("The run was cancelled. What had been shredded by then is gone."),
                    );
                }
                ui.add_space(6.0);
                close = widgets::button(ui, true, &tr("Close result")).clicked();
            },
        );
        ui.add_space(4.0);
        widgets::card(ui, |ui| {
            let widths = widgets::column_widths(
                ui.available_width(),
                &[Col::Flex(2.0), Col::Fixed(96.0), Col::Flex(1.0)],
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
            for result in &report.results {
                ui.horizontal(|ui| {
                    widgets::text_cell(
                        ui,
                        widths[0],
                        RichText::new(shared.show(&result.path))
                            .text_style(eframe::egui::TextStyle::Button),
                    );
                    widgets::text_cell_right(ui, widths[1], size(result.bytes));
                    let tone = match result.outcome {
                        ShredOutcome::Shredded => Tone::Good,
                        ShredOutcome::Refused(_) => Tone::Warn,
                        ShredOutcome::Failed(_) => Tone::Danger,
                    };
                    let mut text = engine_text(&result.outcome.to_string());
                    if let Some(used) = result.method_used {
                        text = format!(
                            "{text} — {}",
                            trf("method used: {method}", &[("method", &tr(used.ui_name()))])
                        );
                    }
                    widgets::cell(ui, widths[2], |ui| {
                        widgets::status(ui, tone, widgets::outcome_icon(tone), text);
                    });
                });
            }
        });
        if close {
            self.report = None;
        }
        ui.add_space(6.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::shredder::Refusal;

    fn item(name: &str, refusal: Option<Refusal>, warnings: Vec<Warning>) -> ShredItem {
        ShredItem {
            path: PathBuf::from(name),
            is_folder: false,
            size: 10,
            files: 1,
            refusal,
            warnings,
        }
    }

    #[test]
    fn refused_items_are_left_out_and_their_warnings_do_not_count() {
        let items = vec![
            item("a", None, vec![Warning::Flash]),
            item("b", Some(Refusal::Protected), vec![Warning::CopyOnWrite]),
            item("c", None, vec![Warning::Flash, Warning::SpecialStorage]),
        ];
        assert_eq!(accepted(&items).len(), 2);
        assert_eq!(
            warnings_of(&items),
            vec![Warning::SpecialStorage, Warning::Flash]
        );
    }

    #[test]
    fn methods_with_several_passes_are_marked_on_flash_storage() {
        crate::ui::i18n::set_language(crate::engine::settings::Language::En);
        assert_eq!(
            method_label(Method::OnePassZeros, true),
            "One pass, zeros (default)"
        );
        assert_eq!(
            method_label(Method::Gutmann35, true),
            "35 passes, Gutmann 1996 pattern table — not useful on this drive"
        );
        assert_eq!(
            method_label(Method::Gutmann35, false),
            "35 passes, Gutmann 1996 pattern table"
        );
    }

    #[test]
    fn a_path_is_listed_once_whatever_its_case() {
        let mut list = vec![PathBuf::from(r"X:\Example\a.txt")];
        let added = add_new_paths(
            &mut list,
            vec![
                PathBuf::from(r"x:\example\A.TXT"),
                PathBuf::from(r"X:\Example\b.txt"),
            ],
        );
        assert_eq!(added, 1);
        assert_eq!(list.len(), 2);
    }
}
