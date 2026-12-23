//! Search and type filters.

use std::{sync::Arc, time::Duration};

use gpui_kit::{App, Context, Window};
use librand_core::{Filters, Kind};

use super::{MainWindow, View, feed_memory::Start};
use crate::feed_model::filters_key;

/// Typing has to pause this long before the search runs.
const DEBOUNCE: Duration = Duration::from_millis(250);

impl MainWindow {
    pub(super) fn filters(&self, cx: &App) -> Filters {
        Filters {
            query: self.search.read(cx).value().to_string(),
            ignore_case: self.prefs.flag("ignore_case"),
            audio: self.prefs.flag("filter_audio"),
            video: self.prefs.flag("filter_video"),
        }
    }

    pub(super) fn filters_dirty(&self, cx: &App) -> bool {
        self.filters(cx) != Filters::default()
    }

    pub(super) fn on_search_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let pause = cx.background_executor().timer(DEBOUNCE);
        self.tasks.debounce = Some(cx.spawn_in(window, async move |this, cx| {
            pause.await;
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, window, cx| this.filters_changed(window, cx));
        }));
    }

    /// Counts again, and starts a new feed when the shown one does not fit any more.
    pub(super) fn filters_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tasks.debounce = None;
        self.recount(cx);
        let key = filters_key(&self.filters(cx));
        if self.view == View::Feed && self.feed_key.as_ref().is_some_and(|shown| *shown != key) {
            tracing::info!("The filters changed: starting a new feed");
            self.start_feed(Start::Fresh, window, cx);
        }
    }

    /// Updates how many items there are and how many match.
    pub(super) fn recount(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let backend = Arc::clone(&self.backend);
        let filters = self.filters(cx);
        let counts = self.jobs.run(move || backend.counts(&filters));
        self.tasks.count = Some(cx.spawn(async move |this, cx| {
            let counts = match counts.await {
                Some(Ok(counts)) => counts,
                Some(Err(error)) => {
                    tracing::error!(%error, "Could not count the library");
                    return;
                }
                None => return,
            };
            let _ = this.update(cx, |this, cx| {
                let old = std::mem::replace(&mut this.counts, counts);
                let first = !std::mem::replace(&mut this.counted, true);
                if (first || old.total != counts.total) && this.empty_kind.is_some() {
                    this.show_empty_state(cx);
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn toggle_case(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ignore = !self.prefs.flag("ignore_case");
        self.prefs.set("ignore_case", ignore);
        self.filters_changed(window, cx);
    }

    pub(super) fn toggle_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let (own, other) = match kind {
            Kind::Video => ("filter_video", "filter_audio"),
            Kind::Audio => ("filter_audio", "filter_video"),
        };
        let on = !self.prefs.flag(own);
        if !on && !self.prefs.flag(other) {
            self.show_toast("At least one media type must stay selected.", 3000, cx);
            return;
        }
        tracing::info!(filter = own, on, "Filter changed");
        self.prefs.set(own, on);
        self.filters_changed(window, cx);
    }

    fn set_query(&self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| {
            search.set_value(query.to_owned(), window, cx);
        });
    }

    /// Shows the query of a remembered feed.
    pub(super) fn bring_back_query(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.read(cx).value() != query {
            self.set_query(query, window, cx);
            self.recount(cx);
        }
    }

    pub(super) fn use_filters(
        &mut self,
        filters: Filters,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(?filters, "Using the filters of a roll");
        self.set_query(&filters.query, window, cx);
        let neither = !filters.video && !filters.audio;
        self.prefs.set_many([
            ("ignore_case".to_owned(), filters.ignore_case.into()),
            ("filter_video".to_owned(), (filters.video || neither).into()),
            ("filter_audio".to_owned(), (filters.audio || neither).into()),
        ]);
        self.filters_changed(window, cx);
        self.show_toast("Applied the search and filters from that roll.", 4000, cx);
    }

    pub(super) fn reset_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!("Search and filters reset");
        self.set_query("", window, cx);
        let usual = Filters::default();
        self.prefs.set_many([
            ("ignore_case".to_owned(), usual.ignore_case.into()),
            ("filter_video".to_owned(), usual.video.into()),
            ("filter_audio".to_owned(), usual.audio.into()),
        ]);
        self.filters_changed(window, cx);
        self.show_toast("Search and filters cleared.", 2500, cx);
    }

    pub(super) fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| {
            search.focus(window, cx);
            search.select_all(window, cx);
        });
    }

    /// Clears the search, then the filters, then the selection, then leaves the field.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).value().is_empty() {
            self.set_query("", window, cx);
            self.filters_changed(window, cx);
        } else if self.filters_dirty(cx) {
            self.reset_filters(window, cx);
        } else if self.has_selection(cx) {
            self.clear_selection(cx);
        } else {
            self.focus_view(window, cx);
        }
    }

    fn has_selection(&self, cx: &App) -> bool {
        match self.view {
            View::Grid => self.grid.read(cx).selected().is_some(),
            View::Feed => self.feed.read(cx).selected().is_some(),
        }
    }

    fn clear_selection(&self, cx: &mut Context<Self>) {
        match self.view {
            View::Grid => self.grid.update(cx, |grid, cx| grid.clear_selection(cx)),
            View::Feed => self.feed.update(cx, |feed, cx| feed.clear_selection(cx)),
        }
    }
}
