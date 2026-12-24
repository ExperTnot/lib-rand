//! Small building blocks shared by the toolbar, the views and the dialogs.

use gpui_kit::{
    App, Div, ElementId, FontWeight, Hsla, ScrollHandle, SharedString, Svg, Window,
    base::Scrollbar,
    component::{
        Disableable as _, Icon as KitIcon, Sizable as _,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
        h_flex,
    },
    div,
    prelude::*,
    px, svg,
};

use crate::{
    icons::Icon,
    theme::{Palette, TEXT, palette},
};

/// Height of buttons and fields.
pub const CONTROL: f32 = 32.0;
/// Strength of a control that cannot be used.
const DISABLED: f32 = 0.45;

/// Whether a control can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Usable {
    Yes,
    No,
}

impl From<bool> for Usable {
    fn from(usable: bool) -> Self {
        if usable { Self::Yes } else { Self::No }
    }
}

impl Usable {
    #[must_use]
    pub fn yes(self) -> bool {
        self == Self::Yes
    }
}

/// An icon drawn in one colour.
#[must_use]
pub fn icon(icon: Icon, size: f32, color: Hsla) -> Svg {
    svg()
        .path(icon.path())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

/// An icon for a component of the library, which sets its size.
#[must_use]
pub fn kit_icon(icon: Icon, size: f32, color: Hsla) -> KitIcon {
    KitIcon::from(icon).with_size(px(size)).text_color(color)
}

/// An ordinary button of a dialog.
#[must_use]
pub fn push(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    usable: Usable,
    cx: &App,
) -> Button {
    let p = palette(cx);
    Button::new(id)
        .label(label)
        .h(px(CONTROL))
        .px(px(12.0))
        .text_size(px(TEXT))
        .disabled(!usable.yes())
        .when(!usable.yes(), |button| {
            button
                .bg(p.surface)
                .border_color(p.edge)
                .text_color(p.text)
                .opacity(DISABLED)
        })
}

/// The button for what a dialog or an empty view is about.
#[must_use]
pub fn primary(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    usable: Usable,
    cx: &App,
) -> Button {
    let p = palette(cx);
    Button::new(id)
        .primary()
        .label(label)
        .h(px(CONTROL))
        .px(px(16.0))
        .text_size(px(TEXT))
        .font_weight(FontWeight::SEMIBOLD)
        .disabled(!usable.yes())
        .when(!usable.yes(), |button| {
            button
                .bg(p.accent_fill)
                .text_color(p.on_accent)
                .opacity(DISABLED)
        })
}

/// The colours of a borderless button on the toolbar.
fn flat(p: &Palette, cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(p.hover.opacity(0.0))
        .foreground(p.muted)
        .hover(p.hover)
        .hover_foreground(p.text)
        .active(p.pressed)
}

/// A square toolbar button with only an icon. The tooltip is also its name for screen
/// readers.
#[must_use]
pub fn tool(
    id: impl Into<ElementId>,
    picture: Icon,
    tooltip: impl Into<SharedString>,
    usable: Usable,
    cx: &App,
) -> Button {
    let p = palette(cx);
    let color = if usable.yes() {
        p.muted
    } else {
        p.muted.opacity(DISABLED)
    };
    Button::new(id)
        .custom(flat(&p, cx))
        .bg(p.hover.opacity(0.0))
        .size(px(CONTROL))
        .rounded(px(7.0))
        .icon(kit_icon(picture, 16.0, color))
        .tooltip(tooltip)
        .disabled(!usable.yes())
}

/// A toolbar button with a text.
#[must_use]
pub fn text_tool(id: impl Into<ElementId>, usable: Usable, cx: &App) -> Button {
    let p = palette(cx);
    let button = Button::new(id)
        .custom(flat(&p, cx))
        .bg(p.hover.opacity(0.0))
        .h(px(CONTROL))
        .rounded(px(7.0))
        .text_size(px(TEXT))
        .disabled(!usable.yes());
    if usable.yes() {
        button
    } else {
        button.text_color(p.muted.opacity(DISABLED))
    }
}

/// A borderless button for what is there on every row of a list.
#[must_use]
pub fn quiet(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    text_tool(id, Usable::Yes, cx)
        .label(label)
        .px(px(10.0))
        // Its text ends nearly where the outline of the other controls does.
        .mr(px(-6.0))
}

/// One of a few choices that stand side by side in a [`choices`] frame.
#[must_use]
pub fn choice(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    text_tool(id, Usable::Yes, cx)
        .label(label)
        .h(px(CONTROL - 6.0))
        .px(px(10.0))
        .rounded(px(4.0))
        .toggled(false)
}

/// Marks the [`choice`] that counts now.
#[must_use]
pub fn chosen(choice: Button, cx: &App) -> Button {
    let p = palette(cx);
    choice.toggled(true).bg(p.accent_soft).text_color(p.accent)
}

/// The frame around a few choices.
#[must_use]
pub fn choices(cx: &App) -> Div {
    let p = palette(cx);
    h_flex()
        .h(px(CONTROL))
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(p.edge)
        .bg(p.bg)
}

/// Lines of text in a tooltip that keeps to a readable width.
pub fn tooltip_text(
    text: SharedString,
) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |window, cx| {
        let text = text.clone();
        gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
            div()
                .max_w(px(480.0))
                .py(px(3.0))
                .text_size(px(12.0))
                .child(text.clone())
        })
        .build(window, cx)
    }
}

/// Width of the scroll bar; views leave this much room for it at their right edge.
pub const SCROLLBAR: f32 = 10.0;

/// The scroll bar of an area, to be put beside the area in a `relative` parent.
#[must_use]
pub fn scrollbar(scroll: &ScrollHandle, cx: &App) -> Scrollbar {
    let p = palette(cx);
    Scrollbar::vertical(scroll).styles(|styles| {
        styles
            .track(|track| track.width(px(SCROLLBAR)))
            .thumb(|thumb| {
                thumb
                    .bg(p.edge.opacity(0.6))
                    .width(px(6.0))
                    .inset(px(2.0))
                    .radius(px(3.0))
            })
    })
}
