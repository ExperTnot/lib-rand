//! The dialogs, shown inside the main window, and what they are built from.

pub mod about;
pub mod shortcuts;

use gpui_kit::{
    AnyElement, App, Div, PathPromptOptions, Pixels, SharedString, Window,
    component::{WindowExt as _, dialog::Dialog, v_flex},
    div,
    prelude::*,
    px,
};
use librand_core::compat::norm_path;

use crate::theme::{TEXT, palette};

/// The look that all dialogs share. The cross, Escape and a click beside them close them.
pub fn shape(dialog: Dialog, width: Pixels, cx: &App) -> Dialog {
    dialog
        .w(width)
        .centered()
        .p(px(24.0))
        .text_size(px(TEXT))
        .line_height(px(18.0))
        .bg(palette(cx).surface)
}

/// Small, quiet text that explains something.
pub fn help(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.0))
        .line_height(px(16.0))
        .text_color(palette(cx).muted)
        .child(text.into())
}

/// A path as [`help`], cut in the middle where there is no room for it.
pub fn help_path(path: impl Into<SharedString>, cx: &App) -> Div {
    help(path, cx)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_middle()
}

/// What is wrong with a value, below its field.
pub fn error(text: impl Into<SharedString>, cx: &App) -> Div {
    help(text, cx).text_color(palette(cx).danger)
}

fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(palette(cx).muted).child(text.into())
}

/// Opens a dialog that only shows something.
fn show(
    title: &'static str,
    width: Pixels,
    content: impl Fn(&mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let content = v_flex()
            .id("dialog-content")
            .role(gpui_kit::Role::Group)
            .aria_label(title)
            .child(content(cx));
        shape(dialog, width, cx).title(title).child(content)
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Folder,
    Program,
}

/// Lets the user choose a folder or a program in the dialog of the system.
pub fn pick_path(
    what: Pick,
    prompt: &'static str,
    cx: &App,
) -> impl Future<Output = Option<String>> + use<> {
    let answer = cx.prompt_for_paths(PathPromptOptions {
        files: what == Pick::Program,
        directories: what == Pick::Folder,
        multiple: false,
        prompt: Some(prompt.into()),
    });
    async move {
        let chosen = answer
            .await
            .ok()?
            .inspect_err(|error| tracing::warn!(%error, "Could not ask for a path"))
            .ok()??;
        Some(norm_path(&chosen.first()?.to_string_lossy()))
    }
}
