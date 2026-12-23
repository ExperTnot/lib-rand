//! The lib-rand desktop app, drawn with GPUI.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    reason = "pixel maths: sizes and positions are small and clamped"
)]

pub mod actions;
pub mod app;
pub mod args;
pub mod backend;
pub mod bounds;
pub mod card;
pub mod data;
pub mod deck;
pub mod dialogs;
pub mod feed;
pub mod feed_model;
pub mod format;
pub mod grid;
pub mod icons;
pub mod images;
pub mod jobs;
pub mod logging;
pub mod prefs;
pub mod theme;
pub mod toast;
pub mod ui;
