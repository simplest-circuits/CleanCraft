//! The graphical interface (egui). It holds no clean-up logic of its own:
//! every scan and every change is a call into [`crate::engine`], run on a
//! worker thread ([`worker`]). `docs/ui-notes.md` describes the structure.

pub mod app;
pub mod i18n;
pub mod icons;
pub mod pages;
pub mod run;
pub mod shared;
pub mod texts;
pub mod theme;
pub mod titlebar;
pub mod updater;
pub mod widgets;
pub mod worker;
