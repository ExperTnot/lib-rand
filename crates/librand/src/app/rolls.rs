//! Rolls: rolling, going through the history, pages and layouts.

use gpui_kit::{Context, Window};
use librand_core::{Batch, MediaItem, constants::MAX_HISTORY_BATCHES, roll::valid_preset};
use serde_json::Value;

use super::{MainWindow, View, feed_memory::Start, logged};
use crate::{
    actions::Direction,
    backend::{Backend, RollOutcome},
    dialogs::{Question, confirm, details},
};

const PICK_A_KIND: &str = "At least one media type must stay selected.";
const NO_MATCH: &str = "No library items match the current search and filters.";
const EMPTY_LIBRARY: &str = "The library is empty. Add a folder first (Ctrl+O).";

/// Backwards or forwards, through rolls or pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Back,
    On,
}

impl Step {
    /// The neighbour of `index` in a list of `count`.
    fn from(self, index: usize, count: usize) -> Option<usize> {
        match self {
            Self::Back => index.checked_sub(1),
            Self::On => Some(index + 1).filter(|next| *next < count),
        }
    }
}

impl MainWindow {
    /// The layout chosen by the user.
    pub(super) fn stored_preset(&self) -> (u32, u32) {
        valid_preset(self.prefs.get("grid_rows"), self.prefs.get("grid_cols"))
    }

    pub(super) fn layouts_are_fixed(&self) -> bool {
        self.prefs.text("layout_memory") == "creation"
    }

    /// The layout the toolbar shows.
    pub(super) fn shown_preset(&self) -> (u32, u32) {
        if self.layouts_are_fixed() {
            return self.stored_preset();
        }
        let (rows, cols) = self.preset;
        let shown = valid_preset(&rows.into(), &cols.into());
        if shown == self.preset {
            shown
        } else {
            self.stored_preset()
        }
    }

    /// Cards on a full page.
    fn page_size(&self) -> usize {
        let (rows, cols) = self.preset;
        (rows * cols).max(1) as usize
    }

    pub(super) fn pages(&self) -> usize {
        self.items.len().div_ceil(self.page_size()).max(1)
    }

    pub(super) fn can_roll(&self) -> bool {
        self.total() > 0
    }

    // ---- rolling

    pub(super) fn roll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view == View::Feed {
            tracing::info!("Shuffling the feed");
            self.start_feed(Start::Fresh, window, cx);
            return;
        }
        if !self.can_roll() || self.tasks.roll.is_some() {
            return;
        }
        let filters = self.filters(cx);
        if filters.kinds().is_empty() {
            self.show_toast(PICK_A_KIND, 4000, cx);
            return;
        }
        let preset = self.stored_preset();
        self.tasks.roll = Some(self.ask(
            move |backend| Some(logged("roll", backend.roll(&filters, preset))),
            |this, outcome, cx| {
                this.tasks.roll = None;
                match outcome {
                    Some(RollOutcome::Rolled(batch, items)) => {
                        this.show_new_roll(*batch, items, cx);
                    }
                    Some(RollOutcome::NoMatch(0)) => this.show_toast(EMPTY_LIBRARY, 5000, cx),
                    Some(RollOutcome::NoMatch(_)) => this.show_toast(NO_MATCH, 5000, cx),
                    None => {}
                }
            },
            cx,
        ));
    }

    fn show_new_roll(&mut self, batch: Batch, items: Vec<MediaItem>, cx: &mut Context<Self>) {
        self.batches.push(batch);
        let excess = self.batches.len().saturating_sub(MAX_HISTORY_BATCHES);
        self.batches.drain(..excess);
        self.batch = self.batches.len() - 1;
        self.page = 0;
        self.tasks.show = None;
        self.apply_batch_layout();
        self.items = items;
        self.show_page(cx);
    }

    // ---- showing

    /// Shows the current roll, with its items as the library knows them now.
    pub(super) fn render_roll(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.view == View::Feed {
            return;
        }
        if self.batches.is_empty() {
            self.items.clear();
            self.tasks.show = None;
            self.deck.update(cx, |deck, cx| deck.clear(cx));
            return;
        }
        self.batch = self.batch.min(self.batches.len() - 1);
        self.apply_batch_layout();
        let paths = self.batches[self.batch].paths.clone();
        self.tasks.show = Some(self.ask(
            move |backend| logged("read a roll", backend.library.items_for_paths(&paths)),
            |this, items, cx| {
                this.tasks.show = None;
                this.items = items;
                this.show_page(cx);
            },
            cx,
        ));
    }

    fn show_page(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.view != View::Grid {
            return;
        }
        self.page = self.page.min(self.pages() - 1);
        let size = self.page_size();
        let cards = self.items.iter().skip(self.page * size).take(size);
        let cards: Vec<_> = cards.cloned().collect();
        tracing::debug!(
            roll = self.batch + 1,
            page = self.page + 1,
            cards = cards.len(),
            "Showing a roll"
        );
        let slots = size.min(self.items.len());
        self.deck
            .update(cx, |deck, cx| deck.show_page(cards, slots, cx));
    }

    fn apply_batch_layout(&mut self) {
        if let Some(batch) = self.batches.get(self.batch) {
            self.set_preset((batch.rows, batch.cols));
        }
    }

    fn set_preset(&mut self, preset: (u32, u32)) {
        if self.preset != preset {
            self.preset = preset;
            self.store_preset(preset);
        }
    }

    fn store_preset(&mut self, (rows, cols): (u32, u32)) {
        self.prefs.set_many([
            ("grid_rows".to_owned(), rows.into()),
            ("grid_cols".to_owned(), cols.into()),
        ]);
    }

    // ---- going through

    pub(super) fn step_roll(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.view != View::Grid {
            return;
        }
        if let Some(next) = step.from(self.batch, self.batches.len()) {
            tracing::info!(from = self.batch + 1, to = next + 1, "Showing another roll");
            self.batch = next;
            self.page = 0;
            self.render_roll(cx);
        }
    }

    pub(super) fn step_page(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.view == View::Feed {
            let direction = match step {
                Step::Back => Direction::Up,
                Step::On => Direction::Down,
            };
            self.deck
                .update(cx, |deck, cx| deck.scroll_page(direction, cx));
            return;
        }
        if let Some(next) = step.from(self.page, self.pages()) {
            self.page = next;
            self.show_page(cx);
        }
    }

    // ---- layouts

    pub(super) fn pick_preset(
        &mut self,
        preset: (u32, u32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(rows = preset.0, cols = preset.1, "Layout chosen");
        if self.view == View::Feed {
            self.set_view(View::Grid, window, cx);
        }
        cx.notify();
        if self.layouts_are_fixed() {
            self.store_preset(preset);
            return;
        }
        // The first card of the page stays on the page.
        let first = self.page * self.page_size();
        if let Some(batch) = self.batches.get_mut(self.batch) {
            (batch.rows, batch.cols) = preset;
            let index = self.batch;
            self.post(move |backend| backend.set_batch_layout(index, preset));
        }
        self.set_preset(preset);
        self.page = first / self.page_size();
        if self.batches.is_empty() || self.tasks.show.is_some() {
            self.render_roll(cx);
        } else {
            self.show_page(cx);
        }
    }

    pub(super) fn set_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if view == self.view {
            return;
        }
        tracing::info!(view = view.key(), "Switching the view");
        if self.view == View::Feed {
            self.save_feed(cx);
            self.tasks.feed = None;
        }
        self.view = view;
        self.prefs.set("view", view.key());
        self.deck.update(cx, |deck, cx| deck.clear(cx));
        match view {
            View::Feed => self.start_feed(Start::Remembered, window, cx),
            View::Grid => {
                self.feed_key = None;
                self.render_roll(cx);
            }
        }
        self.focus_view(window, cx);
    }

    // ---- dialogs

    pub(super) fn show_roll_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Grid {
            return;
        }
        let Some(batch) = self.batches.get(self.batch) else {
            return;
        };
        let title = format!("Roll {} of {}", self.batch + 1, self.batches.len());
        let this = cx.weak_entity();
        details::open(
            title.into(),
            &batch.info,
            batch.rows * batch.cols,
            move |filters, window, cx| {
                // Fails only when the window is gone.
                let _ = this.update(cx, |this, cx| this.use_filters(filters, window, cx));
            },
            window,
            cx,
        );
    }

    /// When the current roll was made.
    pub(super) fn rolled_at(&self) -> Option<&str> {
        self.batches
            .get(self.batch)
            .and_then(|batch| batch.info.get("rolled"))
            .and_then(Value::as_str)
            .filter(|rolled| !rolled.is_empty())
    }

    pub(super) fn ask_to_clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.batches.is_empty() {
            return;
        }
        let question = Question {
            title: "Clear roll history",
            text: "Clear all roll history?",
            info: "Every past roll is removed. Your library is not affected.",
            confirm: "Clear history",
        };
        let this = cx.weak_entity();
        confirm::open(
            question,
            move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.post(Backend::clear_history);
                    this.batches.clear();
                    (this.batch, this.page) = (0, 0);
                    this.render_roll(cx);
                });
            },
            window,
            cx,
        );
    }

    pub(super) fn ask_to_reset_karma(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: "Reset karmic dice",
            text: "Reset the karmic dice?",
            info: "Every item returns to full weight in the pool.",
            confirm: "Reset",
        };
        let this = cx.weak_entity();
        confirm::open(
            question,
            move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.post(|backend| {
                        logged("reset the dice", backend.reset_karma());
                    });
                    let done = "Karmic dice reset. Every item has full weight again.";
                    this.show_toast(done, 4000, cx);
                });
            },
            window,
            cx,
        );
    }
}
