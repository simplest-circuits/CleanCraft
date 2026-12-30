//! Draws every page of the interface off-screen and writes PNG files.
//!
//! ```text
//! cargo run --example render_pages -- <folder> [en|de] [light|dark] [primary|all|standard-rights] [standard|high]
//! ```
//!
//! The pictures come from the same interface code as the window, run in
//! demo mode: a fixture of invented data is created in the temporary
//! folder and removed at the end. No window is opened and the screen is
//! not captured; the frames are rendered by wgpu into a texture.
//!
//! `primary` writes one picture per page (the set in `store/shots`); `all`
//! adds dialogs, results and the lower parts of long pages. Both show the
//! interface as it is when CleanCraft was started with administrator
//! rights, the usual state of the installed version (the demo only says so
//! to the interface; nothing runs elevated). `standard-rights` writes a few
//! pictures of what differs with standard rights. `high` draws the
//! high-contrast variant of the theme, as Windows' contrast themes select
//! it. Nothing moves in the pictures: every figure and bar is drawn settled.
//!
//! With `primary`, each picture is also written as `<name>.jpg` in the form
//! ArtCraft's catalogue takes: 1200 x 750 pixels, no metadata, under
//! 150 KB where the picture allows it. The JPEG is the same frame drawn at
//! that pixel size, not a scaled copy of the PNG.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use cleancraft::engine::browser::RowKind;
use cleancraft::engine::demo::DemoFixture;
use cleancraft::engine::settings::{Language, Theme};
use cleancraft::engine::system::System;
use cleancraft::ui::app::{App, Page};
use cleancraft::ui::i18n;
use cleancraft::ui::pages::request_scroll;
use cleancraft::ui::run::WINDOW_SIZE;
use craft_theme::Contrast;
use eframe::egui;
use egui_kittest::Harness;
use image::codecs::jpeg::JpegEncoder;

/// Pixel width of a catalogue picture; the height follows the window.
const STORE_WIDTH: f32 = 1200.0;
/// The size a catalogue picture should stay under, in bytes.
const STORE_BYTES: usize = 150_000;

struct Renderer<'a> {
    harness: Harness<'a, App>,
    folder: PathBuf,
    all: bool,
    jpeg: bool,
    written: Vec<String>,
}

/// `picture` as a JPEG file without metadata: the best quality that keeps
/// it under [`STORE_BYTES`], and never below a quality of 70.
fn jpeg_bytes(picture: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(picture.clone()).to_rgb8();
    let mut quality = 92_u8;
    loop {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(&rgb)
            .map_err(|e| e.to_string())?;
        if bytes.len() <= STORE_BYTES || quality <= 70 {
            return Ok(bytes);
        }
        quality -= 2;
    }
}

impl Renderer<'_> {
    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    /// Runs frames until no scan or action is running any more.
    fn settle(&mut self) -> Result<(), String> {
        let started = Instant::now();
        loop {
            // The first frames start what was deferred.
            self.harness.run_steps(3);
            while self.harness.state().busy() || self.harness.state().reading() {
                if started.elapsed() > Duration::from_secs(120) {
                    return Err(String::from("a task did not finish within two minutes"));
                }
                std::thread::sleep(Duration::from_millis(20));
                self.harness.step();
            }
            // Let the result lay itself out. A result can start a read of
            // its own (the undo centre lists its backups again after a
            // restore): then the frame is not final yet, and a page must
            // not be left while its task runs, because only the page that
            // is shown collects its task.
            self.harness.run_steps(4);
            if !(self.harness.state().busy() || self.harness.state().reading()) {
                return Ok(());
            }
        }
    }

    fn open(&mut self, page: Page) -> Result<(), String> {
        self.app().open(page);
        self.settle()
    }

    fn act(&mut self, action: impl FnOnce(&mut App, &egui::Ui) + 'static) -> Result<(), String> {
        self.app().defer(action);
        self.settle()
    }

    fn write(&mut self, name: &str) -> Result<(), String> {
        self.harness.run_steps(2);
        let image = self.harness.render()?;
        let file = self.folder.join(format!("{name}.png"));
        image
            .save(&file)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        self.written.push(format!("{name}.png"));
        if self.jpeg {
            // The same frame, drawn at the catalogue's pixel size: the same
            // 1280 x 800 points on 1200 x 750 pixels. egui keeps the pixel
            // size of the screen in the frame in which the scale changes, so
            // the size in points is set again one frame later.
            let points = egui::vec2(WINDOW_SIZE[0], WINDOW_SIZE[1]);
            self.harness
                .set_pixels_per_point(STORE_WIDTH / WINDOW_SIZE[0]);
            self.harness.step();
            self.harness.set_size(points);
            self.harness.run_steps(3);
            let small = self.harness.render()?;
            if small.width() != 1200 || small.height() != 750 {
                return Err(format!(
                    "{name}.jpg would be {} x {} px, not 1200 x 750",
                    small.width(),
                    small.height()
                ));
            }
            self.harness.set_pixels_per_point(1.0);
            self.harness.step();
            self.harness.set_size(points);
            self.harness.run_steps(3);
            let file = self.folder.join(format!("{name}.jpg"));
            std::fs::write(&file, jpeg_bytes(&small)?)
                .map_err(|e| format!("{}: {e}", file.display()))?;
            self.written.push(format!("{name}.jpg"));
        }
        Ok(())
    }

    /// One picture per page.
    fn primary(&mut self, page: Page) -> Result<(), String> {
        self.write(page.file_name())
    }

    /// A further picture, only written for `all`.
    fn extra(&mut self, name: &str) -> Result<(), String> {
        if self.all { self.write(name) } else { Ok(()) }
    }

    /// The lower part of the open page.
    fn extra_scrolled(&mut self, name: &str, offset: f32) -> Result<(), String> {
        if !self.all {
            return Ok(());
        }
        request_scroll(offset);
        self.harness.run_steps(3);
        self.write(name)?;
        request_scroll(0.0);
        self.harness.run_steps(2);
        Ok(())
    }
}

fn scenes(r: &mut Renderer<'_>) -> Result<(), String> {
    // Quick clean.
    r.open(Page::Quick)?;
    r.extra("quick-clean-start")?;
    r.act(|app, ui| app.quick.start_scan(ui, &app.shared))?;
    r.primary(Page::Quick)?;
    r.act(|app, _| {
        app.quick.set_review(true);
        app.quick.expand(0);
    })?;
    r.extra("quick-clean-review")?;
    r.act(|app, _| app.quick.set_review(false))?;

    // Disk clean-up.
    r.open(Page::Disk)?;
    r.extra("disk-clean-up-start")?;
    r.act(|app, ui| app.disk.start_scan(ui, &app.shared))?;
    r.primary(Page::Disk)?;
    r.extra_scrolled("disk-clean-up-lower", 420.0)?;
    r.act(|app, _| app.disk.expand(0))?;
    r.extra("disk-clean-up-files")?;
    r.act(|app, _| app.disk.ask_to_clean())?;
    r.extra("disk-clean-up-confirm")?;
    r.act(|app, _| app.disk.dismiss_dialogs())?;

    // Browser clean-up.
    r.open(Page::Browsers)?;
    r.act(|app, ui| app.browsers.start_scan(ui, &app.shared))?;
    r.primary(Page::Browsers)?;
    r.extra_scrolled("browser-clean-up-lower", 520.0)?;
    r.act(|app, _| {
        app.browsers.tick((0, 0, RowKind::Cookies));
        app.browsers.tick((0, 0, RowKind::History));
        app.browsers.ask_to_clean();
    })?;
    r.extra("browser-clean-up-confirm")?;
    r.act(|app, _| app.browsers.dismiss_dialogs())?;
    r.act(|app, ui| app.browsers.open_keep_dialog(ui, &app.shared))?;
    r.extra("browser-sites-to-keep")?;
    r.act(|app, _| app.browsers.dismiss_dialogs())?;

    // Broken registry entries.
    r.open(Page::Registry)?;
    r.act(|app, ui| app.registry.start_scan(ui, &app.shared))?;
    r.primary(Page::Registry)?;
    r.extra_scrolled("registry-lower", 520.0)?;
    r.act(|app, _| {
        app.registry.tick_all(&app.shared);
        app.registry.ask_to_remove();
    })?;
    r.extra("registry-confirm")?;
    r.act(|app, ui| {
        app.registry.dismiss_dialogs();
        app.registry.start_removal(ui, &app.shared, false);
    })?;
    r.extra("registry-result")?;

    // Broken shortcuts.
    r.open(Page::Shortcuts)?;
    r.act(|app, ui| app.shortcuts.start_scan(ui, &app.shared))?;
    r.primary(Page::Shortcuts)?;
    r.act(|app, _| {
        app.shortcuts.tick_all(&app.shared);
        app.shortcuts.ask_to_remove();
    })?;
    r.extra("shortcuts-confirm")?;
    r.act(|app, ui| {
        app.shortcuts.dismiss_dialogs();
        app.shortcuts.start_removal(ui, &app.shared);
    })?;
    r.extra("shortcuts-result")?;

    // Old worktrees.
    r.open(Page::Worktrees)?;
    r.act(|app, ui| app.worktrees.start_scan(ui, &app.shared))?;
    r.primary(Page::Worktrees)?;
    r.act(|app, _| {
        app.worktrees.open_all();
        app.worktrees.tick_all(true);
    })?;
    r.extra("worktrees-details")?;
    r.act(|app, _| app.worktrees.ask_to_remove())?;
    r.extra("worktrees-confirm")?;
    r.act(|app, ui| {
        app.worktrees.dismiss_dialogs();
        app.worktrees.start_removal(ui, &app.shared);
    })?;
    r.extra("worktrees-result")?;

    // Programs.
    r.open(Page::Programs)?;
    r.primary(Page::Programs)?;
    r.act(|app, _| app.programs.show_startable_only(true))?;
    r.extra("programs-startable")?;
    r.act(|app, _| app.programs.show_startable_only(false))?;
    r.act(|app, _| app.programs.ask_about_first())?;
    r.extra("programs-confirm")?;
    r.act(|app, _| app.programs.dismiss_dialogs())?;

    // Data shredder.
    r.open(Page::Shredder)?;
    r.extra("shredder-empty")?;
    r.act(|app, _| {
        let samples = app.shared.system.demo_shredder_samples();
        app.shredder.add_paths(&mut app.shared, samples);
    })?;
    r.primary(Page::Shredder)?;
    r.act(|app, _| {
        app.shredder.ask_to_shred();
        app.shredder.set_understood(true);
    })?;
    r.extra("shredder-confirm")?;
    r.act(|app, ui| {
        app.shredder.dismiss_dialogs();
        app.shredder.start_shred(ui, &app.shared);
    })?;
    r.extra("shredder-result")?;

    // Undo centre: the registry and shortcut removals above left backups.
    r.open(Page::Undo)?;
    r.extra("undo-centre-list")?;
    r.act(|app, _| app.undo.select_first())?;
    r.primary(Page::Undo)?;
    r.act(|app, _| app.undo.select(1))?;
    r.extra("undo-centre-registry-set")?;
    r.act(|app, _| app.undo.select_first())?;
    r.act(|app, _| app.undo.ask_to_delete())?;
    r.extra("undo-centre-delete-confirm")?;
    r.act(|app, ui| {
        app.undo.dismiss_dialogs();
        app.undo.start_restore(ui, &app.shared, None);
    })?;
    r.extra("undo-centre-restored")?;

    // Statistics.
    r.open(Page::Statistics)?;
    r.primary(Page::Statistics)?;
    r.extra_scrolled("statistics-lower", 400.0)?;
    r.act(|app, _| app.statistics.ask_to_reset())?;
    r.extra("statistics-reset-confirm")?;
    r.act(|app, _| app.statistics.dismiss_dialogs())?;

    // Settings.
    r.open(Page::Settings)?;
    r.primary(Page::Settings)?;
    r.act(|app, _| app.shared.settings.settings.automatic.enabled = true)?;
    r.extra_scrolled("settings-lower", 520.0)?;
    r.act(|app, _| app.shared.settings.settings.automatic.enabled = false)?;
    r.act(|app, _| app.settings.ask_to_reset())?;
    r.extra("settings-reset-confirm")?;
    r.act(|app, _| app.settings.dismiss_dialogs())?;

    // About and help.
    r.open(Page::About)?;
    r.primary(Page::About)?;
    r.extra_scrolled("about-and-help-middle", 520.0)?;
    r.extra_scrolled("about-and-help-lower", 1400.0)?;
    r.act(|app, _| app.about.ask_to_delete())?;
    r.extra("about-delete-data-confirm")?;
    r.act(|app, _| app.about.dismiss_dialogs())?;

    if !r.all {
        return Ok(());
    }
    // Results of the cleaning runs. They empty the fixture, so they come
    // last: the quick clean takes the safe categories and the caches, the
    // browser clean-up the cookies and the history, and the disk clean-up
    // what is left (the review-first categories and the recycle bin).
    r.open(Page::Quick)?;
    r.act(|app, ui| app.quick.start_scan(ui, &app.shared))?;
    r.act(|app, ui| app.quick.start_clean(ui, &app.shared))?;
    r.extra("quick-clean-result")?;
    r.act(|app, ui| app.quick.start_scan(ui, &app.shared))?;
    r.extra("quick-clean-nothing-found")?;

    r.open(Page::Browsers)?;
    r.act(|app, ui| app.browsers.start_scan(ui, &app.shared))?;
    r.act(|app, ui| {
        app.browsers.tick((0, 0, RowKind::Cookies));
        app.browsers.tick((0, 0, RowKind::History));
        app.browsers.start_clean(ui, &app.shared);
    })?;
    r.extra("browser-clean-up-result")?;

    r.open(Page::Disk)?;
    r.act(|app, ui| app.disk.start_scan(ui, &app.shared))?;
    r.act(|app, ui| {
        app.disk.tick_all();
        app.disk.start_clean(ui, &app.shared);
    })?;
    r.extra("disk-clean-up-result")?;
    Ok(())
}

/// The pictures of what is different when CleanCraft was started with
/// standard rights (from the ArtCraft Launcher or as the portable copy):
/// the header, the rows that need administrator rights, the programs page
/// without its note, the shredder's invitation to drag files, and the undo
/// centre with "Open folder".
fn standard_scenes(r: &mut Renderer<'_>) -> Result<(), String> {
    r.open(Page::Quick)?;
    r.act(|app, ui| app.quick.start_scan(ui, &app.shared))?;
    r.write("standard-rights-quick-clean")?;
    r.open(Page::Disk)?;
    r.act(|app, ui| app.disk.start_scan(ui, &app.shared))?;
    r.write("standard-rights-disk-clean-up")?;
    request_scroll(420.0);
    r.harness.run_steps(3);
    r.write("standard-rights-disk-clean-up-lower")?;
    request_scroll(0.0);
    r.harness.run_steps(2);
    r.open(Page::Registry)?;
    r.act(|app, ui| app.registry.start_scan(ui, &app.shared))?;
    r.write("standard-rights-registry")?;
    r.open(Page::Shortcuts)?;
    r.act(|app, ui| app.shortcuts.start_scan(ui, &app.shared))?;
    r.write("standard-rights-shortcuts")?;
    r.open(Page::Programs)?;
    r.write("standard-rights-programs")?;
    r.open(Page::Shredder)?;
    r.write("standard-rights-shredder")?;
    // A backup for the undo centre. The page that starts a task has to be
    // the one shown while it runs: only that page collects its task.
    r.open(Page::Shortcuts)?;
    r.act(|app, ui| {
        app.shortcuts.tick_all(&app.shared);
        app.shortcuts.start_removal(ui, &app.shared);
    })?;
    r.open(Page::Undo)?;
    r.act(|app, _| app.undo.select_first())?;
    r.write("standard-rights-undo-centre")?;
    Ok(())
}

/// Which pictures a run writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Set {
    Primary,
    All,
    /// The small set with standard rights.
    Standard,
}

fn render(
    folder: &Path,
    language: Language,
    theme: Theme,
    set: Set,
    contrast: Contrast,
) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut fixture =
        DemoFixture::create(&std::env::temp_dir(), Utc::now()).map_err(|e| e.to_string())?;
    let mut system = System::demo(&fixture);
    // The usual state from 0.3.0 on: started with administrator rights
    // through the Start menu entry. Nothing is elevated for real; the demo
    // system only behaves as if it were.
    system.elevated = set != Set::Standard;
    let system = Arc::new(system);
    let egui_theme = match theme {
        Theme::Dark => egui::Theme::Dark,
        Theme::Light | Theme::System => egui::Theme::Light,
    };
    let result = {
        let harness = Harness::builder()
            .with_size(WINDOW_SIZE)
            .with_pixels_per_point(1.0)
            .with_theme(egui_theme)
            .wgpu()
            .build_eframe(move |context| {
                let mut app = App::new(&context.egui_ctx, system);
                // Not saved: the pictures only need the session to use it.
                app.shared.settings.settings.language = language;
                app.shared.settings.settings.theme = theme;
                app.shared.appearance_changed = true;
                app.theming.forced_contrast = Some(contrast);
                // Pictures show everything settled in its place.
                app.theming.forced_motion = Some(false);
                app
            });
        let mut renderer = Renderer {
            harness,
            folder: folder.to_path_buf(),
            all: set == Set::All,
            jpeg: set == Set::Primary,
            written: Vec::new(),
        };
        // Numbers and dates as the picture's language writes them, whatever
        // region this PC is set to.
        i18n::set_language(language);
        i18n::use_region_of(&i18n::language_code());
        let done = match set {
            Set::Standard => standard_scenes(&mut renderer),
            Set::Primary | Set::All => scenes(&mut renderer),
        };
        done.map(|()| renderer.written)
    };
    let removed = fixture.remove();
    let written = result?;
    if !removed || fixture.registry_exists() {
        return Err(String::from(
            "the demo fixture could not be removed completely",
        ));
    }
    Ok(written)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(folder) = args.first() else {
        eprintln!(
            "usage: render_pages <folder> [en|de] [light|dark] [primary|all|standard-rights] [standard|high]"
        );
        return ExitCode::from(2);
    };
    let language = match args.get(1).map(String::as_str) {
        Some("de") => Language::De,
        _ => Language::En,
    };
    let theme = match args.get(2).map(String::as_str) {
        Some("dark") => Theme::Dark,
        _ => Theme::Light,
    };
    let set = match args.get(3).map(String::as_str) {
        Some("all") => Set::All,
        Some("standard-rights") => Set::Standard,
        _ => Set::Primary,
    };
    let contrast = match args.get(4).map(String::as_str) {
        Some("high") => Contrast::High,
        _ => Contrast::Standard,
    };
    match render(Path::new(folder), language, theme, set, contrast) {
        Ok(written) => {
            println!("{} pictures written to {folder}", written.len());
            for name in written {
                println!("  {name}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("render_pages: {message}");
            ExitCode::FAILURE
        }
    }
}
