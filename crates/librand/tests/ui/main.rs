//! Tests of the main window: they click and type in a window that is not on the screen.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test ends where something is not as expected"
)]

mod support;

mod dialogs;
mod feed;
mod library;
mod menus;
mod rolls;
mod search;
mod toolbar;
#[path = "../../../librand-core/tests/all/wav.rs"]
mod wav;
