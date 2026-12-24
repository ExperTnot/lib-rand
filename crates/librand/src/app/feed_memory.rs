//! Starting the feed, and remembering it. Only a shuffle, or the time that is set, ends one.

use std::{sync::Arc, time::Duration};

use gpui_kit::{Context, Window};
use librand_core::{Filters, MediaItem, unix_now};
use rand::RngExt as _;

use super::{MainWindow, View, logged};
use crate::{
    backend::Backend,
    saved_feeds::{SavedFeed, is_over},
};

/// Changes of the feed are written down after this time.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// What a feed starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Start {
    /// The remembered feed for these filters.
    Remembered,
    /// The app just started: the feed that was used last also brings its search back.
    Boot,
    /// A new shuffle.
    Fresh,
}

struct Prepared {
    filters: Filters,
    pool: Arc<[MediaItem]>,
    restore: Option<(SavedFeed, Vec<MediaItem>)>,
}

/// Reads all a feed needs from the disk. `keep` is how long a feed lasts, in seconds.
fn prepare(backend: &Backend, start: Start, keep: i64, mut filters: Filters) -> Prepared {
    let now = unix_now();
    let lasts = |saved: &SavedFeed| !is_over(saved.last_active, now, keep);
    let saved = match start {
        Start::Fresh => {
            backend.forget_feed(&filters);
            None
        }
        Start::Remembered => backend.saved_feed(|saved| lasts(saved) && saved.filters == filters),
        Start::Boot => backend.saved_feed(|saved| {
            let then = &saved.filters;
            lasts(saved)
                && (then.video, then.audio, then.ignore_case)
                    == (filters.video, filters.audio, filters.ignore_case)
        }),
    };
    if let Some(saved) = &saved {
        filters.clone_from(&saved.filters);
    }
    let restore = saved.and_then(|saved| {
        let items = backend.library.items_by_ids(&saved.ids());
        let items = logged("read the items of the feed", items)?;
        tracing::info!(cards = items.len(), "Restoring the feed");
        Some((saved, items))
    });
    let pool = logged("read the library", backend.pool(&filters)).unwrap_or_default();
    Prepared {
        filters,
        pool,
        restore,
    }
}

impl MainWindow {
    pub(super) fn start_feed(&mut self, start: Start, window: &Window, cx: &mut Context<Self>) {
        self.save_feed(cx); // the one that is shown until now
        self.last_active = unix_now();
        let filters = self.filters(cx);
        self.feed_filters = Some(filters.clone());
        let backend = Arc::clone(&self.backend);
        let keep = self.prefs.int("feed_keep_sec");
        let prepared = self
            .jobs
            .run(move || prepare(&backend, start, keep, filters));
        self.tasks.feed = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(prepared) = prepared.await else {
                return;
            };
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, window, cx| {
                let Prepared {
                    filters,
                    pool,
                    restore,
                } = prepared;
                this.feed_filters = Some(filters.clone());
                if start == Start::Boot {
                    this.bring_back_query(&filters.query, window, cx);
                }
                let seed = match &restore {
                    Some((saved, _)) => saved.seed.clone(),
                    None => format!("{:010x}", rand::rng().random_range(0..1_u64 << 40)),
                };
                this.deck.update(cx, |deck, cx| {
                    deck.show_feed(filters, pool, seed, restore, cx);
                });
            });
        }));
    }

    /// The library changed: the feed goes on with what matches now.
    pub(super) fn refresh_feed_pool(&self, cx: &mut Context<Self>) {
        let filters = self.filters(cx);
        self.ask(
            move |backend| logged("read the library", backend.pool(&filters)),
            |this, pool, cx| this.deck.update(cx, |deck, cx| deck.set_pool(pool, cx)),
            cx,
        )
        .detach();
    }

    pub(super) fn save_feed_soon(&mut self, cx: &mut Context<Self>) {
        let delay = cx.background_executor().timer(SAVE_DELAY);
        self.tasks.save_feed = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, Self::save_feed);
        }));
    }

    pub(super) fn save_feed(&mut self, cx: &mut Context<Self>) {
        self.tasks.save_feed = None;
        if let Some(feed) = self.deck.read(cx).snapshot(self.last_active) {
            self.post(move |backend| backend.save_feed(feed));
        }
    }

    /// The window is used again: a feed that was left alone for too long starts anew.
    pub(super) fn resume_feed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let keep = self.prefs.int("feed_keep_sec");
        if self.view == View::Feed && is_over(self.last_active, unix_now(), keep) {
            tracing::info!("The feed was left alone for too long: starting a fresh shuffle");
            self.start_feed(Start::Fresh, window, cx);
        }
    }
}
