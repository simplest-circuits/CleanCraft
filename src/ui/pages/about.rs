//! About and help: version and licences, the limits of each feature in
//! one place, what CleanCraft keeps on the PC, and "Delete all CleanCraft
//! data" (F-07).

use eframe::egui::{RichText, ScrollArea, Ui};

use super::{details, page_scroll};
use crate::engine::{browser, programs, registry, shredder, undo};
use crate::ui::i18n::{tr, trf, trn};
use crate::ui::shared::{Notice, Shared};
use crate::ui::texts;
use crate::ui::theme::palette;
use crate::ui::widgets::{self, DialogChoice, Tone};

/// The list of third-party crates with their licences, as shipped.
const THIRD_PARTY: &str = include_str!("../../../THIRD-PARTY.md");
/// The assets and where they come from, as shipped.
const ATTRIBUTION: &str = include_str!("../../../ATTRIBUTION.md");

/// The address of the source code. Shown as text: the program opens no
/// link and makes no network connection.
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The page.
#[derive(Default)]
pub struct AboutPage {
    confirm_delete: bool,
    understood: bool,
}

fn document(ui: &mut Ui, salt: &str, text: &str) {
    ScrollArea::vertical()
        .id_salt(salt)
        .max_height(260.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add(eframe::egui::Label::new(RichText::new(text).monospace()).wrap());
        });
}

impl AboutPage {
    /// Closes any open dialog without doing anything.
    pub fn dismiss_dialogs(&mut self) {
        self.confirm_delete = false;
    }

    /// Opens the confirmation of "Delete all CleanCraft data".
    pub fn ask_to_delete(&mut self) {
        self.confirm_delete = true;
        self.understood = false;
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        if std::mem::take(&mut shared.ask_delete_data) {
            self.ask_to_delete();
        }
        page_scroll(ui, |ui| {
            widgets::page_title(
                ui,
                crate::ui::app::Page::About.icon(),
                &tr("About and help"),
                &tr("The version, the licences, how CleanCraft works and what it never touches."),
            );
            self.about_ui(ui, shared);
            self.help_ui(ui);
            self.data_ui(ui, shared);
        });
        if self.confirm_delete {
            self.confirm_ui(ui, shared);
        }
    }

    fn about_ui(&mut self, ui: &mut Ui, shared: &Shared) {
        widgets::card(ui, |ui| {
            let p = palette(ui);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("CleanCraft").heading().color(p.accent_ink));
                ui.label(
                    RichText::new(trf(
                        "Version {version}",
                        &[("version", env!("CARGO_PKG_VERSION"))],
                    ))
                    .text_style(crate::ui::theme::title_style()),
                );
            });
            ui.label(tr(
                "A PC clean-up program for Windows 10 and 11. It works on this PC only: it makes no network connection, has no background service and does not update itself.",
            ));
            ui.add_space(4.0);
            widgets::fact(ui, &tr("Licence:"), "MIT OR Apache-2.0");
            widgets::fact(ui, &tr("Source code:"), REPOSITORY);
            widgets::fact(ui, &tr("Copyright:"), &tr("The CleanCraft authors"));
            if shared.system.is_demo() {
                widgets::weak(ui, tr("This window runs in demo mode with invented data."));
            }
            details(
                ui,
                "third-party",
                &tr("Third-party components and their licences"),
                |ui| {
                    widgets::weak(
                        ui,
                        tr(
                            "The list is part of the program in English, as its authors publish it.",
                        ),
                    );
                    document(ui, "third-party-text", THIRD_PARTY);
                },
            );
            details(
                ui,
                "attribution",
                &tr("Icon, fonts and other assets"),
                |ui| {
                    document(ui, "attribution-text", ATTRIBUTION);
                },
            );
        });
    }

    fn help_ui(&mut self, ui: &mut Ui) {
        widgets::section_with(
            ui,
            crate::ui::icons::Icon::ListChecks,
            &tr("How CleanCraft works"),
        );
        widgets::card(ui, |ui| {
            widgets::bullets(
                ui,
                &[
                    tr(
                        "A scan only reads. Nothing is removed before you press the button that says so.",
                    ),
                    tr(
                        "Categories rated “safe” are rebuilt by their owner when needed. Categories rated “review first” may hold something you miss later; they are never ticked for you.",
                    ),
                    tr(
                        "Deletion is permanent. Files are not moved to the recycle bin, because the purpose is to free space.",
                    ),
                    tr(undo::NO_UNDO_NOTE),
                    tr(
                        "Started from the Start menu entry of the installed version, CleanCraft runs with administrator rights. While it does, it starts no other program except Windows Installer: other uninstallers are not started, folders are not opened and no .reg file is written.",
                    ),
                    crate::ui::shared::administrator_hint(),
                ],
            );
        });

        widgets::section_with(
            ui,
            crate::ui::icons::Icon::Globe,
            &tr("Limits of browser clean-up"),
        );
        widgets::card(ui, |ui| {
            let lines: Vec<String> = browser::LIMITS.iter().map(|line| tr(line)).collect();
            widgets::bullets(ui, &lines);
            widgets::bullets(
                ui,
                &[tr(
                    "In this version, Firefox gets cache and cookies only; its browsing history and download history are not cleaned.",
                )],
            );
        });

        widgets::section_with(
            ui,
            crate::ui::icons::Icon::FolderTree,
            &tr("About registry cleaning"),
        );
        widgets::card(ui, |ui| {
            ui.label(tr(registry::NOTICE));
            ui.add_space(2.0);
            ui.label(tr(registry::RESTORE_LIMIT_NOTE));
        });

        widgets::section_with(
            ui,
            crate::ui::icons::Icon::Shredder,
            &tr("Limits of the data shredder"),
        );
        widgets::card(ui, |ui| {
            let lines: Vec<String> = shredder::LIMITS.iter().map(|line| tr(line)).collect();
            widgets::bullets(ui, &lines);
        });

        widgets::section_with(ui, crate::ui::icons::Icon::Package, &tr("Programs"));
        widgets::card(ui, |ui| {
            ui.label(tr(programs::NOTE));
        });

        widgets::section_with(
            ui,
            crate::ui::icons::Icon::ShieldCheck,
            &tr("What CleanCraft never touches"),
        );
        widgets::card(ui, |ui| {
            widgets::bullets(
                ui,
                &[
                    tr(
                        "Your documents, pictures, music, videos and downloads. The only exception: old worktrees of AI coding tools that you tick yourself.",
                    ),
                    tr(
                        "The Windows component store, a previous Windows installation, event logs, the paging and hibernation files, installer and driver folders.",
                    ),
                    tr("Saved passwords, bookmarks, extensions and settings of browsers."),
                    tr("Free disk space: wiping it is not offered."),
                ],
            );
        });
    }

    fn data_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        widgets::section_with(
            ui,
            crate::ui::icons::Icon::Database,
            &tr("Data kept by CleanCraft"),
        );
        widgets::card(ui, |ui| {
            ui.label(trf(
                "CleanCraft keeps its settings, statistics, undo backups and log in {folder}.",
                &[("folder", &shared.show_path(shared.system.data.root()))],
            ));
            ui.label(tr(
                "Nothing is written to the registry. The program folder changes only when you press “Update”. The log holds times, counts, sizes and error codes; it holds a path only for an item that failed. Nothing about you or this PC is sent anywhere.",
            ));
            ui.label(tr(
                "CleanCraft connects to the internet only when you press “Update”: it then asks GitHub for its newest version and downloads it if there is one. GitHub sees the internet address of this connection, as with every website.",
            ));
            ui.label(tr(
                "Removing CleanCraft from the PC leaves this folder in place.",
            ));
            ui.add_space(4.0);
            if widgets::danger_button(ui, !shared.busy, &tr("Delete all CleanCraft data…"))
                .on_disabled_hover_text(Shared::busy_hint())
                .clicked()
            {
                self.ask_to_delete();
            }
        });
    }

    /// F-07, with the warning that undo backups are lost.
    fn confirm_ui(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let backups = undo::list_backup_sets(&shared.system.data).len() as u64;
        let understood = &mut self.understood;
        let ok = *understood;
        let choice = widgets::dialog(
            ui.ctx(),
            "delete-data",
            &tr("Delete all CleanCraft data?"),
            |ui| {
                ui.label(tr(
                    "Settings, statistics, the log and all undo backups are deleted.",
                ));
                widgets::note_box(ui, Tone::Danger, |ui| {
                    ui.label(
                        RichText::new(tr(
                            "The undo backups are lost: removed registry entries and shortcuts can then no longer be put back.",
                        ))
                        .family(crate::ui::theme::semibold()),
                    );
                    ui.label(trn(
                        backups,
                        "There is {n} undo backup at the moment.",
                        "There are {n} undo backups at the moment.",
                    ));
                    ui.label(tr("This cannot be undone."));
                });
                ui.add_space(4.0);
                ui.add(widgets::Check::new(understood, tr("I understand")));
            },
            |ui| widgets::confirm_buttons(ui, &tr("Delete all data"), ok, true),
        );
        match choice {
            DialogChoice::Open => {}
            DialogChoice::Dismissed => self.confirm_delete = false,
            DialogChoice::Confirmed => {
                self.confirm_delete = false;
                match shared.system.data.delete_all() {
                    Ok(()) => {
                        // The session goes on with defaults; files are
                        // written again only when something is changed.
                        shared.settings.reset();
                        shared.stats.reset();
                        shared.appearance_changed = true;
                        shared.data_deleted = true;
                        shared.notices.push(Notice::info(tr(
                            "All CleanCraft data was deleted. This session continues with the default settings; files are written again when you change a setting or clean something.",
                        )));
                    }
                    Err(error) => shared.notices.push(Notice::warn(texts::error_text(&error))),
                }
            }
        }
    }
}
