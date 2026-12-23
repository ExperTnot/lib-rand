//! The endless feed: masonry columns of everything that matches, in shuffled order.
//! [`FeedModel`] knows where the cards are; the part of [`Deck`] here loads them.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{AppContext as _, Context, Task, Window};
use librand_core::{FeedOrder, Filters, MediaItem};
use parking_lot::Mutex;
use serde_json::Value;

use crate::{
    deck::{Arrangement as _, Content, Deck, DeckEvent},
    feed_model::{Anchor, FeedModel, PAGE, SavedFeed},
    images::Measured,
    ui::SCROLLBAR,
};

/// A feed being shown.
pub struct Feed {
    pub(crate) model: FeedModel,
    order: Arc<Mutex<FeedOrder>>,
    /// Holds the view until the size of the window is known.
    anchor: Option<Anchor>,
    /// Scroll position of the last frame.
    last_top: f64,
    /// Nothing matches.
    nothing: bool,
    fetching: Option<Task<()>>,
    waiting: Option<Task<()>>,
}

impl Deck {
    #[must_use]
    pub fn feed(&self) -> Option<&Feed> {
        match &self.content {
            Content::Feed(feed) => Some(feed),
            Content::Page(_) => None,
        }
    }

    fn feed_mut(&mut self) -> Option<&mut Feed> {
        match &mut self.content {
            Content::Feed(feed) => Some(feed),
            Content::Page(_) => None,
        }
    }

    /// Whether a feed is shown that has nothing to show.
    #[must_use]
    pub fn feed_is_empty(&self) -> bool {
        self.feed().is_some_and(|feed| feed.nothing)
    }

    /// Size of the view without the scroll bar.
    fn feed_view(&self) -> (f64, f64) {
        let size = self.area.size;
        let width = f64::from(size.width) - f64::from(SCROLLBAR);
        (width.max(0.0), size.height.into())
    }

    /// Starts a feed over `pool`, or goes on with a remembered one and its cards that are
    /// still there.
    pub fn show_feed(
        &mut self,
        pool: Arc<[MediaItem]>,
        seed: String,
        restore: Option<(SavedFeed, Vec<MediaItem>)>,
        cx: &mut Context<Self>,
    ) {
        let mut model = FeedModel::new(seed.clone(), pool.len(), self.feed_view());
        let anchor = restore.and_then(|(saved, items)| model.restore(&saved, items));
        let feed = Feed {
            model,
            order: Arc::new(Mutex::new(FeedOrder::new(pool, seed))),
            anchor,
            last_top: 0.0,
            nothing: false,
            fetching: None,
            waiting: None,
        };
        self.show(Content::Feed(Box::new(feed)), cx);
        self.pump(cx);
    }

    /// The library changed: the same shuffle goes on over the new pool.
    pub fn set_pool(&mut self, pool: Arc<[MediaItem]>, cx: &mut Context<Self>) {
        let Some(feed) = self.feed_mut() else {
            return;
        };
        feed.model.set_pool_len(pool.len());
        feed.order.lock().set_pool(pool);
        feed.fetching = None; // a page of the old pool
        self.pump(cx);
        cx.notify();
    }

    /// Takes an item out of the feed, wherever it was shown.
    pub fn remove(&mut self, id: i64, cx: &mut Context<Self>) {
        let top = self.top();
        let Some(feed) = self.feed_mut() else {
            return;
        };
        feed.fetching = None;
        {
            let mut order = feed.order.lock();
            let others = order.pool().iter().filter(|item| item.id != id);
            let pool: Arc<[_]> = others.cloned().collect();
            order.set_pool(pool);
        }
        let top = feed.model.remove(id, top);
        self.set_top(top);
        self.pump(cx);
        cx.emit(DeckEvent::FeedMoved);
        cx.notify();
    }

    /// The feed as it is remembered across restarts.
    #[must_use]
    pub fn snapshot(&self, filters: &Filters, last_active: f64) -> Option<Value> {
        let feed = self.feed()?;
        let top = feed
            .anchor
            .map_or_else(|| self.top(), |anchor| feed.model.top_for(anchor));
        feed.model.snapshot(top, filters, last_active)
    }

    /// Fits the feed to the view before it is drawn; the card at the top stays there.
    pub(crate) fn fit_feed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (view, mut top) = (self.feed_view(), self.top());
        let Some(feed) = self.feed_mut() else {
            return;
        };
        let restored = feed.anchor.take();
        let hold = restored.or_else(|| feed.model.anchor(top));
        let moved = feed.model.set_view(view) || restored.is_some();
        if let Some(hold) = hold.filter(|_| moved) {
            top = feed.model.top_for(hold).max(0.0).round();
        }
        let check_the_end = moved || (top - feed.last_top).abs() > f64::EPSILON;
        feed.last_top = top;
        if moved {
            self.set_top(top);
        }
        if check_the_end {
            cx.defer_in(window, |this, _, cx| {
                this.pump(cx);
                cx.emit(DeckEvent::FeedMoved);
            });
        }
    }

    pub(crate) fn on_measured(&mut self, measured: Measured, cx: &mut Context<Self>) {
        if let Some(feed) = self.feed_mut() {
            feed.model.set_ratio(measured.id, measured.ratio);
            self.pump(cx);
        }
    }

    /// Places what is ready and fetches more while the end of the feed is near.
    fn pump(&mut self, cx: &mut Context<Self>) {
        let top = self.top();
        let Some(feed) = self.feed_mut() else {
            return;
        };
        let placing = feed.model.place_ready(Instant::now());
        feed.waiting = placing.wait.map(|wait| {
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
            if let Some(top) = feed.model.trim(top) {
                feed.last_top = top;
                self.set_top(top);
            }
            cx.emit(DeckEvent::FeedMoved);
            cx.notify();
        }
        self.images.update(cx, |images, cx| {
            for item in &placing.measure {
                images.measure(item, cx);
            }
        });
        self.fetch(cx);
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let top = self.top();
        let thumbs = Arc::clone(self.images.read(cx).thumbs());
        let Some(feed) = self.feed_mut() else {
            return;
        };
        if feed.fetching.is_some() || !feed.model.wants_page(top) {
            return;
        }
        let cursor = feed.model.cursor().clone();
        let order = Arc::clone(&feed.order);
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
        feed.fetching = Some(cx.spawn(async move |this, cx| {
            let (page, ratios) = page.await;
            let _ = this.update(cx, |this, cx| {
                let Some(feed) = this.feed_mut() else {
                    return;
                };
                feed.fetching = None;
                if feed.model.add_page(page, &ratios) {
                    feed.nothing = false;
                    this.pump(cx);
                } else if !feed.order.lock().pool().is_empty() {
                    this.fetch(cx); // the cycle ended exactly with the last page
                } else if feed.model.count() == 0 {
                    feed.nothing = true;
                    cx.notify();
                }
            });
        }));
    }
}
