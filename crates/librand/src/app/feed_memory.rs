//! Starting the feed, and remembering it across restarts.

use std::{sync::Arc, time::Duration};

use gpui_kit::{Context, Window};
use librand_core::{Filters, MediaItem, unix_now};
use rand::RngExt as _;

use super::{MainWindow, View};
use crate::{
    backend::Backend,
    feed_model::{SavedFeed, filters_key},
};

/// Changes of the feed are written down after this time.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// What a feed starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Start {
    /// The remembered feed, when it was made for these filters.
    Remembered,
    /// The app just started: the remembered feed also brings its search back.
    Boot,
    /// A new shuffle.
    Fresh,
}

struct Prepared {
    filters: Filters,
    pool: Vec<MediaItem>,
    restore: Option<(SavedFeed, Vec<MediaItem>)>,
}

/// Reads all a feed needs from the disk.
fn prepare(backend: &Backend, start: Start, mut filters: Filters) -> Prepared {
    let saved = match start {
        Start::Fresh => None,
        Start::Remembered | Start::Boot => backend
            .load_feed()
            .and_then(|saved| SavedFeed::parse(&saved, unix_now())),
    };
    if start == Start::Boot
        && let Some(then) = saved.as_ref().and_then(|saved| saved.filters.as_ref())
        && (then.video, then.audio, then.ignore_case)
            == (filters.video, filters.audio, filters.ignore_case)
    {
        filters.query.clone_from(&then.query);
    }
    let key = filters_key(&filters);
    let restore = saved
        .filter(|saved| saved.filters_key == key)
        .and_then(|saved| {
            let items = backend.library.items_by_ids(&saved.ids());
            let items = items
                .inspect_err(|error| tracing::error!(%error, "Could not read the feed's items"))
                .ok()?;
            tracing::info!(cards = items.len(), "Restoring the feed");
            Some((saved, items))
        });
    if restore.is_none() {
        backend.forget_feed();
    }
    let pool = backend.pool(&filters).unwrap_or_else(|error| {
        tracing::error!(%error, "Could not read the library");
        Vec::new()
    });
    Prepared {
        filters,
        pool,
        restore,
    }
}

impl MainWindow {
    pub(super) fn start_feed(&mut self, start: Start, window: &Window, cx: &mut Context<Self>) {
        self.tasks.save_feed = None;
        self.last_active = unix_now();
        let filters = self.filters(cx);
        self.feed_key = Some(filters_key(&filters));
        let backend = Arc::clone(&self.backend);
        let prepared = self.jobs.run(move || prepare(&backend, start, filters));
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
                this.feed_key = Some(filters_key(&filters));
                if start == Start::Boot {
                    this.bring_back_query(&filters.query, window, cx);
                }
                this.empty_kind = None;
                let seed = match &restore {
                    Some((saved, _)) => saved.seed.clone(),
                    None => format!("{:010x}", rand::rng().random_range(0..1_u64 << 40)),
                };
                this.feed
                    .update(cx, |feed, cx| feed.start(pool, seed, restore, cx));
            });
        }));
    }

    /// The library changed: the feed goes on with what matches now.
    pub(super) fn refresh_feed_pool(&self, cx: &mut Context<Self>) {
        if !self.feed.read(cx).active() {
            return;
        }
        let backend = Arc::clone(&self.backend);
        let filters = self.filters(cx);
        let pool = self.jobs.run(move || backend.pool(&filters));
        let feed = self.feed.downgrade();
        cx.spawn(async move |_, cx| match pool.await {
            Some(Ok(pool)) => {
                let _ = feed.update(cx, |feed, cx| feed.set_pool(pool, cx));
            }
            Some(Err(error)) => tracing::error!(%error, "Could not read the library"),
            None => {}
        })
        .detach();
    }

    pub(super) fn save_feed_soon(&mut self, cx: &mut Context<Self>) {
        let delay = cx.background_executor().timer(SAVE_DELAY);
        self.tasks.save_feed = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |this, cx| this.save_feed(cx));
        }));
    }

    pub(super) fn save_feed(&mut self, cx: &mut Context<Self>) {
        self.tasks.save_feed = None;
        let filters = self.filters(cx);
        // A feed for other filters is about to be replaced.
        if self.view != View::Feed || self.feed_key != Some(filters_key(&filters)) {
            return;
        }
        let snapshot = self.feed.read(cx).snapshot(&filters, self.last_active);
        if let Some(snapshot) = snapshot {
            let backend = Arc::clone(&self.backend);
            self.jobs.post(move || backend.save_feed(&snapshot));
        }
    }
}
