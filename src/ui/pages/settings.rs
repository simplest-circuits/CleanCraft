//! Settings (section 11): the table of settings, the automatic clean-up
//! (A-01) and "Reset settings" (A-06).

use eframe::egui::{ComboBox, RichText, Ui};

use super::page_scroll;
use crate::engine::common::parse_utc;
use crate::engine::settings::{
    AUTOMATIC_INTERVAL_CHOICES, DUMP_AGE_CHOICES, Language, REPORT_AGE_CHOICES, Settings,
    TEMP_AGE_CHOICES, Theme, UNDO_RETENTION_CHOICES, WORKTREE_AGE_CHOICES,
};
use crate::engine::shredder::Method;
use crate::ui::app::Page;
use crate::ui::i18n::{self, tr, trf, trn};
use crate::ui::shared::Shared;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, DialogChoice, Tone};

/// The settings page.
#[derive(Default)]
pub struct SettingsPage {
    confirm_reset: bool,
}

/// "7 days".
pub fn days_text(days: u32) -> String {
    trn(u64::from(days), "{n} day", "{n} days")
}

/// The name of a language choice. The two languages carry their own names,
/// so that they can be found in any interface language.
pub fn language_name(language: Language) -> String {
    match language {
        Language::System => tr("Automatic (language of Windows)"),
        Language::En => String::from("English"),
        Language::De => String::from("Deutsch"),
    }
}

/// The name of a theme choice.
pub fn theme_name(theme: Theme) -> String {
    match theme {
        Theme::System => tr("Follow Windows"),
        Theme::Light => tr("Light"),
        Theme::Dark => tr("Dark"),
    }
}

/// The sentence of A-01 for an interval.
pub fn automatic_sentence(interval_days: u32) -> String {
    trn(
        u64::from(interval_days),
        "Each time you open CleanCraft, and at least {n} day has passed since the last automatic clean-up, the safe categories are scanned and cleaned without asking.",
        "Each time you open CleanCraft, and at least {n} days have passed since the last automatic clean-up, the safe categories are scanned and cleaned without asking.",
    )
}

/// One line of the settings table: the name on the left, the control on
/// the right, an explanation below. The control is handed the name, to
/// carry it as its accessible name.
fn setting(ui: &mut Ui, name: &str, help: &str, control: impl FnOnce(&mut Ui, &str)) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.allocate_ui_with_layout(
            eframe::egui::vec2(330.0, 30.0),
            eframe::egui::Layout::left_to_right(eframe::egui::Align::Center),
            |ui| {
                ui.set_min_width(330.0);
                ui.add(eframe::egui::Label::new(name).wrap());
            },
        );
        control(ui, name);
    });
    if !help.is_empty() {
        let colour = palette(ui).ink_weak;
        ui.label(RichText::new(help).small().color(colour));
    }
    ui.add_space(4.0);
}

fn days_choice(ui: &mut Ui, id: &str, name: &str, value: &mut u32, choices: &[u32]) -> bool {
    let before = *value;
    ComboBox::from_id_salt(id)
        .selected_text(days_text(*value))
        .width(200.0)
        .show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(value, *choice, days_text(*choice));
            }
        })
        .response
        .accessible_name(name);
    *value != before
}

impl SettingsPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm_reset = false;
    }

    /// Opens the confirmation of "Reset settings".
    pub fn ask_to_reset(&mut self) {
        self.confirm_reset = true;
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let before = shared.settings.settings.clone();
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::Settings.icon(),
                &tr("Settings"),
                &tr("Changes are saved at once."),
            );
            let s = &mut shared.settings.settings;

            widgets::section_with(ui, crate::ui::icons::Icon::Palette, &tr("Appearance"));
            widgets::card(ui, |ui| {
                setting(ui, &tr("Language"), "", |ui, name| {
                    ComboBox::from_id_salt("language")
                        .selected_text(language_name(s.language))
                        .width(280.0)
                        .show_ui(ui, |ui| {
                            for choice in [Language::System, Language::En, Language::De] {
                                ui.selectable_value(&mut s.language, choice, language_name(choice));
                            }
                        })
                        .response
                        .accessible_name(name);
                });
                setting(ui, &tr("Theme"), "", |ui, name| {
                    ComboBox::from_id_salt("theme")
                        .selected_text(theme_name(s.theme))
                        .width(280.0)
                        .show_ui(ui, |ui| {
                            for choice in [Theme::System, Theme::Light, Theme::Dark] {
                                ui.selectable_value(&mut s.theme, choice, theme_name(choice));
                            }
                        })
                        .response
                        .accessible_name(name);
                });
                setting(
                    ui,
                    &tr("Use system title bar"),
                    &tr(
                        "On: Windows draws the title bar and the frame of the window. Off: CleanCraft's own bar at the top is the title bar, as in the ArtCraft apps.",
                    ),
                    |ui, name| {
                        ui.add(widgets::Check::new(&mut s.system_title_bar, tr("On")))
                            .accessible_name(name);
                    },
                );
            });

            widgets::section_with(ui, crate::ui::icons::Icon::HardDrive, &tr("Disk clean-up"));
            widgets::card(ui, |ui| {
                setting(
                    ui,
                    &tr("Age limit for temporary files"),
                    &tr(
                        "Temporary files are only listed when they have not been changed for this long.",
                    ),
                    |ui, name| {
                        days_choice(
                            ui,
                            "age-temp",
                            name,
                            &mut s.age_days.temp,
                            &TEMP_AGE_CHOICES,
                        );
                    },
                );
                setting(
                    ui,
                    &tr("Age limit for error reports and logs"),
                    "",
                    |ui, name| {
                        days_choice(
                            ui,
                            "age-reports",
                            name,
                            &mut s.age_days.reports_logs,
                            &REPORT_AGE_CHOICES,
                        );
                    },
                );
                setting(ui, &tr("Age limit for dumps"), "", |ui, name| {
                    days_choice(
                        ui,
                        "age-dumps",
                        name,
                        &mut s.age_days.dumps,
                        &DUMP_AGE_CHOICES,
                    );
                });
            });

            widgets::section_with(
                ui,
                crate::ui::app::Page::Worktrees.icon(),
                &tr("Old worktrees"),
            );
            widgets::card(ui, |ui| {
                setting(
                    ui,
                    &tr("Age limit for worktrees"),
                    &tr(
                        "A worktree of an AI coding tool is only offered for removal when nothing in it has changed for this long.",
                    ),
                    |ui, name| {
                        days_choice(
                            ui,
                            "age-worktrees",
                            name,
                            &mut s.worktree_age_days,
                            &WORKTREE_AGE_CHOICES,
                        );
                    },
                );
            });

            widgets::section_with(ui, crate::ui::icons::Icon::Shredder, &tr("Data shredder"));
            widgets::card(ui, |ui| {
                setting(ui, &tr("Default shredder method"), "", |ui, name| {
                    let current = Method::from_id(&s.shredder_method);
                    ComboBox::from_id_salt("default-method")
                        .selected_text(tr(current.ui_name()))
                        .width(360.0)
                        .show_ui(ui, |ui| {
                            for method in Method::ALL {
                                if ui
                                    .selectable_label(method == current, tr(method.ui_name()))
                                    .clicked()
                                {
                                    s.shredder_method = method.id().to_owned();
                                }
                            }
                        })
                        .response
                        .accessible_name(name);
                });
            });

            widgets::section_with(ui, crate::ui::icons::Icon::Globe, &tr("Browser clean-up"));
            let mut open_keep = false;
            let mut open_browsers = false;
            widgets::card(ui, |ui| {
                setting(
                    ui,
                    &tr("Sites to keep"),
                    &tr("Cookies of these sites are not removed."),
                    |ui, name| {
                        ui.label(trn(s.keep_sites.len() as u64, "{n} site", "{n} sites"));
                        open_keep = widgets::small_button(ui, true, &tr("Edit…"))
                            .accessible_name(format!("{name}: {}", tr("Edit…")))
                            .clicked();
                    },
                );
                setting(
                    ui,
                    &tr("Extra browser folders"),
                    &tr("Data folders of Chromium-based browsers that were added by hand."),
                    |ui, name| {
                        ui.label(trn(
                            s.extra_browser_folders.len() as u64,
                            "{n} folder",
                            "{n} folders",
                        ));
                        let label = tr("Edit on the browser page");
                        open_browsers = widgets::small_button(ui, true, &label)
                            .accessible_name(format!("{name}: {label}"))
                            .clicked();
                    },
                );
            });

            widgets::section_with(ui, crate::ui::icons::Icon::Undo, &tr("Undo centre"));
            widgets::card(ui, |ui| {
                setting(
                    ui,
                    &tr("Delete undo backups older than"),
                    &tr(
                        "Applied each time CleanCraft is opened. “Never” keeps every backup until you delete it.",
                    ),
                    |ui, name| {
                        let text = |value: Option<u32>| match value {
                            None => tr("Never"),
                            Some(days) => days_text(days),
                        };
                        ComboBox::from_id_salt("undo-retention")
                            .selected_text(text(s.undo_retention_days))
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.undo_retention_days, None, text(None));
                                for days in UNDO_RETENTION_CHOICES {
                                    ui.selectable_value(
                                        &mut s.undo_retention_days,
                                        Some(days),
                                        text(Some(days)),
                                    );
                                }
                            })
                            .response
                            .accessible_name(name);
                    },
                );
            });

            widgets::section_with(ui, crate::ui::icons::Icon::Timer, &tr("Automatic clean-up"));
            widgets::card(ui, |ui| {
                setting(ui, &tr("Automatic clean-up"), "", |ui, name| {
                    // "On" alone says nothing to a screen reader.
                    ui.add(widgets::Check::new(&mut s.automatic.enabled, tr("On")))
                        .accessible_name(name);
                });
                setting(ui, &tr("Automatic clean-up interval"), "", |ui, name| {
                    ui.add_enabled_ui(s.automatic.enabled, |ui| {
                        days_choice(
                            ui,
                            "automatic-interval",
                            name,
                            &mut s.automatic.interval_days,
                            &AUTOMATIC_INTERVAL_CHOICES,
                        );
                    });
                });
                if s.automatic.enabled {
                    // A-01: shown when it is turned on.
                    widgets::note_text(
                        ui,
                        Tone::Warn,
                        &automatic_sentence(s.automatic.interval_days),
                    );
                } else {
                    widgets::weak(
                        ui,
                        tr(
                            "Off: nothing is cleaned unless you press a button. There is no background service and no scheduled task.",
                        ),
                    );
                }
                if let Some(last) = s.automatic.last_run_utc.as_deref().and_then(parse_utc) {
                    widgets::weak(
                        ui,
                        trf(
                            "Last automatic clean-up: {date}",
                            &[("date", &i18n::date_time(last))],
                        ),
                    );
                }
            });

            ui.add_space(10.0);
            let mut open_about = false;
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, true, &tr("Reset settings…")).clicked() {
                    self.confirm_reset = true;
                }
                open_about =
                    widgets::button(ui, true, &tr("Delete all CleanCraft data…")).clicked();
            });
            widgets::weak(
                ui,
                trf(
                    "CleanCraft keeps its settings, statistics, undo backups and log in {folder}.",
                    &[("folder", &shared.show_path(shared.system.data.root()))],
                ),
            );
            if open_keep {
                shared.open_keep_dialog = true;
                shared.navigate = Some(Page::Browsers);
            }
            if open_browsers {
                shared.navigate = Some(Page::Browsers);
            }
            if open_about {
                shared.ask_delete_data = true;
                shared.navigate = Some(Page::About);
            }
        });
        if self.confirm_reset {
            let choice = widgets::dialog(
                ui.ctx(),
                "settings-reset",
                &tr("Reset settings?"),
                |ui| {
                    ui.label(tr(
                        "All settings go back to their defaults, including the list of sites to keep and the extra browser folders. Statistics and undo backups are not deleted.",
                    ));
                },
                |ui| widgets::confirm_buttons(ui, &tr("Reset settings"), true, false),
            );
            match choice {
                DialogChoice::Open => {}
                DialogChoice::Dismissed => self.confirm_reset = false,
                DialogChoice::Confirmed => {
                    self.confirm_reset = false;
                    shared.settings.reset();
                }
            }
        }
        self.apply(shared, &before);
    }

    /// Saves when something changed and applies language and theme.
    fn apply(&mut self, shared: &mut Shared, before: &Settings) {
        let now = &shared.settings.settings;
        if now == before {
            return;
        }
        if now.language != before.language || now.theme != before.theme {
            shared.appearance_changed = true;
        }
        shared.save_settings();
    }
}
