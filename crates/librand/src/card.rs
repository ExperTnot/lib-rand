//! A media card: the thumbnail with the title over it, a type and size badge and a ⋯
//! button. The grid and the feed draw the same cards.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, Bounds, Context, CursorStyle, ElementId, FontWeight, MouseButton, MouseDownEvent,
    MouseUpEvent, ObjectFit, Pixels, RenderImage, Role, SharedString, TestSupportExt as _, black,
    component::{h_flex, v_flex},
    div, img, linear_color_stop, linear_gradient, point,
    prelude::*,
    px, relative, rgba, white,
};
use librand_core::{Kind, MediaItem};

use crate::{
    deck::{Deck, DeckEvent},
    format::{Roots, extension, file_size, play_time},
    icons::Icon,
    images::Fit,
    theme::palette,
    ui::{self, Usable},
};

const RADIUS: f32 = 8.0;
/// Narrower cards have one title line, no folder and no size in the badge.
const SMALL: f32 = 200.0;
/// Narrower cards have no badge and a smaller ⋯.
const TINY: f32 = 130.0;
/// The icon in the place of a picture is not bigger than this.
const GLYPH: f32 = 56.0;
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

/// An item that was removed from the library while its card is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    /// Only here so far: it can be brought back.
    Undoable,
    Final,
}

pub struct Card<'a> {
    pub index: usize,
    pub item: &'a MediaItem,
    pub roots: &'a Roots,
    /// Place of the thumbnail in the view; the selection ring is drawn around it.
    pub bounds: Bounds<Pixels>,
    pub image: Option<Arc<RenderImage>>,
    /// How long it plays, in seconds.
    pub length: Option<f64>,
    pub fit: Fit,
    pub details: Details,
    pub selected: bool,
    pub gone: Option<Gone>,
}

/// `MP4`, or the kind of file when its name does not tell.
#[must_use]
pub fn type_name(item: &MediaItem) -> String {
    match extension(&item.path) {
        extension if !extension.is_empty() => extension,
        _ if item.kind == Kind::Video => "VIDEO".to_owned(),
        _ => "AUDIO".to_owned(),
    }
}

/// The id of a card, for tests.
#[must_use]
pub fn card_id(index: usize) -> ElementId {
    ("card", index).into()
}

/// What a card shows once its item was removed.
fn removed(gone: Gone, cx: &Context<Deck>) -> impl IntoElement + use<> {
    let p = palette(cx);
    let undo = (gone == Gone::Undoable).then(|| {
        ui::push("undo", "Undo", Usable::Yes, cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DeckEvent::Undo)))
    });
    v_flex()
        .absolute()
        .inset_0()
        .rounded(px(RADIUS))
        .bg(p.hover)
        .overflow_hidden()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .p(px(4.0))
        .child(
            div()
                .text_center()
                .text_color(p.muted)
                .child("Removed from the library"),
        )
        .children(undo)
}

impl Card<'_> {
    pub fn render(self, cx: &mut Context<Deck>) -> AnyElement {
        let p = palette(cx);
        let Self {
            index,
            item,
            bounds,
            selected,
            ..
        } = self;
        let group = SharedString::from(format!("card-{index}"));
        let card = div()
            .id(card_id(index))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(match self.gone {
                None => SharedString::from(Arc::clone(&item.title)),
                Some(_) => format!("{}, removed from the library", item.title).into(),
            })
            .aria_selected(selected)
            .group(group.clone())
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .cursor(CursorStyle::PointingHand)
            .map(|card| {
                let ring = |margin: f32| {
                    div()
                        .absolute()
                        .inset(px(-margin))
                        .rounded(px(RADIUS + margin))
                };
                if selected {
                    card.child(ring(3.0).bg(p.accent_soft))
                        .child(ring(2.0).bg(p.accent))
                } else {
                    let ring = ring(2.0).bg(p.edge).invisible();
                    card.child(ring.group_hover(group.clone(), Styled::visible))
                }
            })
            .map(|card| match self.gone {
                Some(gone) => card.child(removed(gone, cx)),
                None => card
                    .child(self.picture(cx))
                    .child(self.text(cx))
                    .children(self.badge(&group))
                    .child(self.more_button(&group, cx)),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |deck, event, window, cx| deck.press(index, event, window, cx)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |deck, event: &MouseUpEvent, _, cx| {
                    deck.open_menu(index, event.position, cx);
                }),
            )
            .tooltip(ui::tooltip_text(SharedString::from(Arc::clone(&item.path))));
        #[cfg(not(windows))]
        let card = native_drag::offer_file(card, item);
        card.into_any_element()
    }

    fn width(&self) -> f32 {
        self.bounds.size.width.into()
    }

    fn picture(&self, cx: &Context<Deck>) -> AnyElement {
        let base = div().absolute().inset_0().rounded(px(RADIUS));
        let Some(image) = &self.image else {
            return base
                .overflow_hidden()
                .child(self.placeholder(cx))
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
            (palette(cx).hover, ObjectFit::Cover)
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

    /// Shown instead of a picture: what kind of file it is.
    fn placeholder(&self, cx: &Context<Deck>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let glyph = match self.item.kind {
            Kind::Video => Icon::Video,
            Kind::Audio => Icon::Audio,
        };
        let height = f32::from(self.bounds.size.height).max(self.width() * 9.0 / 16.0);
        div()
            .size_full()
            .rounded(px(RADIUS))
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .child(ui::icon(
                glyph,
                (height * 0.296).min(GLYPH),
                p.text.opacity(0.5),
            ))
    }

    /// Title, folder and length, on a dark shade that rises from the bottom of a picture.
    fn text(&self, cx: &Context<Deck>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let on_picture = self.image.is_some();
        let (title_color, folder_color) = if on_picture {
            (white(), white().opacity(0.85))
        } else {
            (p.text, p.muted)
        };
        let small = self.width() < SMALL;
        let (title_size, line, lines) = if small {
            (12.0, 16.0, 1)
        } else {
            (13.0, 17.0, 2)
        };
        let shade = |from: f32, to: f32| {
            linear_gradient(
                180.0,
                linear_color_stop(black().opacity(from), 0.0),
                linear_color_stop(black().opacity(to), 1.0),
            )
        };
        let length = self.length.filter(|_| self.width() >= TINY).map(|seconds| {
            div()
                .flex_shrink_0()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(title_color)
                .child(play_time(seconds))
        });
        // Beside the folder, or beside the title where there is no folder.
        let (beside_title, below) = if small {
            (length, None)
        } else {
            (None, length)
        };
        let folder = (!small)
            .then(|| self.roots.folder_of(&self.item.path))
            .filter(|folder| !folder.is_empty());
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
            .when(on_picture, |text| {
                let part = || div().absolute().left_0().right_0();
                text.child(part().top_0().h(relative(0.45)).bg(shade(0.0, 0.55)))
                    .child(
                        part()
                            .bottom_0()
                            .h(relative(0.55))
                            .rounded_b(px(RADIUS))
                            .bg(shade(0.55, 0.85)),
                    )
            })
            .child(
                h_flex()
                    .relative()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(title_size))
                            .line_height(px(line))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(title_color)
                            .line_clamp(lines)
                            .text_ellipsis()
                            .child(SharedString::from(Arc::clone(&self.item.title))),
                    )
                    .children(beside_title),
            )
            .when(folder.is_some() || below.is_some(), |text| {
                text.child(
                    h_flex()
                        .relative()
                        .mt(px(1.0))
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(folder_color)
                                .truncate()
                                .children(folder),
                        )
                        .children(below),
                )
            })
    }

    fn badge(&self, group: &SharedString) -> Option<impl IntoElement + use<>> {
        if self.width() < TINY || self.details == Details::Never {
            return None;
        }
        let item = self.item;
        let kind = type_name(item);
        let size = (self.width() >= SMALL).then(|| file_size(item.size.max(0).unsigned_abs()));
        let hidden = self.details == Details::Hover && !self.selected;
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
                .rounded(px(4.0))
                .bg(rgba(0x0a0b_0ebf))
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(white())
                .when(hidden, |badge| {
                    badge.invisible().group_hover(group, Styled::visible)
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

    fn more_button(
        &self,
        group: &SharedString,
        cx: &mut Context<Deck>,
    ) -> impl IntoElement + use<> {
        let index = self.index;
        let size = if self.width() < TINY { 24.0 } else { 28.0 };
        h_flex()
            .id("more")
            .test_support()
            .role(Role::Button)
            .aria_label("More actions")
            .absolute()
            .top(px(4.0))
            .left(self.bounds.size.width - px(4.0 + size))
            .size(px(size))
            .rounded(px(6.0))
            .justify_center()
            .bg(rgba(0x0a0b_0ebf))
            .hover(|button| button.bg(rgba(0x0a0b_0ee6)))
            .when(!self.selected, |button| {
                button
                    .invisible()
                    .group_hover(group.clone(), Styled::visible)
            })
            .child(ui::icon(Icon::More, 16.0, white()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |deck, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let at = event.position + point(px(-size / 2.0), px(size / 2.0));
                    deck.open_more(index, at, cx);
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
                .bg(p.hover)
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
