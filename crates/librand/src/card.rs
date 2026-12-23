//! A media card: the thumbnail with the title over it, a type and size badge and a ⋯
//! button. The grid and the feed draw the same cards.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, Bounds, Context, CursorStyle, ElementId, FontWeight, MouseButton, MouseDownEvent,
    ObjectFit, Pixels, Point, Render, RenderImage, Role, SharedString, TestSupportExt as _, Window,
    black, div, hsla, img, linear_color_stop, linear_gradient, point, prelude::*, px, relative,
    rgba, white,
};
use librand_core::{Kind, MediaItem};

use crate::{
    format::{card_meta, extension, file_size, path_hue},
    icons::Icon,
    images::Fit,
    theme::palette,
    ui,
};

const RADIUS: f32 = 8.0;
/// Narrower cards have one title line, no folder and no size in the badge.
const SMALL: f32 = 200.0;
/// Narrower cards have no badge and a smaller ⋯.
const TINY: f32 = 130.0;
/// Pictures whose shape is this close to the box fill it instead of being letterboxed.
const COVER_TOLERANCE: f32 = 0.02;

/// When a card shows its file type and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Details {
    #[default]
    Hover,
    Always,
    Never,
}

impl Details {
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        match key {
            "always" => Self::Always,
            "never" => Self::Never,
            _ => Self::Hover,
        }
    }
}

/// An item with the text of its folder line.
#[derive(Debug, Clone)]
pub struct Shown {
    pub item: MediaItem,
    pub folder: SharedString,
}

/// What the user does with a card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CardInput {
    /// Pressed at this position; the start of a click or a drag.
    Press(Point<Pixels>),
    /// Asked for the menu, to be shown at this position.
    Menu(Point<Pixels>),
    /// Double-clicked.
    Open,
}

/// A view with cards.
pub trait CardHost: Render + Sized {
    fn on_card(
        &mut self,
        index: usize,
        input: CardInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}

/// Whether the card is the selected one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Selected,
    Plain,
}

impl From<bool> for Mark {
    fn from(selected: bool) -> Self {
        if selected {
            Self::Selected
        } else {
            Self::Plain
        }
    }
}

pub struct Card<'a> {
    pub index: usize,
    pub shown: &'a Shown,
    /// Place of the thumbnail in the view; the selection ring is drawn around it.
    pub bounds: Bounds<Pixels>,
    pub image: Option<Arc<RenderImage>>,
    pub fit: Fit,
    pub details: Details,
    pub mark: Mark,
}

/// The id of a card, for tests.
#[must_use]
pub fn card_id(index: usize) -> ElementId {
    ("card", index).into()
}

impl Card<'_> {
    pub fn render<V: CardHost>(self, cx: &mut Context<V>) -> AnyElement {
        let p = palette(cx);
        let Self {
            index,
            shown,
            bounds,
            mark,
            ..
        } = self;
        let item = &shown.item;
        let group = SharedString::from(format!("card-{index}"));
        let selected = mark == Mark::Selected;
        let tooltip = SharedString::from(format!(
            "{}\n{}\n{}\nDouble-click to play · drag into a player",
            item.title,
            item.path,
            card_meta(item)
        ));
        let card = div()
            .id(card_id(index))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(Arc::clone(&item.title)))
            .aria_selected(selected)
            .group(group.clone())
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .cursor(CursorStyle::PointingHand)
            .when(selected, |card| {
                let ring = |margin: f32| {
                    div()
                        .absolute()
                        .inset(px(-margin))
                        .rounded(px(RADIUS + margin))
                };
                card.child(ring(3.0).bg(p.accent_soft))
                    .child(ring(2.0).bg(p.accent))
            })
            .child(self.picture(cx))
            .child(self.text())
            .children(self.badge(&group))
            .child(self.more_button(&group, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let input = if event.click_count == 2 {
                        CardInput::Open
                    } else {
                        CardInput::Press(event.position)
                    };
                    view.on_card(index, input, window, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |view, event: &gpui_kit::MouseUpEvent, window, cx| {
                    view.on_card(index, CardInput::Menu(event.position), window, cx);
                }),
            )
            .tooltip(ui::tooltip_text(tooltip));
        #[cfg(not(windows))]
        let card = native_drag::offer_file(card, item);
        card.into_any_element()
    }

    fn width(&self) -> f32 {
        self.bounds.size.width.into()
    }

    fn picture<V: CardHost>(&self, cx: &Context<V>) -> AnyElement {
        let base = div().absolute().inset_0().rounded(px(RADIUS));
        let Some(image) = &self.image else {
            return base
                .overflow_hidden()
                .child(self.placeholder())
                .into_any_element();
        };
        let size = image.size(0);
        let ratio = size.width.0 as f32 / size.height.0.max(1) as f32;
        let box_ratio = self.bounds.size.width / self.bounds.size.height;
        let letterbox =
            self.fit == Fit::Contain && (ratio / box_ratio - 1.0).abs() > COVER_TOLERANCE;
        let (background, fit) = if letterbox {
            (black(), ObjectFit::Contain)
        } else {
            (palette(cx).card, ObjectFit::Cover)
        };
        base.overflow_hidden()
            .bg(background)
            .child(
                img(Arc::clone(image))
                    .size_full()
                    .rounded(px(RADIUS))
                    .object_fit(fit),
            )
            .into_any_element()
    }

    /// A quiet gradient in a colour made from the path, with the kind of file on it.
    fn placeholder(&self) -> impl IntoElement {
        let item = &self.shown.item;
        let hue = path_hue(&item.path);
        let color = |hue: u32, saturation: f32, lightness: f32| {
            hsla(
                (hue % 360) as f32 / 360.0,
                saturation / 255.0,
                lightness / 255.0,
                1.0,
            )
        };
        let glyph = match item.kind {
            Kind::Video => Icon::Video,
            Kind::Audio => Icon::Audio,
        };
        let height = f32::from(self.bounds.size.height).max(self.width() * 9.0 / 16.0);
        div()
            .size_full()
            .rounded(px(RADIUS))
            .bg(linear_gradient(
                135.0,
                linear_color_stop(color(hue, 52.0, 40.0), 0.0),
                linear_color_stop(color(hue + 28, 58.0, 30.0), 1.0),
            ))
            .flex()
            .items_center()
            .justify_center()
            .child(ui::icon(glyph, height * 0.296, white().opacity(0.42)))
    }

    /// Title and folder on a dark shade that rises from the bottom.
    fn text(&self) -> impl IntoElement {
        let small = self.width() < SMALL;
        let (title_size, line, lines) = if small {
            (12.0, 16.0, 1)
        } else {
            (13.0, 17.0, 2)
        };
        let shade = |from: f32, to: f32| {
            linear_gradient(
                180.0,
                linear_color_stop(black().opacity(from / 255.0), 0.0),
                linear_color_stop(black().opacity(to / 255.0), 1.0),
            )
        };
        let folder = Some(&self.shown.folder).filter(|folder| !small && !folder.is_empty());
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .max_h_full()
            .overflow_hidden()
            .rounded_b(px(RADIUS))
            .pt(px(if small { 16.0 } else { 22.0 }))
            .pb(px(if small { 4.0 } else { 6.0 }))
            .px(px(if small { 6.0 } else { 8.0 }))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .h(relative(0.45))
                    .bg(shade(0.0, 115.0)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(relative(0.55))
                    .rounded_b(px(RADIUS))
                    .bg(shade(115.0, 209.0)),
            )
            .child(
                div()
                    .relative()
                    .text_size(px(title_size))
                    .line_height(px(line))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(white())
                    .line_clamp(lines)
                    .text_ellipsis()
                    .child(SharedString::from(Arc::clone(&self.shown.item.title))),
            )
            .children(folder.map(|folder| {
                div()
                    .relative()
                    .mt(px(1.0))
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(white().opacity(199.0 / 255.0))
                    .truncate()
                    .child(folder.clone())
            }))
    }

    fn badge(&self, group: &SharedString) -> Option<impl IntoElement + use<>> {
        if self.width() < TINY || self.details == Details::Never {
            return None;
        }
        let item = &self.shown.item;
        let kind = match extension(&item.path) {
            extension if !extension.is_empty() => extension,
            _ if item.kind == Kind::Video => "VIDEO".to_owned(),
            _ => "AUDIO".to_owned(),
        };
        let size = (self.width() >= SMALL).then(|| file_size(item.size));
        let hidden = self.details == Details::Hover && self.mark == Mark::Plain;
        let group = group.clone();
        Some(
            div()
                .absolute()
                .left(px(6.0))
                .top(px(6.0))
                .flex()
                .gap(px(5.0))
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(5.0))
                .bg(rgba(0x0a0b_0e9e))
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(white())
                .when(hidden, |badge| {
                    badge
                        .invisible()
                        .group_hover(group, |badge| badge.visible())
                })
                .child(div().font_weight(FontWeight::BOLD).child(kind))
                .children(size.map(|size| {
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(white().opacity(217.0 / 255.0))
                        .child(size)
                })),
        )
    }

    fn more_button<V: CardHost>(
        &self,
        group: &SharedString,
        cx: &mut Context<V>,
    ) -> impl IntoElement + use<V> {
        let index = self.index;
        let size = if self.width() < TINY { 24.0 } else { 28.0 };
        let hidden = self.mark == Mark::Plain;
        let right_edge = self.bounds.size.width;
        div()
            .id("more")
            .test_support()
            .role(Role::Button)
            .aria_label("More actions")
            .absolute()
            .top(px(4.0))
            .left(right_edge - px(4.0 + size))
            .size(px(size))
            .rounded(px(7.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0a0b_0e8c))
            .hover(|button| button.bg(rgba(0x0a0b_0ec8)))
            .when(hidden, |button| {
                button
                    .invisible()
                    .group_hover(group.clone(), |button| button.visible())
            })
            .child(ui::icon(Icon::More, 16.0, white()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let at = event.position + point(px(-size / 2.0), px(size / 2.0));
                    view.on_card(index, CardInput::Menu(at), window, cx);
                }),
            )
    }
}

/// Dragging a card out of the window where the toolkit can hand over files itself.
#[cfg(not(windows))]
mod native_drag {
    use gpui_kit::{
        AppContext as _, Context, ExternalDragPayload, FileDragPaths, IntoElement, Render,
        SharedString, Window, div, prelude::*, px,
    };
    use librand_core::MediaItem;

    use crate::theme::palette;

    /// What the pointer carries while it is still in the window.
    struct Label(SharedString);

    impl Render for Label {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = palette(cx);
            div()
                .max_w(px(260.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(p.card)
                .text_color(p.text)
                .text_size(px(12.0))
                .truncate()
                .child(self.0.clone())
        }
    }

    pub fn offer_file<E: StatefulInteractiveElement>(card: E, item: &MediaItem) -> E {
        card.on_drag(item.clone(), |item, _, _, cx| {
            let title = SharedString::from(std::sync::Arc::clone(&item.title));
            cx.new(|_| Label(title))
        })
        .external_drag_payload::<MediaItem>(|item, _, _| {
            let file = (std::path::PathBuf::from(&*item.path), false);
            Some(ExternalDragPayload::Files(FileDragPaths::new([file])))
        })
    }
}
