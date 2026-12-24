//! The view of the cards: it scrolls, selects, draws and passes on what the user does with
//! them. Where the cards are is up to an [`Arrangement`]: a roll or the feed.

use std::collections::{HashMap, HashSet};

use gpui_kit::{
    AnyElement, Bounds, Context, DispatchPhase, Entity, EventEmitter, FocusHandle, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, ScrollHandle,
    TestSupportExt as _, Window, div, point, prelude::*, px,
};
use librand_core::MediaItem;

use crate::{
    actions::{CARDS, CopyPath, Direction, Play, Select, SelectFirst, SelectLast, ShowMenu},
    card::{Card, Details, Gone},
    feed::Feed,
    format::Roots,
    grid::Page,
    images::{Fit, Images, Target},
    theme::palette,
    ui,
};

/// Around the cards.
pub const PAD: f64 = 8.0;
/// The pointer has to move this far with the button down before a drag starts.
const DRAG_DISTANCE: f32 = 10.0;

/// Cards that have their places. A card is named by its index.
pub trait Arrangement {
    fn count(&self) -> usize;
    fn item(&self, index: usize) -> &MediaItem;
    /// Where a card is in the content.
    fn bounds(&self, index: usize) -> Bounds<Pixels>;
    /// Height of the content, padding included.
    fn height(&self) -> f64;
    /// The cards to draw when the content is scrolled to `top`, the most urgent first.
    fn live(&self, top: f64) -> Vec<usize>;
    /// The card next to another one, or that card itself at the edge.
    fn neighbour(&self, index: usize, direction: Direction) -> usize;
    fn selected(&self) -> Option<usize>;
    fn select(&mut self, index: Option<usize>);
}

/// How far beyond the view the feed builds cards, in views.
const NEAR: f32 = 0.25;

pub enum Content {
    Page(Page),
    Feed(Box<Feed>),
}

impl Content {
    fn cards(&self) -> &dyn Arrangement {
        match self {
            Self::Page(page) => page,
            Self::Feed(feed) => &feed.model,
        }
    }

    fn cards_mut(&mut self) -> &mut dyn Arrangement {
        match self {
            Self::Page(page) => page,
            Self::Feed(feed) => &mut feed.model,
        }
    }
}

/// What the main window has to do.
#[derive(Debug, Clone)]
pub enum DeckEvent {
    Play(MediaItem),
    /// Show the menu of a card at this place of the window.
    Menu(MediaItem, Point<Pixels>),
    CopyPath(MediaItem),
    /// Bring the removed item back.
    Undo,
    /// Its ⋯ was pressed: open or close the menu there.
    More(MediaItem, Point<Pixels>),
    /// The pointer drags the card.
    Drag(MediaItem),
    /// The feed was scrolled or got more cards: remember it soon.
    FeedMoved,
}

pub struct Deck {
    pub focus: FocusHandle,
    pub(crate) images: Entity<Images>,
    pub(crate) content: Content,
    scroll: ScrollHandle,
    roots: Roots,
    details: Details,
    /// Where the view was drawn last.
    pub(crate) area: Bounds<Pixels>,
    /// Items whose thumbnails were wanted by the last frame.
    live: HashSet<i64>,
    /// Items that were removed; their cards keep their places.
    gone: HashMap<i64, Gone>,
    /// The card under the pressed button of the mouse, and where that was pressed.
    pressed: Option<(MediaItem, Point<Pixels>)>,
    /// The item whose card took the last press of the mouse, and the press before it.
    /// `None` when that press was for something else, such as a menu above the card.
    last_press: Option<i64>,
    press_before: Option<i64>,
}

impl EventEmitter<DeckEvent> for Deck {}

impl Deck {
    pub fn new(
        images: &Entity<Images>,
        roots: Roots,
        details: Details,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(images, |_, _, cx| cx.notify()).detach();
        cx.subscribe(images, |this, _, measured, cx| {
            this.on_measured(*measured, cx);
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            images: images.clone(),
            content: Content::Page(Page::default()),
            scroll: ScrollHandle::new(),
            roots,
            details,
            area: Bounds::default(),
            live: HashSet::new(),
            gone: HashMap::new(),
            pressed: None,
            last_press: None,
            press_before: None,
        }
    }

    pub fn set_roots(&mut self, roots: Roots, cx: &mut Context<Self>) {
        self.roots = roots;
        cx.notify();
    }

    pub fn set_details(&mut self, details: Details, cx: &mut Context<Self>) {
        self.details = details;
        cx.notify();
    }

    /// Shows the cards of a roll.
    pub fn show_page(&mut self, items: Vec<MediaItem>, cx: &mut Context<Self>) {
        let page = Page::new(items, self.area.size);
        self.show(Content::Page(page), cx);
    }

    /// Shows nothing until something else is shown.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.show(Content::Page(Page::default()), cx);
    }

    pub(crate) fn show(&mut self, content: Content, cx: &mut Context<Self>) {
        self.content = content;
        self.gone.retain(|_, gone| *gone == Gone::Undoable);
        self.set_top(0.0);
        self.images.update(cx, |images, cx| {
            images.stop_measuring();
            if self.content.cards().count() == 0 {
                self.live.clear();
                images.keep(&self.live, cx);
            }
        });
        cx.notify();
    }

    /// Distance of the visible part from the top of the content.
    #[must_use]
    pub fn top(&self) -> f64 {
        f64::from(-self.scroll.offset().y).max(0.0)
    }

    pub(crate) fn set_top(&self, top: f64) {
        self.scroll
            .set_offset(point(px(0.0), px(-(top.max(0.0).round() as f32))));
    }

    /// Scrolls by a screen.
    pub fn scroll_page(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let screen = f64::from(self.area.size.height);
        let by = if direction == Direction::Up {
            -screen
        } else {
            screen
        };
        let end = f64::from(self.scroll.max_offset().y);
        self.set_top((self.top() + by).min(end));
        cx.notify();
    }

    /// How many of the cards are still in the library.
    #[must_use]
    pub fn count(&self) -> usize {
        let cards = self.content.cards();
        let gone = |index: &usize| self.gone.get(&cards.item(*index).id) == Some(&Gone::Final);
        (0..cards.count()).filter(|index| !gone(index)).count()
    }

    /// Shows that an item was removed, or that it is back.
    pub fn mark_gone(&mut self, id: i64, gone: Option<Gone>, cx: &mut Context<Self>) {
        match gone {
            Some(gone) => self.gone.insert(id, gone),
            None => self.gone.remove(&id),
        };
        cx.notify();
    }

    // ---- selection

    #[must_use]
    pub fn has_selection(&self) -> bool {
        self.content.cards().selected().is_some()
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.content.cards_mut().select(None);
        cx.notify();
    }

    /// Selects a card and scrolls until all of it is in sight.
    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let (top, height) = (self.top(), f64::from(self.area.size.height));
        let cards = self.content.cards_mut();
        if index >= cards.count() {
            return;
        }
        cards.select(Some(index));
        let place = cards.bounds(index);
        let start = f64::from(place.top()) - PAD;
        let end = f64::from(place.bottom()) + PAD;
        if start < top {
            self.set_top(start);
        } else if end > top + height {
            self.set_top(start.min(end - height));
        }
        cx.notify();
    }

    fn step(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let cards = self.content.cards();
        let next = cards
            .selected()
            .map_or(0, |index| cards.neighbour(index, direction));
        self.select(next, cx);
    }

    /// Passes on what to do with the selected card, unless its item was removed.
    fn emit_selected(&self, event: impl FnOnce(MediaItem) -> DeckEvent, cx: &mut Context<Self>) {
        let cards = self.content.cards();
        if let Some(item) = cards.selected().map(|index| cards.item(index))
            && !self.gone.contains_key(&item.id)
        {
            cx.emit(event(item.clone()));
        }
    }

    /// Plays the selected card, or brings its item back.
    fn play_selected(&self, cx: &mut Context<Self>) {
        let cards = self.content.cards();
        let id = cards.selected().map(|index| cards.item(index).id);
        if id.and_then(|id| self.gone.get(&id)) == Some(&Gone::Undoable) {
            cx.emit(DeckEvent::Undo);
        } else {
            self.emit_selected(DeckEvent::Play, cx);
        }
    }

    fn menu_of_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.content.cards().selected() {
            self.select(index, cx);
            let middle = self.content.cards().bounds(index).center();
            let at = self.area.origin + middle + self.scroll.offset();
            self.emit_selected(|item| DeckEvent::Menu(item, at), cx);
        }
    }

    // ---- pointer

    /// Selects a card that the pointer is on. `None` when its item was removed.
    fn pick(&mut self, index: usize, cx: &mut Context<Self>) -> Option<MediaItem> {
        let cards = self.content.cards_mut();
        if index >= cards.count() {
            return None;
        }
        cards.select(Some(index));
        cx.notify();
        let item = cards.item(index).clone();
        (!self.gone.contains_key(&item.id)).then_some(item)
    }

    pub fn press(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Some(item) = self.pick(index, cx) else {
            return;
        };
        self.last_press = Some(item.id);
        // The first click may have closed something above the card.
        if event.click_count == 2 && self.press_before == Some(item.id) {
            cx.emit(DeckEvent::Play(item));
        } else {
            self.pressed = Some((item, event.position));
        }
    }

    pub fn open_menu(&mut self, index: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(item) = self.pick(index, cx) {
            cx.emit(DeckEvent::Menu(item, at));
        }
    }

    pub fn open_more(&mut self, index: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(item) = self.pick(index, cx) {
            cx.emit(DeckEvent::More(item, at));
        }
    }

    /// Starts a drag once the pointer has moved far enough with the button down.
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((item, from)) = self.pressed.take() else {
            return;
        };
        let moved = event.position - from;
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if moved.x.abs() + moved.y.abs() < px(DRAG_DISTANCE) {
            self.pressed = Some((item, from));
        } else {
            cx.emit(DeckEvent::Drag(item));
        }
    }

    // ---- drawing

    /// The cards near the screen, now that the size of the view is known.
    fn draw(
        &mut self,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.area = area;
        let fit = match &mut self.content {
            Content::Page(page) => {
                page.set_view(area.size);
                Fit::Cover
            }
            Content::Feed(_) => {
                self.fit_feed(window, cx);
                Fit::Contain
            }
        };
        let cards = self.content.cards();
        let shown = cards.live(self.top());
        let live = shown.iter().map(|index| cards.item(*index).id).collect();
        if live != self.live {
            self.images.update(cx, |images, cx| images.keep(&live, cx));
            self.live = live;
        }
        // The feed fetches pictures from further away than it builds cards. A roll is small.
        let margin = area.size.height * NEAR;
        let top = px(self.top() as f32);
        let (from, to) = (top - margin, top + area.size.height + margin);
        let is_feed = matches!(self.content, Content::Feed(_));
        let too_far = |card: &Bounds<Pixels>| is_feed && (card.bottom() < from || card.top() > to);
        let drawn = shown.into_iter().filter_map(|index| {
            let (item, bounds) = (cards.item(index), cards.bounds(index));
            let size = bounds.size.to_device_pixels(window.scale_factor());
            let target = Target::new(size, fit);
            let (image, length) = self.images.update(cx, |images, cx| {
                (images.show(item, target, cx), images.length(item, cx))
            });
            if too_far(&bounds) {
                return None;
            }
            let card = Card {
                index,
                item,
                roots: &self.roots,
                bounds,
                image,
                length,
                fit,
                details: self.details,
                selected: cards.selected() == Some(index),
                gone: self.gone.get(&item.id).copied(),
            };
            Some(card.render(cx))
        });
        let content = div()
            .relative()
            .w_full()
            .h(px(cards.height() as f32))
            .children(drawn.collect::<Vec<_>>());
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(content),
            )
            .child(ui::scrollbar(&self.scroll, cx))
            .into_any_element()
    }
}

impl Render for Deck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = match self.content {
            Content::Page(_) => "grid",
            Content::Feed(_) => "feed",
        };
        let deck = cx.entity();
        let pressed = deck.downgrade();
        let cards = gpui_kit::canvas(
            move |area, window, cx| {
                let mut cards = deck.update(cx, |deck, cx| deck.draw(area, window, cx));
                cards.prepaint_as_root(area.origin, area.size.into(), window, cx);
                cards
            },
            move |_, mut cards, window, cx| {
                // Before the cards and whatever is above them get the press.
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        // Fails only when the window is gone.
                        let _ = pressed.update(cx, |deck, _| {
                            deck.press_before = deck.last_press.take();
                        });
                    }
                });
                cards.paint(window, cx);
            },
        );
        div()
            .size_full()
            .key_context(CARDS)
            .track_focus(&self.focus)
            .bg(palette(cx).bg)
            .on_action(cx.listener(|this, Select(direction), _, cx| this.step(*direction, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.select(0, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                this.select(this.content.cards().count().saturating_sub(1), cx);
            }))
            .on_action(cx.listener(|this, _: &Play, _, cx| this.play_selected(cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| {
                this.emit_selected(DeckEvent::CopyPath, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowMenu, _, cx| this.menu_of_selected(cx)))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(
                div()
                    .id(id)
                    .test_support()
                    .size_full()
                    .child(cards.size_full()),
            )
    }
}
