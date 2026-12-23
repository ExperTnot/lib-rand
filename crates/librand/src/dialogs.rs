//! The dialogs, shown inside the main window, and what they are built from.

pub mod about;
pub mod command;
pub mod confirm;
pub mod details;
pub mod settings;
pub mod shortcuts;

use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, IntoElement, PathPromptOptions, Pixels, SharedString,
    Window,
    base::input::{InputEvent, InputState},
    component::{WindowExt as _, button::Button, dialog::Dialog},
    div,
    prelude::*,
    px,
};
use librand_core::compat::norm_path;

use crate::{
    icons::Icon,
    theme::{TEXT, palette},
    ui::{self, Usable, icon},
};

/// A question with an answer that changes something.
#[derive(Debug, Clone, Copy)]
pub struct Question {
    pub title: &'static str,
    pub text: &'static str,
    pub info: &'static str,
    /// The label of the button that goes ahead.
    pub confirm: &'static str,
}

/// The look and the behaviour that all dialogs share. They only close with their buttons
/// and Escape.
fn shape(dialog: Dialog, width: Pixels, cx: &App) -> Dialog {
    dialog
        .w(width)
        .close_button(false)
        .overlay_closable(false)
        .centered()
        .text_size(px(TEXT))
        .line_height(px(18.0))
        .bg(palette(cx).bg)
        .border_color(palette(cx).border_strong)
}

/// The title inside a dialog, or of a page of the settings.
fn page_title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(18.0))
        .line_height(px(24.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn section_title(text: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}

/// Small, quiet text that explains something.
fn help(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.0))
        .line_height(px(16.0))
        .text_color(palette(cx).muted)
        .child(text.into())
}

fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(palette(cx).muted).child(text.into())
}

fn badge(text: impl Into<SharedString>, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex_shrink_0()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(4.0))
        .bg(p.accent_soft)
        .text_color(p.accent)
        .text_size(px(11.0))
        .line_height(px(15.0))
        .child(text.into())
}

/// Whether something was found, with an icon that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Good(SharedString),
    Warning(SharedString),
}

fn status_line(status: &Status, cx: &App) -> Div {
    let p = palette(cx);
    let (picture, color, text) = match status {
        Status::Good(text) => (Icon::Check, p.success, text),
        Status::Warning(text) => (Icon::Warning, p.warning, text),
    };
    div()
        .flex()
        .gap(px(6.0))
        .child(div().pt(px(1.0)).child(icon(picture, 14.0, color)))
        .child(help(text.clone(), cx).flex_1().min_w_0())
}

/// Buttons at the right end of a row.
fn buttons(buttons: impl IntoIterator<Item = Button>) -> Div {
    div().flex().justify_end().gap(px(8.0)).children(
        buttons
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect::<Vec<AnyElement>>(),
    )
}

fn close_on_click(button: Button) -> Button {
    button.on_click(|_, window, cx| window.close_dialog(cx))
}

/// The button that closes a dialog which only shows something.
fn close_button(cx: &App) -> Button {
    close_on_click(ui::primary("close", "Close", Usable::Yes, cx))
}

/// Opens a dialog that shows `content` and can only be closed.
fn show(
    width: Pixels,
    label: &'static str,
    content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, window, cx| {
        shape(dialog, width, cx)
            .pt(px(24.0))
            .pb(px(16.0))
            .pl(px(24.0))
            .pr(px(24.0))
            .child(
                div()
                    .id("dialog-content")
                    .role(gpui_kit::Role::Group)
                    .aria_label(label)
                    .flex()
                    .flex_col()
                    .child(content(window, cx))
                    .child(buttons([close_button(cx)]).mt(px(16.0))),
            )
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

/// Lets the user choose a program for a field.
fn pick_program(field: &Entity<InputState>, prompt: &'static str, window: &Window, cx: &App) {
    let program = pick_path(Pick::Program, prompt, cx);
    let field = field.downgrade();
    window
        .spawn(cx, async move |cx| {
            let program = program.await?;
            // Fails only when the dialog is gone.
            let _ = field.update_in(cx, |field, window, cx| {
                field.set_value(program, window, cx);
                cx.emit(InputEvent::Change);
            });
            Some(())
        })
        .detach();
}
