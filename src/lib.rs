//! CleanCraft: the engine and the graphical interface built on it.
//!
//! The engine implements the behaviour specification in `docs/spec.md`
//! (sections 1 to 12 and 18). `unsafe` code is confined to [`engine::win`]; every
//! other module is compiled with `unsafe` denied. The interface ([`ui`])
//! only calls the engine; `docs/ui-notes.md` describes it.
#![deny(unsafe_code)]
// ArtCraft house rule: a shipped program never crashes on purpose.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]

pub mod engine;
pub mod ui;
