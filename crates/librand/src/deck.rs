//! What the grid and the feed have in common: scrolling, the pointer, and the empty note.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, MouseButton,
    MouseMoveEvent, Pixels, Point, RenderImage, ScrollHandle, TestSupportExt as _, Window, div,
    point, prelude::*, px,
};
use librand_core::MediaItem;

use crate::{
    actions::CARDS,
    card::{CardHost, Details},
    images::{Fit, Images, Target},
    theme::palette,
    ui::{self, EmptyNote, empty_state},
};

/// The pointer has to move this far with the button down before a drag starts.
const DRAG_DISTANCE: f32 = 10.0;

/// What a view tells the main window.
#[derive(Debug, Clone)]
pub enum DeckEvent {
    Play(MediaItem),
    /// Show the menu of a card at this place of the window.
    Menu(MediaItem, Point<Pixels>),
    CopyPath(MediaItem),
    /// The pointer drags the card.
    Drag(MediaItem),
    /// The button under the empty note was clicked.
    EmptyAction,
}

pub struct Deck {
    pub focus: FocusHandle,
    pub images: Entity<Images>,
    pub details: Details,
    pub empty: Option<EmptyNote>,
    pub scroll: ScrollHandle,
    /// Where the view was drawn last.
    area: Rc<Cell<Bounds<Pixels>>>,
    press: Option<(usize, Point<Pixels>)>,
}

impl Deck {
    pub fn new<V: 'static>(images: &Entity<Images>, details: Details, cx: &mut Context<V>) -> Self {
        cx.observe(images, |_, _, cx| cx.notify()).detach();
        Self {
            focus: cx.focus_handle(),
            images: images.clone(),
            details,
            empty: None,
            scroll: ScrollHandle::new(),
            area: Rc::default(),
            press: None,
        }
    }

    /// Distance of the visible part from the top of the content.
    #[must_use]
    pub fn top(&self) -> f64 {
        f64::from(-self.scroll.offset().y).max(0.0)
    }

    pub fn set_top(&self, top: f64) {
        self.scroll
            .set_offset(point(px(0.0), px(-(top.max(0.0).round() as f32))));
    }

    /// Where a place of the content is in the window.
    #[must_use]
    pub fn in_window(&self, place: Point<Pixels>) -> Point<Pixels> {
        self.area.get().origin + place + point(px(0.0), self.scroll.offset().y)
    }

    pub fn press(&mut self, index: usize, at: Point<Pixels>) {
        self.press = Some((index, at));
    }

    /// The card that a drag starts with, once the pointer has moved far enough.
    pub fn dragged(&mut self, event: &MouseMoveEvent) -> Option<usize> {
        let (index, from) = self.press?;
        if event.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            return None;
        }
        let moved = event.position - from;
        if moved.x.abs() + moved.y.abs() < px(DRAG_DISTANCE) {
            return None;
        }
        self.press = None;
        Some(index)
    }

    /// The thumbnail for a card, as far as it is there.
    pub fn picture(
        &self,
        item: &MediaItem,
        bounds: Bounds<Pixels>,
        fit: Fit,
        window: &Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let size = bounds.size.to_device_pixels(window.scale_factor());
        let target = Target::new(size, fit);
        self.images
            .update(cx, |images, cx| images.show(item, target, cx))
    }

    /// The frame of a view: focus, the empty note or the cards made by `cards` once the
    /// size of the view is known.
    pub fn frame<V: CardHost + EventEmitter<DeckEvent>>(
        &self,
        id: &'static str,
        cards: impl FnOnce(&mut V, Bounds<Pixels>, &mut Window, &mut Context<V>) -> AnyElement + 'static,
        cx: &mut Context<V>,
    ) -> gpui_kit::Div {
        let frame = div()
            .size_full()
            .key_context(CARDS)
            .track_focus(&self.focus)
            .bg(palette(cx).bg);
        if let Some(note) = &self.empty {
            let clicked = cx.listener(|_, _, _, cx| cx.emit(DeckEvent::EmptyAction));
            return frame.child(empty_state(note, clicked, cx));
        }
        let view = cx.entity();
        let area = Rc::clone(&self.area);
        frame.child(
            div().id(id).test_support().size_full().child(
                gpui_kit::canvas(
                    move |bounds, window, cx| {
                        area.set(bounds);
                        let mut content =
                            view.update(cx, |view, cx| cards(view, bounds, window, cx));
                        content.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                        content
                    },
                    |_, mut content, window, cx| content.paint(window, cx),
                )
                .size_full(),
            ),
        )
    }

    /// A scrolling area with content of the given height.
    pub fn scroller(&self, height: f64, cards: Vec<AnyElement>, cx: &App) -> AnyElement {
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(height as f32))
                            .children(cards),
                    ),
            )
            .child(ui::scrollbar(&self.scroll, cx))
            .into_any_element()
    }
}
