//! Small building blocks shared by the toolbar, the views and the dialogs.

use gpui_kit::{
    App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, Pixels, ScrollHandle, SharedString,
    Svg, TestSupportExt as _, Window,
    base::Scrollbar,
    component::{
        Disableable as _, Icon as KitIcon, Sizable as _,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
    },
    div,
    prelude::*,
    px, svg,
};

use crate::{
    icons::Icon,
    theme::{Palette, TEXT, palette},
};

/// Height of the controls in the toolbar.
pub const BAR_CONTROL: f32 = 32.0;
/// Height of buttons and fields in dialogs.
pub const CONTROL: f32 = 30.0;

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
        .px(px(14.0))
        .text_size(px(TEXT))
        .disabled(!usable.yes())
        .when(!usable.yes(), |button| {
            button.bg(p.bg).border_color(p.border).text_color(p.faint)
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
        .px(px(17.0))
        .text_size(px(TEXT))
        .font_weight(FontWeight::SEMIBOLD)
        .disabled(!usable.yes())
        .when(!usable.yes(), |button| {
            button.bg(p.border).text_color(p.faint)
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
        p.muted.opacity(0.4)
    };
    Button::new(id)
        .custom(flat(&p, cx))
        .bg(p.hover.opacity(0.0))
        .size(px(BAR_CONTROL))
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
        .h(px(BAR_CONTROL))
        .rounded(px(7.0))
        .text_size(px(TEXT))
        .disabled(!usable.yes());
    if usable.yes() {
        button
    } else {
        button.text_color(p.faint)
    }
}

/// What an empty view shows instead of cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyNote {
    pub icon: Icon,
    pub title: SharedString,
    pub text: SharedString,
    pub button: Option<SharedString>,
}

/// Centred icon, title and text, with a button for the next step.
pub fn empty_state(
    note: &EmptyNote,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let p = palette(cx);
    let spring = |grow: f32| {
        let mut spring = div().min_h_0();
        spring.style().flex_grow = Some(grow);
        spring
    };
    div()
        .id("empty-state")
        .test_support()
        .size_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .child(spring(1.0))
        .child(icon(note.icon, 48.0, p.faint))
        .child(
            div()
                .mt(px(13.0))
                .text_size(px(18.0))
                .line_height(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .child(note.title.clone()),
        )
        .child(
            div()
                .mt(px(8.0))
                .max_w(px(380.0))
                .text_center()
                .text_color(p.muted)
                .child(note.text.clone()),
        )
        .children(note.button.clone().map(|label| {
            primary("empty-action", label, Usable::Yes, cx)
                .mt(px(16.0))
                .min_w(px(140.0))
                .on_click(on_click)
        }))
        .child(spring(2.0))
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

/// A thin vertical line between groups of controls.
#[must_use]
pub fn separator(height: Pixels, cx: &App) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .w(px(1.0))
        .h(height)
        .bg(palette(cx).border)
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
                    .bg(p.border_strong)
                    .width(px(6.0))
                    .inset(px(2.0))
                    .radius(px(3.0))
            })
    })
}
