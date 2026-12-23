//! The cards of one page of a roll, in the rows and columns that make them biggest in this
//! window. Scrolls only when the window is too small.

use std::collections::HashSet;

use gpui_kit::{
    AnyElement, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Pixels,
    Render, Size, Window, point, prelude::*, px, size,
};
use librand_core::{
    MediaItem,
    layout::{GAP, fit_grid},
};

use crate::{
    actions::{
        CopyPath, Play, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectRight, SelectUp,
        ShowMenu,
    },
    card::{Card, CardHost, CardInput, Details, Mark, Shown},
    deck::{Deck, DeckEvent},
    images::{Fit, Images},
    ui::{EmptyNote, SCROLLBAR},
};

/// Around the cards.
const PAD: f64 = 8.0;

pub struct GridView {
    deck: Deck,
    preset: (u32, u32),
    cards: Vec<Shown>,
    /// Cards on a full page of this roll; a shorter last page keeps their size.
    slots: usize,
    selected: Option<usize>,
    /// Columns on the screen; the window decides them, not the preset.
    shown_cols: usize,
    places: Vec<Bounds<Pixels>>,
}

impl EventEmitter<DeckEvent> for GridView {}

impl Focusable for GridView {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.deck.focus.clone()
    }
}

struct Places {
    cards: Vec<Bounds<Pixels>>,
    cols: usize,
    height: f64,
}

/// Where the first `count` cards of a page with `slots` places go in a view of this size.
fn places(view: Size<Pixels>, slots: usize, count: usize) -> Places {
    let (width, height) = (f64::from(view.width), f64::from(view.height));
    let slots = u32::try_from(slots.max(count)).unwrap_or(u32::MAX);
    let fit = |width: f64| fit_grid(width - 2.0 * PAD, height - 2.0 * PAD, slots);
    let mut content = width;
    let mut grid = fit(content);
    if grid.height + 2.0 * PAD > height {
        content = width - f64::from(SCROLLBAR);
        grid = fit(content);
    }
    let left = PAD + ((content - 2.0 * PAD - grid.width) / 2.0).max(0.0);
    let top = PAD + ((height - 2.0 * PAD - grid.height) / 2.0).max(0.0);
    let cols = grid.cols as usize;
    let edge = |value: f64| px(value.round() as f32);
    let cards = (0..count)
        .map(|index| {
            let x = left + (index % cols) as f64 * (grid.card_w + GAP);
            let y = top + (index / cols) as f64 * (grid.card_h + GAP);
            let origin = point(edge(x), edge(y));
            Bounds::new(
                origin,
                size(
                    edge(x + grid.card_w) - origin.x,
                    edge(y + grid.card_h) - origin.y,
                ),
            )
        })
        .collect();
    Places {
        cards,
        cols,
        height: height.max((grid.height + 2.0 * PAD).round()),
    }
}

impl GridView {
    pub fn new(
        images: &Entity<Images>,
        preset: (u32, u32),
        details: Details,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            deck: Deck::new(images, details, cx),
            preset,
            cards: Vec::new(),
            slots: 0,
            selected: None,
            shown_cols: preset.1 as usize,
            places: Vec::new(),
        }
    }

    #[must_use]
    pub fn preset(&self) -> (u32, u32) {
        self.preset
    }

    pub fn set_preset(&mut self, preset: (u32, u32), cx: &mut Context<Self>) {
        self.preset = preset;
        cx.notify();
    }

    pub fn set_details(&mut self, details: Details, cx: &mut Context<Self>) {
        self.deck.details = details;
        cx.notify();
    }

    pub fn show_items(&mut self, cards: Vec<Shown>, slots: usize, cx: &mut Context<Self>) {
        self.deck.empty = None;
        self.deck.set_top(0.0);
        self.selected = None;
        self.slots = slots;
        self.cards = cards;
        self.keep_pictures(cx);
        cx.notify();
    }

    pub fn show_empty(&mut self, note: EmptyNote, cx: &mut Context<Self>) {
        self.show_items(Vec::new(), 0, cx);
        self.deck.empty = Some(note);
    }

    #[must_use]
    pub fn empty(&self) -> Option<&EmptyNote> {
        self.deck.empty.as_ref()
    }

    #[must_use]
    pub fn cards(&self) -> &[Shown] {
        &self.cards
    }

    /// Lets go of the thumbnails of cards that are gone.
    fn keep_pictures(&self, cx: &mut Context<Self>) {
        let shown: HashSet<i64> = self.cards.iter().map(|card| card.item.id).collect();
        self.deck
            .images
            .update(cx, |images, cx| images.keep(&shown, cx));
    }

    #[must_use]
    pub fn selected(&self) -> Option<&MediaItem> {
        self.selected
            .and_then(|index| Some(&self.cards.get(index)?.item))
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        cx.notify();
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = (index < self.cards.len()).then_some(index);
        if let Some(place) = self.places.get(index) {
            let (top, height) = (self.deck.top(), self.deck.scroll.bounds().size.height);
            let (from, to) = (
                f64::from(place.top()) - PAD,
                f64::from(place.bottom()) + PAD,
            );
            if from < top {
                self.deck.set_top(from);
            } else if to > top + f64::from(height) {
                self.deck.set_top(to - f64::from(height));
            }
        }
        cx.notify();
    }

    /// Moves the selection, but never around the end of a row.
    fn step(&mut self, columns: isize, rows: isize, cx: &mut Context<Self>) {
        if self.cards.is_empty() {
            return;
        }
        let Some(current) = self.selected else {
            self.select(0, cx);
            return;
        };
        let cols = self.shown_cols;
        let target = (current % cols)
            .checked_add_signed(columns)
            .filter(|col| *col < cols)
            .zip((current / cols).checked_add_signed(rows))
            .map(|(col, row)| row * cols + col)
            .filter(|index| *index < self.cards.len());
        self.select(target.unwrap_or(current), cx);
    }

    fn emit_selected(&self, event: impl FnOnce(MediaItem) -> DeckEvent, cx: &mut Context<Self>) {
        if let Some(item) = self.selected() {
            cx.emit(event(item.clone()));
        }
    }

    fn draw_cards(
        &mut self,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let places = places(area.size, self.slots, self.cards.len());
        self.shown_cols = places.cols;
        self.places = places.cards;
        let cards = self
            .cards
            .iter()
            .zip(&self.places)
            .enumerate()
            .map(|(index, (shown, bounds))| {
                let fit = Fit::Cover;
                Card {
                    index,
                    shown,
                    bounds: *bounds,
                    image: self.deck.picture(&shown.item, *bounds, fit, window, cx),
                    fit,
                    details: self.deck.details,
                    mark: Mark::from(self.selected == Some(index)),
                }
                .render(cx)
            })
            .collect();
        self.deck.scroller(places.height, cards, cx)
    }
}

impl CardHost for GridView {
    fn on_card(
        &mut self,
        index: usize,
        input: CardInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.cards.get(index).map(|card| card.item.clone()) else {
            return;
        };
        self.selected = Some(index);
        cx.notify();
        match input {
            CardInput::Press(at) => {
                self.deck.press(index, at);
                window.focus(&self.deck.focus, cx);
            }
            CardInput::Menu(at) => cx.emit(DeckEvent::Menu(item, at)),
            CardInput::Open => cx.emit(DeckEvent::Play(item)),
        }
    }
}

impl Render for GridView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.deck
            .frame("grid", Self::draw_cards, cx)
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.step(-1, 0, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.step(1, 0, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.step(0, -1, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.step(0, 1, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.select(0, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                this.select(this.cards.len().saturating_sub(1), cx);
            }))
            .on_action(cx.listener(|this, _: &Play, _, cx| this.emit_selected(DeckEvent::Play, cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| {
                this.emit_selected(DeckEvent::CopyPath, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowMenu, _, cx| {
                let place = this.selected.and_then(|index| this.places.get(index));
                if let Some(at) = place.map(|place| this.deck.in_window(place.center())) {
                    this.emit_selected(|item| DeckEvent::Menu(item, at), cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, event, _, cx| {
                let index = this.deck.dragged(event);
                if let Some(card) = index.and_then(|index| this.cards.get(index)) {
                    cx.emit(DeckEvent::Drag(card.item.clone()));
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_fills_the_view_and_is_centred() {
        let grid = places(size(px(1180.0), px(640.0)), 9, 9);
        assert_eq!((grid.cards.len(), grid.cols), (9, 3));
        assert!((grid.height - 640.0).abs() < f64::EPSILON);
        let (first, last) = (grid.cards[0], grid.cards[8]);
        let right = px(1180.0) - last.right();
        assert!((first.left() - right).abs() <= px(1.0));
        assert!(first.top() >= px(8.0) && last.bottom() <= px(632.0));
    }

    #[test]
    fn a_tiny_view_scrolls_and_leaves_room_for_the_scroll_bar() {
        let grid = places(size(px(560.0), px(200.0)), 48, 48);
        assert!(grid.height > 200.0);
        assert!(grid.cards[grid.cols - 1].right() <= px(560.0 - SCROLLBAR));
    }

    #[test]
    fn a_short_last_page_keeps_the_places_of_a_full_one() {
        let view = size(px(1180.0), px(640.0));
        let (full, last) = (places(view, 9, 9), places(view, 9, 2));
        assert_eq!(last.cards, full.cards[..2]);
        assert_eq!(last.cols, full.cols);
    }
}
