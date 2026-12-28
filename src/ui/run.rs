//! Starting the window, for the real PC or for demo mode.

use std::sync::Arc;

use chrono::Utc;
use eframe::egui;

use super::app::App;
use super::i18n::{self, tr};
use super::texts;
use super::titlebar::{self, WindowFrame};
use crate::engine::demo::DemoFixture;
use crate::engine::settings::{Language, SettingsStore};
use crate::engine::system::System;

/// The window icon, drawn by `examples/make_icon.rs`.
const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// Size of the window when it opens, in points.
pub const WINDOW_SIZE: [f32; 2] = [1280.0, 800.0];
/// Smallest size the window can be given.
pub const MIN_WINDOW_SIZE: [f32; 2] = [980.0, 620.0];

fn options(demo: bool, frame: &WindowFrame) -> eframe::NativeOptions {
    let title = if demo {
        format!("CleanCraft — {}", tr("Demo data"))
    } else {
        String::from("CleanCraft")
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id("cleancraft")
        .with_inner_size(WINDOW_SIZE)
        .with_min_inner_size(MIN_WINDOW_SIZE)
        .with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    // With its own title bar the window opens without Windows' frame.
    let viewport = titlebar::apply(viewport, frame);
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

fn show_window(system: System, demo: bool) -> Result<(), String> {
    let system = Arc::new(system);
    // Who draws the title bar is settled before the window opens: the
    // setting "Use system title bar", read from the settings file of the
    // data folder (the demo's own in demo mode).
    let settings = SettingsStore::load(&system.data);
    let frame = titlebar::decide(settings.settings.system_title_bar);
    eframe::run_native(
        "CleanCraft",
        options(demo, &frame),
        Box::new(move |context| {
            Ok(Box::new(App::with_frame(&context.egui_ctx, system, frame)))
        }),
    )
    .map_err(|error| {
        format!(
            "{} ({error})",
            tr("The window could not be opened. CleanCraft needs a graphics driver with Direct3D 12 or Vulkan.")
        )
    })
}

/// Opens the window and returns when it was closed.
///
/// With `demo`, a fixture of invented data is created in the temporary
/// folder, the whole interface runs against it, and the fixture is removed
/// again before the function returns; nothing else on the PC is read for
/// display or changed. Fixtures that an earlier demo left behind are
/// removed first.
pub fn run_window(demo: bool) -> Result<(), String> {
    // Messages before the settings are read use the language of Windows.
    i18n::set_language(Language::System);
    if !demo {
        let system = System::detect().map_err(|error| texts::error_text(&error))?;
        return show_window(system, false);
    }
    let temp = std::env::temp_dir();
    // What a demo that was ended by force left behind goes first: only its
    // own folders and registry keys, and none that is in use.
    let _ = crate::engine::demo::remove_stale(&temp);
    let mut fixture =
        DemoFixture::create(&temp, Utc::now()).map_err(|error| texts::error_text(&error))?;
    let result = show_window(System::demo(&fixture), true);
    let removed = fixture.remove();
    result?;
    if removed {
        Ok(())
    } else {
        Err(tr(
            "The demo data could not be removed completely. Look for a folder whose name starts with “cleancraft-demo-” in the temporary folder.",
        ))
    }
}

/// Shows a start-up failure in a message box: the program has no console.
pub fn show_failure(message: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("CleanCraft")
        .set_description(message)
        .show();
}
