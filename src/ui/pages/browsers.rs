//! Browser clean-up (section 4): rows per browser and profile, the keep
//! list for cookies (B-50..B-52) and extra browser folders (B-08).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use chrono::{DateTime, Utc};
use eframe::egui::{Align, Layout, RichText, ScrollArea, TextEdit, Ui};

use super::disk::rating_badge;
use super::{details, item_results, lost_job_text, page_scroll, run_summary, tone_text};
use crate::engine::browser::db::DbOutcome;
use crate::engine::browser::keep::validate_keep_entry;
use crate::engine::browser::{
    self, BrowserRow, BrowserScan, CookieSites, RowKind, RowResult, RowStatus, clean_profile,
    cookie_sites, is_chromium_user_data_folder, scan_browsers,
};
use crate::engine::records;
use crate::engine::undo::NO_UNDO_NOTE;
use crate::ui::i18n::{count, engine_text, size, tr, trf, trn};
use crate::ui::icons::{self, Icon};
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, Col, DialogChoice, Tint, Tone};
use crate::ui::worker::Job;

/// One ticked row: browser index, profile index, row kind.
pub type RowKey = (usize, usize, RowKind);

/// The results of one profile.
pub struct ProfileResult {
    /// "Browser — profile".
    pub title: String,
    /// One result per cleaned row.
    pub rows: Vec<RowResult>,
}

enum Message {
    Scanned(Box<BrowserScan>, DateTime<Utc>),
    Cleaned(Vec<ProfileResult>),
}

/// The "Sites to keep" dialog (B-51).
struct KeepDialog {
    sites: Option<CookieSites>,
    job: Option<Job<CookieSites>>,
    input: String,
    error: Option<String>,
}

/// The browser clean-up page.
#[derive(Default)]
pub struct BrowsersPage {
    scan: Option<Arc<BrowserScan>>,
    scanned_at: Option<DateTime<Utc>>,
    ticked: BTreeSet<RowKey>,
    confirm: bool,
    results: Option<Vec<ProfileResult>>,
    job: Option<Job<Message>>,
    keep: Option<KeepDialog>,
    folder_pick: Option<Receiver<Option<PathBuf>>>,
}

/// True if the row can be ticked: ready, and something to remove.
pub fn selectable(row: &BrowserRow) -> bool {
    row.status == RowStatus::Ready && (row.count > 0 || row.size > 0)
}

/// The ticks after a scan: ready cache rows (rated safe) only.
pub fn initial_ticks(scan: &BrowserScan) -> BTreeSet<RowKey> {
    let mut ticked = BTreeSet::new();
    for (b, browser) in scan.browsers.iter().enumerate() {
        if browser.running.is_some() {
            continue;
        }
        for (p, profile) in browser.profiles.iter().enumerate() {
            for row in &profile.rows {
                if row.preselected() && selectable(row) {
                    ticked.insert((b, p, row.kind));
                }
            }
        }
    }
    ticked
}

/// The ticked rows that still exist in `scan` and can be cleaned, grouped
/// per profile: (browser index, profile index, kinds).
pub fn selection(
    scan: &BrowserScan,
    ticked: &BTreeSet<RowKey>,
) -> Vec<(usize, usize, Vec<RowKind>)> {
    let mut out: Vec<(usize, usize, Vec<RowKind>)> = Vec::new();
    for (b, browser) in scan.browsers.iter().enumerate() {
        if browser.running.is_some() {
            continue;
        }
        for (p, profile) in browser.profiles.iter().enumerate() {
            let kinds: Vec<RowKind> = profile
                .rows
                .iter()
                .filter(|row| selectable(row) && ticked.contains(&(b, p, row.kind)))
                .map(|row| row.kind)
                .collect();
            if !kinds.is_empty() {
                out.push((b, p, kinds));
            }
        }
    }
    out
}

/// Adds a validated entry to the keep list, sorted and without doubles.
/// Returns false if it was there already.
pub fn add_keep_site(list: &mut Vec<String>, host: String) -> bool {
    if list.contains(&host) {
        return false;
    }
    list.push(host);
    list.sort();
    true
}

fn outcome_tone(outcome: &DbOutcome) -> Tone {
    match outcome {
        DbOutcome::Cleaned => Tone::Good,
        DbOutcome::CleanedNotCompacted
        | DbOutcome::SkippedInUse
        | DbOutcome::SkippedUnknownFormat => Tone::Warn,
        DbOutcome::FailedCheck | DbOutcome::Failed(_) => Tone::Danger,
    }
}

/// The symbol and the tint of a kind of browser data, the same in every
/// profile.
fn kind_look(kind: RowKind) -> (Icon, Tint) {
    match kind {
        RowKind::Cache => (Icon::Database, Tint::Series(3)),
        RowKind::Cookies => (Icon::Cookie, Tint::Series(1)),
        RowKind::History => (Icon::Clock, Tint::Series(5)),
        RowKind::Downloads => (Icon::Download, Tint::Series(4)),
    }
}

fn row_amount(row: &BrowserRow) -> String {
    match row.kind {
        RowKind::Cache => format!(
            "{} · {}",
            trn(row.count, "{n} file", "{n} files"),
            size(row.size)
        ),
        RowKind::Cookies => trn(row.count, "{n} cookie", "{n} cookies"),
        RowKind::History | RowKind::Downloads => trn(row.count, "{n} entry", "{n} entries"),
    }
}

impl BrowsersPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm = false;
        self.keep = None;
    }

    /// True while a scan or clean runs.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// True while the dialog "Sites to keep" still reads the sites that
    /// have cookies. That read changes nothing and blocks nothing, so it is
    /// not part of [`BrowsersPage::busy`]; the tests and the page renders
    /// wait for it, so that they see the dialog with its list.
    pub fn reading_sites(&self) -> bool {
        self.keep.as_ref().is_some_and(|keep| keep.job.is_some())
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
            let env = system.browser_env(&settings, now);
            Message::Scanned(Box::new(scan_browsers(&env, control)), now)
        }));
    }

    /// Opens the confirmation of "Clean selected".
    pub fn ask_to_clean(&mut self) {
        self.confirm = true;
    }

    /// Ticks one row (used by the page renders and tests).
    pub fn tick(&mut self, key: RowKey) {
        self.ticked.insert(key);
    }

    /// Opens the "Sites to keep" dialog and reads the sites with cookies.
    pub fn open_keep_dialog(&mut self, ui: &Ui, shared: &Shared) {
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        let job = Job::start(ui.ctx(), move |_control| {
            let env = system.browser_env(&settings, Utc::now());
            cookie_sites(&env)
        });
        self.keep = Some(KeepDialog {
            sites: None,
            job: Some(job),
            input: String::new(),
            error: None,
        });
    }

    /// Cleans the ticked rows. Called when the confirmation was accepted.
    pub fn start_clean(&mut self, ui: &Ui, shared: &Shared) {
        let (Some(scan), Some(scanned_at)) = (self.scan.clone(), self.scanned_at) else {
            return;
        };
        let chosen = selection(&scan, &self.ticked);
        let system = Arc::clone(&shared.system);
        let settings = shared.settings.settings.clone();
        self.job = Some(Job::start(ui.ctx(), move |control| {
            let env = system.browser_env(&settings, scanned_at);
            let mut results = Vec::new();
            for (b, p, kinds) in &chosen {
                if control.cancelled() {
                    break;
                }
                let Some(browser) = scan.browsers.get(*b) else {
                    continue;
                };
                let Some(profile) = browser.profiles.get(*p) else {
                    continue;
                };
                // History and downloads of one profile go in one call
                // (B-24).
                let rows = clean_profile(&env, browser, profile, kinds, control);
                results.push(ProfileResult {
                    title: format!("{} — {}", browser.name, profile.name),
                    rows,
                });
            }
            Message::Cleaned(results)
        }));
    }

    /// What only the open page does at the start of its frame: it takes
    /// the folder the user picked and the sites read for its dialog. Both
    /// belong to a dialog of this page and block nothing elsewhere.
    fn take_answers(&mut self, shared: &mut Shared) {
        if let Some(pick) = &self.folder_pick {
            match pick.try_recv() {
                Ok(Some(folder)) => {
                    self.folder_pick = None;
                    self.add_folder(shared, folder);
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.folder_pick = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(keep) = &mut self.keep
            && let Some(result) = keep.job.as_mut().and_then(Job::poll)
        {
            keep.job = None;
            keep.sites = Some(result.unwrap_or_default());
        }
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
                self.scan = Some(Arc::new(*scan));
                self.scanned_at = Some(at);
            }
            Ok(Message::Cleaned(results)) => {
                let rows: Vec<RowResult> = results
                    .iter()
                    .flat_map(|r| r.rows.iter().cloned())
                    .collect();
                let record = records::browser_record(Utc::now(), &rows);
                shared.record_run(record, &records::failed_in_browser(&rows));
                self.results = Some(results);
                self.scan = None;
            }
            Err(()) => {
                self.scan = None;
                shared.notices.push(Notice::warn(lost_job_text()));
            }
        }
    }

    /// B-08: a folder picked by hand is accepted only if it is a Chromium
    /// user data folder.
    fn add_folder(&mut self, shared: &mut Shared, folder: PathBuf) {
        if !shared.system.accepts_user_path(&folder) {
            shared.notices.push(Notice::warn(tr(
                "Demo mode only accepts folders inside the demo data.",
            )));
            return;
        }
        if !is_chromium_user_data_folder(&folder) {
            shared.notices.push(Notice::warn(tr(
                "This folder was not added: it holds no file “Local State” and no profile folder, so it is not the data folder of a Chromium-based browser.",
            )));
            return;
        }
        let text = folder.to_string_lossy().into_owned();
        let list = &mut shared.settings.settings.extra_browser_folders;
        if !list.iter().any(|known| known.eq_ignore_ascii_case(&text)) {
            list.push(text);
            shared.save_settings();
            // The next scan shows the new browser.
            self.scan = None;
        }
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        self.take_answers(shared);
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::Browsers.icon(),
                &tr("Browser clean-up"),
                &tr(
                    "Removes cache, cookies, browsing history and download history of the browsers found on this PC. Only the cache starts ticked.",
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
            self.actions_ui(ui, shared);
            if let Some(scan) = self.scan.clone() {
                self.scan_ui(ui, shared, &scan);
            }
            self.limits_ui(ui);
            self.folders_ui(ui, shared);
        });
        if self.confirm {
            self.confirm_ui(ui, shared);
        }
        if self.keep.is_some() {
            self.keep_ui(ui, shared);
        }
    }

    fn actions_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let keep_label = trf(
            "Sites to keep… ({n})",
            &[(
                "n",
                &count(shared.settings.settings.keep_sites.len() as u64),
            )],
        );
        let mut keep = false;
        match self.scan.clone() {
            None => {
                if widgets::scan_invitation(
                    ui,
                    Icon::Globe,
                    &tr("Not scanned yet"),
                    &tr("A scan only reads. Nothing is removed before you confirm it."),
                    !shared.busy,
                    &Shared::busy_hint(),
                ) {
                    self.start_scan(ui, shared);
                }
                ui.add_space(6.0);
                keep = widgets::button_with(ui, true, Icon::Cookie, &keep_label).clicked();
            }
            Some(scan) => {
                let chosen = selection(&scan, &self.ticked);
                let mut clean = false;
                let mut again = false;
                widgets::hero_card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        clean = widgets::primary_button_with(
                            ui,
                            !chosen.is_empty() && !shared.busy,
                            Icon::Brush,
                            &tr("Clean selected"),
                        )
                        .clicked();
                        again = widgets::button_with(
                            ui,
                            !shared.busy,
                            Icon::Refresh,
                            &tr("Scan again"),
                        )
                        .clicked();
                        keep = widgets::button_with(ui, true, Icon::Cookie, &keep_label).clicked();
                    });
                });
                if clean {
                    self.ask_to_clean();
                } else if again {
                    self.start_scan(ui, shared);
                }
            }
        }
        if keep {
            self.open_keep_dialog(ui, shared);
        }
    }

    fn scan_ui(&mut self, ui: &mut Ui, shared: &Shared, scan: &BrowserScan) {
        if scan.browsers.is_empty() {
            widgets::empty_state(
                ui,
                Icon::Globe,
                &tr(
                    "No supported browser was found. A Chromium-based browser can be added by its data folder below.",
                ),
            );
            return;
        }
        for (b, browser) in scan.browsers.iter().enumerate() {
            ui.add_space(4.0);
            let browser_name = shared.show(&texts::browser_name(&browser.name));
            widgets::card(ui, |ui| {
                let p = palette(ui);
                ui.horizontal(|ui| {
                    // Every browser gets the same neutral symbol.
                    widgets::icon_tile(ui, Icon::Globe, 32.0, Tint::Accent);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new(browser_name.as_str())
                                .text_style(crate::ui::theme::title_style()),
                        );
                        ui.add(
                            eframe::egui::Label::new(
                                RichText::new(shared.show_path(&browser.folder))
                                    .small()
                                    .color(p.ink_weak),
                            )
                            .truncate(),
                        );
                    });
                });
                ui.add_space(2.0);
                if let Some(note) = browser.running_note() {
                    // B-04: a running browser is not touched.
                    widgets::note_text(ui, Tone::Warn, &shared.show(&texts::running_note(&note)));
                }
                if browser.profiles.is_empty() {
                    widgets::weak(ui, tr("No profile found."));
                }
                for (pi, profile) in browser.profiles.iter().enumerate() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        icons::show(ui, Icon::User, 14.0, p.ink_weak);
                        ui.label(
                            RichText::new(trf("Profile “{name}”", &[("name", &profile.name)]))
                                .color(p.ink_weak)
                                .family(crate::ui::theme::semibold()),
                        );
                    });
                    // Every profile has the same rows, so a check box is
                    // named with its browser and profile.
                    let subject = format!("{browser_name}, {}", profile.name);
                    for row in &profile.rows {
                        self.row_ui(
                            ui,
                            (b, pi, row.kind),
                            row,
                            browser.running.is_some(),
                            &subject,
                        );
                    }
                }
            });
        }
    }

    fn row_ui(&mut self, ui: &mut Ui, key: RowKey, row: &BrowserRow, running: bool, subject: &str) {
        let p = palette(ui);
        let label = tr(row.kind.label());
        let (icon, tint) = kind_look(row.kind);
        ui.horizontal(|ui| {
            ui.set_min_height(widgets::ROW_TILE + 4.0);
            ui.add_space(4.0);
            if selectable(row) && !running {
                let mut on = self.ticked.contains(&key);
                let name = format!("{label} — {subject}");
                if ui
                    .add(widgets::Check::with_tile(&mut on, icon, tint, label))
                    .accessible_name(name)
                    .changed()
                {
                    if on {
                        self.ticked.insert(key);
                    } else {
                        self.ticked.remove(&key);
                    }
                }
            } else {
                widgets::check_room(ui);
                widgets::icon_tile(ui, icon, widgets::ROW_TILE, Tint::Quiet);
                ui.label(RichText::new(label).color(p.ink_weak));
            }
            rating_badge(ui, row.rating);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match row.status {
                    RowStatus::Ready if row.count == 0 && row.size == 0 => {
                        widgets::weak(ui, tr("nothing found"));
                    }
                    RowStatus::Ready => {
                        ui.label(row_amount(row));
                    }
                    RowStatus::BrowserRunning => {
                        widgets::status(
                            ui,
                            Tone::Warn,
                            Icon::CircleMinus,
                            tr("browser is running"),
                        );
                    }
                    RowStatus::InUse => {
                        widgets::status(
                            ui,
                            Tone::Warn,
                            Icon::CircleMinus,
                            tr("in use by another program"),
                        );
                    }
                }
            });
        });
    }

    /// B-02: the limits of browser clean-up, always on the page.
    fn limits_ui(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        widgets::note_box(ui, Tone::Info, |ui| {
            ui.label(
                RichText::new(tr("What browser clean-up does not do"))
                    .family(crate::ui::theme::semibold()),
            );
            let lines: Vec<String> = browser::LIMITS.iter().map(|line| tr(line)).collect();
            widgets::bullets(ui, &lines);
        });
    }

    /// B-08: "Add a browser folder" and the list of added folders.
    fn folders_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        widgets::section_with(ui, Icon::FolderOpen, &tr("Other Chromium-based browsers"));
        widgets::weak(
            ui,
            tr(
                "A browser that is not found by itself can be added by its data folder. The browser shows that folder on its “about” page as the parent of the profile path.",
            ),
        );
        let mut remove = None;
        for (index, folder) in shared
            .settings
            .settings
            .extra_browser_folders
            .iter()
            .enumerate()
        {
            ui.horizontal(|ui| {
                let shown = shared.show(folder);
                if widgets::small_button(ui, !shared.busy, &tr("Remove from list"))
                    .accessible_name(trf("Remove {name} from the list", &[("name", &shown)]))
                    .clicked()
                {
                    remove = Some(index);
                }
                ui.label(shown);
            });
        }
        if let Some(index) = remove {
            shared.settings.settings.extra_browser_folders.remove(index);
            shared.save_settings();
            self.scan = None;
        }
        let demo = shared.system.is_demo();
        let waiting = self.folder_pick.is_some();
        let add = widgets::button(
            ui,
            !demo && !waiting && !shared.busy,
            &tr("Add a browser folder…"),
        );
        let add = if demo {
            add.on_disabled_hover_text(tr(
                "Not available in demo mode: the folder picker of Windows would show this PC.",
            ))
        } else {
            add
        };
        if add.clicked() {
            let (tx, rx) = mpsc::channel();
            let ctx = ui.ctx().clone();
            let title = tr("Choose the data folder of the browser");
            // The Windows dialog blocks its thread, so it gets its own.
            let spawned = std::thread::Builder::new()
                .name(String::from("cleancraft-picker"))
                .spawn(move || {
                    let picked = rfd::FileDialog::new().set_title(title).pick_folder();
                    let _ = tx.send(picked);
                    ctx.request_repaint();
                });
            if spawned.is_ok() {
                self.folder_pick = Some(rx);
            }
        }
    }

    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(scan) = self.scan.clone() else {
            self.confirm = false;
            return;
        };
        let chosen = selection(&scan, &self.ticked);
        let cookies = chosen
            .iter()
            .any(|(_, _, kinds)| kinds.contains(&RowKind::Cookies));
        let keep_count = shared.settings.settings.keep_sites.len() as u64;
        let choice = widgets::dialog(
            ui.ctx(),
            "browser-confirm",
            &tr("Clean the selected browser data?"),
            |ui| {
                for (b, p, kinds) in &chosen {
                    let Some(browser) = scan.browsers.get(*b) else {
                        continue;
                    };
                    let Some(profile) = browser.profiles.get(*p) else {
                        continue;
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} — {}",
                            shared.show(&texts::browser_name(&browser.name)),
                            profile.name
                        ))
                        .family(crate::ui::theme::semibold()),
                    );
                    for row in profile.rows.iter().filter(|row| kinds.contains(&row.kind)) {
                        ui.horizontal(|ui| {
                            ui.label(format!("• {}", tr(row.kind.label())));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(row_amount(row));
                            });
                        });
                    }
                }
                ui.add_space(4.0);
                widgets::note_box(ui, Tone::Danger, |ui| {
                    ui.label(
                        RichText::new(tr(
                            "Deletion is permanent. The data is not moved to the recycle bin.",
                        ))
                        .family(crate::ui::theme::semibold()),
                    );
                    ui.label(tr(NO_UNDO_NOTE));
                });
                if cookies {
                    widgets::note_box(ui, Tone::Warn, |ui| {
                        ui.label(tr(browser::COOKIE_WARNING));
                        ui.label(trn(
                            keep_count,
                            "Your keep list has {n} site.",
                            "Your keep list has {n} sites.",
                        ));
                    });
                }
            },
            |ui| widgets::confirm_buttons(ui, &tr("Delete permanently"), !chosen.is_empty(), true),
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

    /// B-51: two panes, "Sites with cookies" and "Sites to keep", and a
    /// field to type a host.
    fn keep_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        let mut changed = false;
        let choice = widgets::dialog(
            ui.ctx(),
            "keep-sites",
            &tr("Sites to keep"),
            |ui| {
                ui.label(tr(
                    "Cookies of these sites and of their sub-domains are not removed. The list is empty until you add a site.",
                ));
                ui.add_space(4.0);
                ui.columns(2, |columns| {
                    let [left, right] = columns else {
                        return;
                    };
                    left.label(
                        RichText::new(tr("Sites with cookies"))
                            .family(crate::ui::theme::semibold()),
                    );
                    ScrollArea::vertical()
                        .id_salt("keep-found")
                        .max_height(220.0)
                        .auto_shrink([false, false])
                        .show(left, |ui| match &keep.sites {
                            None => {
                                ui.horizontal(|ui| {
                                    widgets::busy_mark(ui, 16.0);
                                    widgets::weak(ui, tr("Reading…"));
                                });
                            }
                            Some(found) => {
                                let open: Vec<_> = found
                                    .sites
                                    .iter()
                                    .filter(|site| {
                                        !shared.settings.settings.keep_sites.contains(&site.host)
                                    })
                                    .collect();
                                if open.is_empty() {
                                    widgets::weak(
                                        ui,
                                        tr("No further sites with cookies were found."),
                                    );
                                }
                                for site in open {
                                    ui.horizontal(|ui| {
                                        if widgets::small_button(ui, true, &tr("Keep"))
                                            .accessible_name(trf(
                                                "Keep {site}",
                                                &[("site", &site.host)],
                                            ))
                                            .clicked()
                                            && add_keep_site(
                                                &mut shared.settings.settings.keep_sites,
                                                site.host.clone(),
                                            )
                                        {
                                            changed = true;
                                        }
                                        ui.label(&site.host);
                                        widgets::weak(
                                            ui,
                                            trn(site.cookies, "{n} cookie", "{n} cookies"),
                                        );
                                    });
                                }
                            }
                        });
                    right.label(
                        RichText::new(tr("Sites to keep")).family(crate::ui::theme::semibold()),
                    );
                    ScrollArea::vertical()
                        .id_salt("keep-list")
                        .max_height(220.0)
                        .auto_shrink([false, false])
                        .show(right, |ui| {
                            if shared.settings.settings.keep_sites.is_empty() {
                                widgets::weak(ui, tr("No site is kept."));
                            }
                            let mut remove = None;
                            for (index, host) in
                                shared.settings.settings.keep_sites.iter().enumerate()
                            {
                                ui.horizontal(|ui| {
                                    if widgets::small_button(ui, true, &tr("Remove"))
                                        .accessible_name(trf(
                                            "Remove {name} from the list",
                                            &[("name", host)],
                                        ))
                                        .clicked()
                                    {
                                        remove = Some(index);
                                    }
                                    ui.label(host);
                                });
                            }
                            if let Some(index) = remove {
                                shared.settings.settings.keep_sites.remove(index);
                                changed = true;
                            }
                        });
                });
                if let Some(found) = &keep.sites
                    && !found.running_browsers.is_empty()
                {
                    let names: Vec<String> = found
                        .running_browsers
                        .iter()
                        .map(|name| texts::browser_name(name))
                        .collect();
                    widgets::note_text(
                        ui,
                        Tone::Warn,
                        &trf(
                            "Not read, because the browser is running: {names}",
                            &[("names", &shared.show(&names.join(", ")))],
                        ),
                    );
                }
                ui.add_space(6.0);
                let field_label = ui.label(tr("Add a site by name:"));
                ui.horizontal(|ui| {
                    let field = ui
                        .add(
                            TextEdit::singleline(&mut keep.input)
                                .hint_text("example.com")
                                .desired_width(260.0),
                        )
                        .labelled_by(field_label.id);
                    let enter =
                        field.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
                    if widgets::button(ui, true, &tr("Add")).clicked() || enter {
                        match validate_keep_entry(&keep.input) {
                            Ok(host) => {
                                if add_keep_site(&mut shared.settings.settings.keep_sites, host) {
                                    changed = true;
                                }
                                keep.input.clear();
                                keep.error = None;
                            }
                            Err(error) => keep.error = Some(engine_text(&error.to_string())),
                        }
                    }
                });
                if let Some(error) = &keep.error {
                    let text = tone_text(ui, Tone::Danger, error.clone());
                    ui.label(text);
                }
            },
            |ui| {
                if widgets::primary_button(ui, true, &tr("Done")).clicked() {
                    DialogChoice::Confirmed
                } else {
                    DialogChoice::Open
                }
            },
        );
        if changed {
            shared.save_settings();
        }
        if choice != DialogChoice::Open {
            self.keep = None;
        }
    }

    fn results_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(results) = &self.results else {
            return;
        };
        let freed: u64 = results
            .iter()
            .flat_map(|r| &r.rows)
            .map(|row| row.bytes_freed)
            .sum();
        let removed: u64 = results
            .iter()
            .flat_map(|r| &r.rows)
            .map(|row| row.removed)
            .sum();
        let skipped: u64 = results
            .iter()
            .flat_map(|r| &r.rows)
            .map(|row| row.skipped)
            .sum();
        let mut again = false;
        let mut close = false;
        run_summary(ui, freed, removed, skipped, false, |ui| {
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
        for (index, profile) in results.iter().enumerate() {
            ui.add_space(4.0);
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::icon_tile(ui, Icon::Globe, widgets::ROW_TILE, Tint::Accent);
                    ui.label(
                        RichText::new(shared.show(&profile.title))
                            .family(crate::ui::theme::semibold()),
                    );
                });
                let widths = widgets::column_widths(
                    ui.available_width(),
                    &[
                        Col::Flex(1.0),
                        Col::Fixed(230.0),
                        Col::Fixed(110.0),
                        Col::Fixed(110.0),
                    ],
                    ui.spacing().item_spacing.x,
                );
                widgets::header_row(
                    ui,
                    &widths,
                    &[
                        (&tr("Data"), false),
                        (&tr("Result"), false),
                        (&tr("Removed"), true),
                        (&tr("Freed"), true),
                    ],
                );
                for row in &profile.rows {
                    ui.horizontal(|ui| {
                        widgets::text_cell(ui, widths[0], tr(row.kind.label()));
                        let text = engine_text(&row.outcome.to_string());
                        let tone = outcome_tone(&row.outcome);
                        widgets::cell(ui, widths[1], |ui| {
                            widgets::status(ui, tone, widgets::outcome_icon(tone), text);
                        });
                        widgets::text_cell_right(ui, widths[2], count(row.removed));
                        widgets::text_cell_right(ui, widths[3], size(row.bytes_freed));
                    });
                }
                for (r, row) in profile.rows.iter().enumerate() {
                    if let Some(report) = row.details.as_ref().filter(|d| !d.results.is_empty()) {
                        let title = tr("Details of the cache files");
                        let name = format!("{title} — {}", shared.show(&profile.title));
                        details(ui, ("browser-result", index, r), &title, |ui| {
                            item_results(
                                ui,
                                ("browser-result-list", index, r),
                                &report.results,
                                shared,
                            );
                        })
                        .accessible_name(name);
                    }
                }
            });
        }
        if again {
            self.start_scan(ui, shared);
        } else if close {
            self.results = None;
        }
    }
}
