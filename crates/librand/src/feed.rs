//! The endless feed: masonry columns of everything that matches, in shuffled order.
//! [`FeedModel`] knows where the cards are; this view loads and draws them.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Pixels,
    Render, Task, Window, prelude::*, px,
};
use librand_core::{FeedOrder, Filters, MediaItem};
use parking_lot::Mutex;
use serde_json::Value;

use crate::{
    actions::{
        CopyPath, Play, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectRight, SelectUp,
        ShowMenu,
    },
    card::{Card, CardHost, CardInput, Details, Mark},
    deck::{Deck, DeckEvent},
    feed_model::{Anchor, Direction, FeedModel, PAGE, SavedFeed},
    format::Roots,
    images::{Fit, Images},
    ui::{EmptyNote, SCROLLBAR},
};

/// News of the feed for the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedEvent {
    /// Cards were placed or the view was scrolled: remember it soon.
    Changed,
    /// Nothing matches.
    Empty,
}

/// A feed being shown.
struct Running {
    model: FeedModel,
    order: Arc<Mutex<FeedOrder>>,
    /// Holds the view until the size of the window is known.
    anchor: Option<Anchor>,
    fetching: Option<Task<()>>,
    waiting: Option<Task<()>>,
}

pub struct FeedView {
    deck: Deck,
    roots: Arc<Roots>,
    running: Option<Running>,
    /// Scroll position and items of the last frame.
    last_top: f64,
    last_live: HashSet<i64>,
}

impl EventEmitter<DeckEvent> for FeedView {}
impl EventEmitter<FeedEvent> for FeedView {}

impl Focusable for FeedView {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.deck.focus.clone()
    }
}

impl FeedView {
    pub fn new(
        images: &Entity<Images>,
        roots: Arc<Roots>,
        details: Details,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(images, |this, _, measured, cx| {
            if let Some(running) = &mut this.running {
                running.model.set_ratio(measured.id, measured.ratio);
                this.pump(cx);
            }
        })
        .detach();
        Self {
            deck: Deck::new(images, details, cx),
            roots,
            running: None,
            last_top: 0.0,
            last_live: HashSet::new(),
        }
    }

    pub fn set_roots(&mut self, roots: Arc<Roots>) {
        self.roots = roots;
    }

    pub fn set_details(&mut self, details: Details, cx: &mut Context<Self>) {
        self.deck.details = details;
        cx.notify();
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.running.is_some()
    }

    #[must_use]
    pub fn empty(&self) -> Option<&EmptyNote> {
        self.deck.empty.as_ref()
    }

    #[must_use]
    pub fn model(&self) -> Option<&FeedModel> {
        self.running.as_ref().map(|running| &running.model)
    }

    #[must_use]
    pub fn top(&self) -> f64 {
        self.deck.top()
    }

    /// Starts a feed over `pool`, or goes on with a remembered one and its cards that are
    /// still there.
    pub fn start(
        &mut self,
        pool: Vec<MediaItem>,
        seed: String,
        restore: Option<(SavedFeed, Vec<MediaItem>)>,
        cx: &mut Context<Self>,
    ) {
        self.stop(cx);
        self.deck.empty = None;
        let area = self.deck.scroll.bounds().size;
        let width = (area.width - px(SCROLLBAR)).max(px(0.0));
        let view = (f64::from(width), f64::from(area.height));
        let mut model = FeedModel::new(seed.clone(), pool.len(), view);
        let anchor = restore.and_then(|(saved, items)| {
            let roots = Arc::clone(&self.roots);
            model.restore(&saved, items, |path| roots.folder_of(path))
        });
        self.running = Some(Running {
            model,
            order: Arc::new(Mutex::new(FeedOrder::new(pool, seed))),
            anchor,
            fetching: None,
            waiting: None,
        });
        self.pump(cx);
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.running = None;
        self.deck.set_top(0.0);
        self.last_top = 0.0;
        self.last_live.clear();
        self.deck.images.update(cx, |images, cx| {
            images.stop_measuring();
            images.keep(&HashSet::new(), cx);
        });
        cx.notify();
    }

    /// The library changed: the same shuffle goes on over the new pool.
    pub fn set_pool(&mut self, pool: Vec<MediaItem>, cx: &mut Context<Self>) {
        let Some(running) = &mut self.running else {
            return;
        };
        running.model.set_pool_len(pool.len());
        running.order.lock().set_pool(pool);
        running.fetching = None; // a page of the old pool
        if running.model.entries().is_empty() {
            self.deck.empty = None;
        }
        self.pump(cx);
        cx.notify();
    }

    pub fn show_empty(&mut self, note: EmptyNote, cx: &mut Context<Self>) {
        self.deck.empty = Some(note);
        cx.notify();
    }

    /// Takes an item out of the feed, wherever it was shown.
    pub fn remove(&mut self, id: i64, cx: &mut Context<Self>) {
        let top = self.deck.top();
        let Some(running) = &mut self.running else {
            return;
        };
        running.fetching = None;
        {
            let mut order = running.order.lock();
            let mut pool = order.pool().to_vec();
            pool.retain(|item| item.id != id);
            order.set_pool(pool);
        }
        let top = running.model.remove(id, top);
        self.deck.set_top(top);
        self.pump(cx);
        cx.emit(FeedEvent::Changed);
        cx.notify();
    }

    /// The feed as it is remembered across restarts.
    #[must_use]
    pub fn snapshot(&self, filters: &Filters, last_active: f64) -> Option<Value> {
        let running = self.running.as_ref()?;
        let top = match running.anchor {
            Some(anchor) => running.model.top_for(anchor),
            None => self.deck.top(),
        };
        running.model.snapshot(top, filters, last_active)
    }

    // ---- loading

    /// Places what is ready and fetches more while the end of the feed is near.
    fn pump(&mut self, cx: &mut Context<Self>) {
        let top = self.deck.top();
        let Some(running) = &mut self.running else {
            return;
        };
        let placing = running.model.place_ready(Instant::now());
        running.waiting = placing.wait.map(|wait| {
            let timer = cx
                .background_executor()
                .timer(wait + Duration::from_millis(10));
            cx.spawn(async move |this, cx| {
                timer.await;
                // Fails when the view is gone.
                let _ = this.update(cx, |this, cx| this.pump(cx));
            })
        });
        if placing.placed > 0 {
            if let Some(top) = running.model.trim(top) {
                self.deck.set_top(top);
                self.last_top = top;
            }
            cx.emit(FeedEvent::Changed);
            cx.notify();
        }
        self.deck.images.update(cx, |images, _| {
            for item in &placing.measure {
                images.measure(item);
            }
        });
        self.fetch(cx);
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let top = self.deck.top();
        let Some(running) = &mut self.running else {
            return;
        };
        if running.fetching.is_some() || !running.model.wants_page(top) {
            return;
        }
        let cursor = running.model.cursor().clone();
        let order = Arc::clone(&running.order);
        let thumbs = Arc::clone(self.deck.images.read(cx).thumbs());
        let page = cx.background_spawn(async move {
            let page = order
                .lock()
                .page(cursor.cycle, cursor.after.as_deref(), PAGE);
            let items: Vec<_> = page.items.iter().map(|(_, item)| item.clone()).collect();
            let ratios = thumbs.ratios_for(&items).unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not look up the thumbnail shapes");
                HashMap::new()
            });
            (page, ratios)
        });
        running.fetching = Some(cx.spawn(async move |this, cx| {
            let (page, ratios) = page.await;
            let _ = this.update(cx, |this, cx| {
                let roots = Arc::clone(&this.roots);
                let Some(running) = &mut this.running else {
                    return;
                };
                running.fetching = None;
                let model = &mut running.model;
                if model.add_page(page, &ratios, |path| roots.folder_of(path)) {
                    this.pump(cx);
                } else if !running.order.lock().pool().is_empty() {
                    this.fetch(cx); // the cycle ended exactly with the last page
                } else if running.model.entries().is_empty() {
                    cx.emit(FeedEvent::Empty);
                }
            });
        }));
    }

    // ---- selection

    #[must_use]
    pub fn selected(&self) -> Option<&MediaItem> {
        let model = self.model()?;
        Some(&model.entries().get(model.selected()?)?.shown.item)
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(running) = &mut self.running {
            running.model.select(None);
        }
        cx.notify();
    }

    fn select(&mut self, choose: impl FnOnce(&FeedModel) -> usize, cx: &mut Context<Self>) {
        let top = self.deck.top();
        let Some(running) = &mut self.running else {
            return;
        };
        let model = &mut running.model;
        if model.entries().is_empty() {
            return;
        }
        let index = choose(model);
        model.select(Some(index));
        self.deck.set_top(model.reveal(index, top));
        cx.notify();
    }

    fn step(&mut self, direction: Direction, cx: &mut Context<Self>) {
        self.select(
            |model| match model.selected() {
                Some(index) => model.neighbour(index, direction),
                None => 0,
            },
            cx,
        );
    }

    /// Scrolls by most of a screen.
    pub fn scroll_page(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let area = f64::from(self.deck.scroll.bounds().size.height);
        let by = match direction {
            Direction::Up => -area,
            Direction::Down => area,
            Direction::Left | Direction::Right => 0.0,
        };
        let end = f64::from(self.deck.scroll.max_offset().y);
        self.deck.set_top((self.deck.top() + by).min(end));
        cx.notify();
    }

    fn emit_selected(&self, event: impl FnOnce(MediaItem) -> DeckEvent, cx: &mut Context<Self>) {
        if let Some(item) = self.selected() {
            cx.emit(event(item.clone()));
        }
    }

    // ---- drawing

    fn draw_cards(
        &mut self,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = area.size.width - px(SCROLLBAR);
        let height = f64::from(area.size.height);
        let mut top = self.deck.top();
        let Some(running) = &mut self.running else {
            return self.deck.scroller(0.0, Vec::new(), cx);
        };
        let model = &mut running.model;
        let anchor = running.anchor.take();
        let hold = anchor.or_else(|| model.anchor(top));
        if model.set_view(f64::from(width), height) || anchor.is_some() {
            if let Some(hold) = hold {
                top = model.top_for(hold).round();
                self.deck.set_top(top);
            }
            self.last_top = f64::NAN; // the end of the feed may be near now
        }
        if self.last_top.is_nan() || (top - self.last_top).abs() > f64::EPSILON {
            self.last_top = top;
            cx.defer_in(window, |this, _, cx| {
                this.pump(cx);
                cx.emit(FeedEvent::Changed);
            });
        }
        let live = model.live(top);
        let entries = model.entries();
        let items: HashSet<i64> = live
            .iter()
            .map(|index| entries[*index].shown.item.id)
            .collect();
        if items != self.last_live {
            self.deck
                .images
                .update(cx, |images, cx| images.keep(&items, cx));
            self.last_live = items;
        }
        let cards = live
            .into_iter()
            .map(|index| {
                let (shown, bounds) = (&entries[index].shown, model.bounds(index));
                let fit = Fit::Contain;
                Card {
                    index,
                    shown,
                    bounds,
                    image: self.deck.picture(&shown.item, bounds, fit, window, cx),
                    fit,
                    details: self.deck.details,
                    mark: Mark::from(model.selected() == Some(index)),
                }
                .render(cx)
            })
            .collect();
        self.deck.scroller(model.height(), cards, cx)
    }
}

impl CardHost for FeedView {
    fn on_card(
        &mut self,
        index: usize,
        input: CardInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = &mut self.running else {
            return;
        };
        let Some(entry) = running.model.entries().get(index) else {
            return;
        };
        let item = entry.shown.item.clone();
        running.model.select(Some(index));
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

impl Render for FeedView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.deck
            .frame("feed", Self::draw_cards, cx)
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.step(Direction::Left, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.step(Direction::Right, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.step(Direction::Up, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.step(Direction::Down, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.select(|_| 0, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                this.select(|model| model.entries().len() - 1, cx);
            }))
            .on_action(cx.listener(|this, _: &Play, _, cx| this.emit_selected(DeckEvent::Play, cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| {
                this.emit_selected(DeckEvent::CopyPath, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowMenu, _, cx| {
                let selected = this.model().and_then(FeedModel::selected);
                let Some(index) = selected else {
                    return;
                };
                this.select(|_| index, cx);
                if let Some(model) = this.model() {
                    let at = this.deck.in_window(model.bounds(index).center());
                    this.emit_selected(|item| DeckEvent::Menu(item, at), cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, event, _, cx| {
                let index = this.deck.dragged(event);
                let entries = this.model().map(FeedModel::entries).unwrap_or_default();
                if let Some(entry) = index.and_then(|index| entries.get(index)) {
                    let item = entry.shown.item.clone();
                    cx.emit(DeckEvent::Drag(item));
                }
            }))
    }
}
