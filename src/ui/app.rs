//! The window: the bar at the top (the title bar where CleanCraft draws
//! its own frame) with what rule G-04 asks for, the navigation on the left,
//! the banner of the automatic clean-up (A-05) and the page that is open.

use std::sync::Arc;

use chrono::Utc;
use eframe::egui::{
    self, Align, CornerRadius, Frame, Label, Layout, Margin, Rect, RichText, Role, Sense, Ui, Vec2,
    WidgetInfo,
};

use super::i18n::{self, size, tr, trf};
use super::icons::{self, Icon};
use super::pages::{
    about::AboutPage, browsers::BrowsersPage, disk::DiskPage, programs::ProgramsPage,
    quick::QuickPage, registry::RegistryPage, settings::SettingsPage, shortcuts::ShortcutsPage,
    shredder::ShredderPage, statistics::StatisticsPage, undo::UndoPage, worktrees::WorktreesPage,
};
use super::shared::{Notice, Shared};
use super::theme::{self, Theming, palette};
use super::titlebar::{self, Chrome, WindowFrame};
use super::updater::{self, Updater};
use super::widgets::{self, Tone};
use super::worker::Job;
use crate::engine::demo::DEMO_ALIAS;
use crate::engine::quick::{QuickReport, automatic_cleanup};
use crate::engine::settings::SettingsOrigin;
use crate::engine::stats::RunKind;
use crate::engine::system::System;
use crate::engine::undo;

/// Width of the navigation, in points.
const NAVIGATION_WIDTH: f32 = 290.0;
/// Side of the program's mark in the bar.
const BAR_ICON: f32 = 20.0;

/// The pages of the navigation, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    /// Section 2.
    Quick,
    /// Section 3.
    Disk,
    /// Section 4.
    Browsers,
    /// Section 5.
    Registry,
    /// Section 6.
    Shortcuts,
    /// Section 18.
    Worktrees,
    /// Section 7.
    Programs,
    /// Section 8.
    Shredder,
    /// Section 9.
    Undo,
    /// Section 10.
    Statistics,
    /// Section 11.
    Settings,
    /// Version, licences, limits, "Delete all CleanCraft data".
    About,
}

impl Page {
    /// Every page, in navigation order.
    pub const ALL: [Page; 12] = [
        Page::Quick,
        Page::Disk,
        Page::Browsers,
        Page::Registry,
        Page::Shortcuts,
        Page::Worktrees,
        Page::Programs,
        Page::Shredder,
        Page::Undo,
        Page::Statistics,
        Page::Settings,
        Page::About,
    ];

    /// The name in the navigation and at the top of the page.
    pub fn title(self) -> String {
        match self {
            Page::Quick => tr("Quick clean"),
            Page::Disk => tr("Disk clean-up"),
            Page::Browsers => tr("Browser clean-up"),
            Page::Registry => tr("Broken registry entries"),
            Page::Shortcuts => tr("Broken shortcuts"),
            Page::Worktrees => tr("Old worktrees"),
            Page::Programs => tr("Programs"),
            Page::Shredder => tr("Data shredder"),
            Page::Undo => tr("Undo centre"),
            Page::Statistics => tr("Statistics"),
            Page::Settings => tr("Settings"),
            Page::About => tr("About and help"),
        }
    }

    /// The page's symbol, in the navigation and in the head of the page.
    pub fn icon(self) -> Icon {
        match self {
            Page::Quick => Icon::Brush,
            Page::Disk => Icon::HardDrive,
            Page::Browsers => Icon::Globe,
            Page::Registry => Icon::FolderTree,
            Page::Shortcuts => Icon::Unlink,
            Page::Worktrees => Icon::Files,
            Page::Programs => Icon::Package,
            Page::Shredder => Icon::Shredder,
            Page::Undo => Icon::Undo,
            Page::Statistics => Icon::ChartColumn,
            Page::Settings => Icon::Settings,
            Page::About => Icon::Info,
        }
    }

    /// A short name for files (the page renders).
    pub fn file_name(self) -> &'static str {
        match self {
            Page::Quick => "quick-clean",
            Page::Disk => "disk-clean-up",
            Page::Browsers => "browser-clean-up",
            Page::Registry => "registry",
            Page::Shortcuts => "shortcuts",
            Page::Worktrees => "worktrees",
            Page::Programs => "programs",
            Page::Shredder => "shredder",
            Page::Undo => "undo-centre",
            Page::Statistics => "statistics",
            Page::Settings => "settings",
            Page::About => "about-and-help",
        }
    }
}

/// The automatic clean-up of this session (A-03, A-05).
enum Automatic {
    /// Not due, or not looked at yet.
    Idle,
    /// Running in the background.
    Running(Job<QuickReport>),
    /// Finished; the banner shows the result until it is closed.
    Done(QuickReport),
}

/// Something to do at the start of the next frame, with the frame's `Ui`.
type Deferred = Box<dyn FnOnce(&mut App, &Ui)>;

/// The whole interface. `ui` draws one frame; it needs no window of its
/// own, so the same code is drawn into an off-screen picture for the page
/// renders.
pub struct App {
    /// What every page needs.
    pub shared: Shared,
    /// The page that is open.
    pub page: Page,
    /// Section 2.
    pub quick: QuickPage,
    /// Section 3.
    pub disk: DiskPage,
    /// Section 4.
    pub browsers: BrowsersPage,
    /// Section 5.
    pub registry: RegistryPage,
    /// Section 6.
    pub shortcuts: ShortcutsPage,
    /// Section 18.
    pub worktrees: WorktreesPage,
    /// Section 7.
    pub programs: ProgramsPage,
    /// Section 8.
    pub shredder: ShredderPage,
    /// Section 9.
    pub undo: UndoPage,
    /// Section 10.
    pub statistics: StatisticsPage,
    /// Section 11.
    pub settings: SettingsPage,
    /// About and help.
    pub about: AboutPage,
    /// The button "Update" in the bar at the top (section 19).
    pub updater: Updater,
    /// The look: the suite's theme, CleanCraft's theme setting, Windows.
    pub theming: Theming,
    /// The window's frame and the bar at its top.
    pub chrome: Chrome,
    /// The setting "Use system title bar" the frame was last matched to.
    title_bar_setting: bool,
    icon: Option<egui::TextureHandle>,
    automatic: Automatic,
    automatic_checked: bool,
    closing: bool,
    deferred: Vec<Deferred>,
}

impl App {
    /// Builds the interface for `system` (the real PC, or the demo
    /// fixture): reads settings and statistics, applies the retention of
    /// undo backups (U-03), language and theme. The window is taken to
    /// have CleanCraft's own title bar, whatever the settings and the
    /// environment say: for page renders and tests.
    pub fn new(ctx: &egui::Context, system: Arc<System>) -> App {
        App::with_frame(ctx, system, titlebar::own_frame())
    }

    /// [`App::new`] for a window that was opened with `frame`.
    pub fn with_frame(ctx: &egui::Context, system: Arc<System>, frame: WindowFrame) -> App {
        let mut shared = Shared::load(system);
        match &shared.settings.origin {
            SettingsOrigin::UnknownVersion => shared.notices.push(Notice::warn(tr(
                "The settings file was written by another version of CleanCraft. It is left unchanged; this session uses the default settings and does not save changes to them.",
            ))),
            SettingsOrigin::Damaged(_) => shared.notices.push(Notice::warn(tr(
                "The settings file could not be read. This session starts with the default settings.",
            ))),
            SettingsOrigin::File | SettingsOrigin::Defaults => {}
        }
        if !shared.stats.is_writable() {
            shared.notices.push(Notice::warn(tr(
                "The statistics file was written by another version of CleanCraft. It is left unchanged; runs of this session are not recorded.",
            )));
        }
        let deleted = undo::apply_retention(
            &shared.system.data,
            shared.settings.settings.undo_retention_days,
            Utc::now(),
        );
        if deleted > 0 {
            shared.notices.push(Notice::info(i18n::trn(
                deleted,
                "{n} old undo backup was deleted, as chosen in the settings.",
                "{n} old undo backups were deleted, as chosen in the settings.",
            )));
        }
        // Demo mode reads no file of the PC, the suite's theme choice
        // included: it shows the suite's default theme.
        let mut theming = Theming::new(ctx, !shared.system.is_demo());
        theming.update(ctx, shared.settings.settings.theme);
        i18n::set_language(shared.settings.settings.language);
        updater::clean_up(&shared);
        let shredder = ShredderPage::new(&shared);
        App {
            page: Page::Quick,
            quick: QuickPage::default(),
            disk: DiskPage::default(),
            browsers: BrowsersPage::default(),
            registry: RegistryPage::default(),
            shortcuts: ShortcutsPage::default(),
            worktrees: WorktreesPage::default(),
            programs: ProgramsPage::default(),
            shredder,
            undo: UndoPage::default(),
            statistics: StatisticsPage::default(),
            settings: SettingsPage::default(),
            about: AboutPage::default(),
            updater: Updater::default(),
            theming,
            chrome: Chrome::new(ctx, frame),
            title_bar_setting: shared.settings.settings.system_title_bar,
            icon: titlebar::icon_texture(ctx),
            shared,
            automatic: Automatic::Idle,
            automatic_checked: false,
            closing: false,
            deferred: Vec::new(),
        }
    }

    /// Opens a page. The undo centre reads its list again each time it is
    /// opened, because other pages write backups.
    pub fn open(&mut self, page: Page) {
        if page == Page::Undo && self.page != Page::Undo {
            self.undo.refresh();
        }
        self.page = page;
    }

    /// Runs `action` at the start of the next frame. Starting a scan needs
    /// the frame's `Ui`; the page renders and tests use this to drive the
    /// interface without a pointer.
    pub fn defer(&mut self, action: impl FnOnce(&mut App, &Ui) + 'static) {
        self.deferred.push(Box::new(action));
    }

    /// True while any scan or action runs.
    pub fn busy(&self) -> bool {
        matches!(self.automatic, Automatic::Running(_))
            || self.quick.busy()
            || self.disk.busy()
            || self.browsers.busy()
            || self.registry.busy()
            || self.shortcuts.busy()
            || self.worktrees.busy()
            || self.programs.busy()
            || self.shredder.busy()
            || self.undo.busy()
            || self.updater.busy()
    }

    /// True while something is still being read for display that
    /// [`App::busy`] does not count, because it blocks no action. With
    /// `busy`, this tells the tests and the page renders when a frame shows
    /// its final content.
    pub fn reading(&self) -> bool {
        self.browsers.reading_sites()
    }

    /// Asks every running job to stop before its next item.
    pub fn cancel_all(&self) {
        if let Automatic::Running(job) = &self.automatic {
            job.cancel();
        }
        self.quick.cancel();
        self.disk.cancel();
        self.browsers.cancel();
        self.registry.cancel();
        self.shortcuts.cancel();
        self.worktrees.cancel();
        self.shredder.cancel();
        self.undo.cancel();
        self.updater.cancel();
    }

    /// A-03, A-04: once per session, after the window is shown, start the
    /// automatic clean-up if it is turned on and due.
    fn start_automatic_if_due(&mut self, ctx: &egui::Context) {
        if self.automatic_checked {
            return;
        }
        self.automatic_checked = true;
        if !self.shared.settings.settings.automatic_due(Utc::now()) {
            return;
        }
        let system = Arc::clone(&self.shared.system);
        let settings = self.shared.settings.settings.clone();
        self.automatic = Automatic::Running(Job::start(ctx, move |control| {
            let now = Utc::now();
            let disk_env = system.disk_env(&settings, now);
            let browser_env = system.browser_env(&settings, now);
            automatic_cleanup(&disk_env, system.ops(), &browser_env, control)
        }));
    }

    /// Takes the result of every task that has ended, whichever page is
    /// open. This is the one place where results are taken: it runs at the
    /// start of every frame, before the frame decides what is still
    /// running, so a page's task that ends while another page is shown
    /// stops blocking that page at once, and its own page shows the result
    /// when the user returns. A worker asks for a repaint when it ends, so
    /// this frame comes without any input.
    ///
    /// Taking a result changes what the page holds and writes the run to
    /// the statistics; it starts nothing and opens nothing. What a page
    /// starts on its own (reading a list again) it starts when it is
    /// drawn. The pages listed here are the ones [`App::busy`] counts.
    fn collect_finished(&mut self) {
        self.poll_automatic();
        let shared = &mut self.shared;
        self.quick.collect(shared);
        self.disk.collect(shared);
        self.browsers.collect(shared);
        self.registry.collect(shared);
        self.shortcuts.collect(shared);
        self.worktrees.collect(shared);
        self.programs.collect(shared);
        self.shredder.collect(shared);
        self.undo.collect(shared);
        if self.updater.collect(shared) {
            // Windows Installer waits for the program file.
            self.closing = true;
        }
    }

    fn poll_automatic(&mut self) {
        let Automatic::Running(job) = &mut self.automatic else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        match result {
            Ok(report) => {
                let now = Utc::now();
                // A-04: the time is stored when a run finishes, also when
                // it removed nothing.
                self.shared.settings.settings.record_automatic_run(now);
                self.shared.save_settings();
                let record = report.record(now, RunKind::Automatic);
                self.shared.record_run(record, &report.failed_items());
                self.automatic = Automatic::Done(report);
            }
            Err(()) => {
                self.shared.notices.push(Notice::warn(tr(
                    "The automatic clean-up ended unexpectedly.",
                )));
                self.automatic = Automatic::Idle;
            }
        }
    }

    /// Draws one frame into `ui` (the whole window area).
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.theming
            .update(&ctx, self.shared.settings.settings.theme);
        let system_title_bar = self.shared.settings.settings.system_title_bar;
        if system_title_bar != self.title_bar_setting {
            self.title_bar_setting = system_title_bar;
            self.chrome.follow_setting(&ctx, system_title_bar);
        }
        widgets::restore_focus_after_dialog(&ctx);
        for action in std::mem::take(&mut self.deferred) {
            action(self, ui);
        }
        self.start_automatic_if_due(&ctx);
        self.collect_finished();
        self.shared.busy = self.busy();
        self.handle_close(&ctx);

        let p = palette(ui);
        egui::Panel::top("header")
            .resizable(false)
            .exact_size(p.bar_height)
            .frame(Frame::new().fill(p.bar))
            .show(ui, |ui| self.bar(ui));
        egui::Panel::left("navigation")
            .resizable(false)
            .exact_size(NAVIGATION_WIDTH)
            .frame(
                Frame::new()
                    .fill(p.navigation)
                    .inner_margin(Margin::symmetric(8, 12)),
            )
            .show(ui, |ui| self.navigation(ui));
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.background)
                    .inner_margin(Margin::symmetric(22, 16)),
            )
            .show(ui, |ui| {
                let top = ui.cursor().top();
                self.banners(ui);
                if ui.cursor().top() > top {
                    // Room between the last message and the page's head.
                    ui.add_space(8.0);
                }
                self.page_body(ui);
            });
        self.chrome.window_edge(&ctx);

        if let Some(page) = self.shared.navigate.take() {
            self.open(page);
        }
        if let Some((report, automatic)) = self.shared.show_quick_report.take() {
            self.quick.show_report(report, automatic);
            self.open(Page::Quick);
        }
        if std::mem::take(&mut self.shared.open_keep_dialog) {
            self.browsers.open_keep_dialog(ui, &self.shared);
        }
        if std::mem::take(&mut self.shared.data_deleted) {
            self.undo.refresh();
        }
        if self.shared.appearance_changed {
            self.shared.appearance_changed = false;
            i18n::set_language(self.shared.settings.settings.language);
        }
    }

    /// Closing the window while something runs: the job is asked to stop
    /// and the window closes when it has (a file is never left half done).
    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.shared.busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
            self.cancel_all();
        }
        if self.closing && !self.shared.busy {
            self.closing = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn navigation(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        for page in Page::ALL {
            if page == Page::About {
                // The help entry comes last, under a line.
                continue;
            }
            self.navigation_entry(ui, page);
        }
        ui.add_space(6.0);
        widgets::thin_line(ui);
        ui.add_space(6.0);
        self.navigation_entry(ui, Page::About);
    }

    /// One entry of the navigation: a tile as wide as the list. The open
    /// page's tile is filled and carries a mark in the accent colour.
    fn navigation_entry(&mut self, ui: &mut Ui, page: Page) {
        let p = palette(ui);
        let selected = self.page == page;
        let title = page.title();
        let size = Vec2::new(ui.available_width(), p.row_height + 4.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &title));
        if ui.is_rect_visible(rect) {
            let radius = CornerRadius::same(p.radius_control);
            let over = response.hovered();
            let down = response.is_pointer_button_down_on();
            let (fill, ink) = if selected {
                (p.accent_soft, p.accent_on_soft)
            } else if down {
                (p.pressed, p.on_hover)
            } else if over {
                (p.hover, p.on_hover)
            } else {
                (egui::Color32::TRANSPARENT, p.ink)
            };
            let painter = ui.painter();
            painter.rect_filled(rect, radius, fill);
            if selected {
                let mark = Rect::from_min_max(
                    egui::pos2(rect.left() + 4.0, rect.top() + 8.0),
                    egui::pos2(rect.left() + 7.0, rect.bottom() - 8.0),
                );
                painter.rect_filled(mark, 1.5, p.accent_mark);
            }
            let family = if selected {
                theme::semibold()
            } else {
                egui::FontFamily::Proportional
            };
            let mark = if selected {
                p.accent_on_soft
            } else {
                p.ink_weak
            };
            let centre = egui::pos2(rect.left() + 26.0, rect.center().y);
            icons::paint(ui, page.icon(), centre, 18.0, mark);
            let galley = painter.layout_no_wrap(title, egui::FontId::new(p.body, family), ink);
            let at = egui::pos2(rect.left() + 46.0, rect.center().y - galley.size().y / 2.0);
            painter.galley(at, galley, ink);
            if response.has_focus() {
                widgets::focus_ring(ui, rect.shrink(3.0), radius);
            }
        }
        if response.clicked() {
            self.open(page);
        }
    }

    /// The bar at the top: the program's mark and name at the left; at the
    /// right what rule G-04 wants always visible, the account whose data is
    /// cleaned and whether the program runs with administrator rights.
    /// CleanCraft never elevates itself, so there is no button here: the
    /// hover text of the badge says how the user can start it with other
    /// rights. Where CleanCraft draws the window's frame, the bar is the
    /// title bar and ends with the window buttons.
    fn bar(&mut self, ui: &mut Ui) {
        let icon = self.icon.clone();
        let update = self.updater.button(&self.shared);
        let mut pressed = false;
        let shared = &self.shared;
        self.chrome.show(ui, |ui| {
            let p = palette(ui);
            let mut holes = Vec::new();
            // The bar moves the window: its texts are not for selecting.
            ui.style_mut().interaction.selectable_labels = false;
            ui.add_space(12.0);
            if let Some(icon) = &icon {
                ui.add(egui::Image::new(icon).fit_to_exact_size(Vec2::splat(BAR_ICON)));
                ui.add_space(2.0);
            }
            ui.add(Label::new(
                RichText::new("CleanCraft")
                    .text_style(theme::title_style())
                    .color(p.ink),
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.0);
                let button = widgets::bar_button(ui, update.enabled, update.icon, &update.text)
                    .on_hover_text(update.hint.as_str())
                    .on_disabled_hover_text(update.hint.as_str());
                holes.push(button.rect);
                pressed = button.clicked();
                ui.add_space(4.0);
                if shared.system.is_demo() {
                    widgets::badge(ui, Tone::Info, &tr("Demo data"));
                }
                // Both states are ordinary ones, so the badge is calm in
                // both; its words say which one it is.
                let rights = if shared.system.elevated {
                    widgets::badge_with(
                        ui,
                        Tone::Neutral,
                        Some(Icon::Shield),
                        &tr("Running with administrator rights"),
                    )
                    .on_hover_text(super::shared::elevated_hint())
                } else {
                    widgets::badge_with(
                        ui,
                        Tone::Neutral,
                        Some(Icon::User),
                        &tr("Running with standard rights"),
                    )
                    .on_hover_text(super::shared::administrator_hint())
                };
                // The badge explains itself under the pointer, so the
                // pointer is its own there and does not move the window.
                holes.push(rights.rect);
                ui.add_space(4.0);
                ui.label(widgets::strong(&shared.system.account));
                widgets::weak(ui, tr("Account:"));
            });
            holes
        });
        if pressed {
            let ctx = ui.ctx().clone();
            self.updater.press(&ctx, &mut self.shared);
        }
    }

    fn banners(&mut self, ui: &mut Ui) {
        if self.shared.system.is_demo() {
            widgets::note_text(
                ui,
                Tone::Info,
                &trf(
                    "Demo mode: everything shown here is invented demo data. Nothing on this PC is read or changed. “{alias}” stands for a temporary folder that is removed when this window closes.",
                    &[("alias", DEMO_ALIAS)],
                ),
            );
        }
        if self.closing {
            widgets::note_text(
                ui,
                Tone::Info,
                &tr("CleanCraft closes as soon as the current item is finished."),
            );
        }
        let mut dismissed = None;
        // In demo mode a message never shows a folder of the real PC.
        let shown: Vec<String> = self
            .shared
            .notices
            .iter()
            .map(|n| self.shared.show(&n.text))
            .collect();
        for (index, notice) in self.shared.notices.iter().enumerate() {
            widgets::note_box(ui, notice.tone, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let text = shown.get(index).map_or("", String::as_str);
                        if widgets::small_button(ui, true, &tr("Close"))
                            .accessible_name(trf("Close message: {text}", &[("text", text)]))
                            .clicked()
                        {
                            dismissed = Some(index);
                        }
                        ui.with_layout(
                            Layout::left_to_right(Align::Min).with_main_wrap(true),
                            |ui| {
                                ui.label(shown.get(index).map_or("", String::as_str));
                            },
                        );
                    });
                });
            });
        }
        if let Some(index) = dismissed {
            self.shared.notices.remove(index);
        }
        self.automatic_banner(ui);
    }

    /// A-05: the banner of the automatic clean-up.
    fn automatic_banner(&mut self, ui: &mut Ui) {
        let mut close = false;
        match &self.automatic {
            Automatic::Idle => {}
            Automatic::Running(job) => {
                widgets::note_box(ui, Tone::Info, |ui| {
                    ui.horizontal(|ui| {
                        widgets::busy_mark(ui, 16.0);
                        ui.label(
                            RichText::new(tr("Automatic clean-up running…"))
                                .family(crate::ui::theme::semibold()),
                        );
                        if let Some(progress) = job.progress() {
                            let shared = &self.shared;
                            widgets::weak(
                                ui,
                                widgets::progress_text(&progress, &|text| shared.show(text)),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if job.cancel_requested() {
                                widgets::weak(ui, tr("Stopping after the current item…"));
                            } else if widgets::small_button(ui, true, &tr("Stop")).clicked() {
                                job.cancel();
                            }
                        });
                    });
                });
            }
            Automatic::Done(report) => {
                widgets::note_box(ui, Tone::Good, |ui| {
                    ui.horizontal(|ui| {
                        // A-05: the result, in the spec's words ("Freed 310 MB").
                        widgets::weak(ui, tr("Automatic clean-up:"));
                        ui.label(
                            RichText::new(trf(
                                "Freed {size}",
                                &[("size", &size(report.bytes_freed))],
                            ))
                            .family(crate::ui::theme::semibold()),
                        );
                        if ui.link(tr("Show details")).clicked() {
                            self.shared.show_quick_report = Some((report.clone(), true));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::small_button(ui, true, &tr("Close"))
                                .accessible_name(tr("Close the result of the automatic clean-up"))
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                });
            }
        }
        if close {
            self.automatic = Automatic::Idle;
        }
    }

    fn page_body(&mut self, ui: &mut Ui) {
        let shared = &mut self.shared;
        match self.page {
            Page::Quick => self.quick.ui(ui, shared),
            Page::Disk => self.disk.ui(ui, shared),
            Page::Browsers => self.browsers.ui(ui, shared),
            Page::Registry => self.registry.ui(ui, shared),
            Page::Shortcuts => self.shortcuts.ui(ui, shared),
            Page::Worktrees => self.worktrees.ui(ui, shared),
            Page::Programs => self.programs.ui(ui, shared),
            Page::Shredder => self.shredder.ui(ui, shared),
            Page::Undo => self.undo.ui(ui, shared),
            Page::Statistics => self.statistics.ui(ui, shared),
            Page::Settings => self.settings.ui(ui, shared),
            Page::About => self.about.ui(ui, shared),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.chrome.attach(frame, ui.ctx());
        App::ui(self, ui);
    }
}
