//! Rolls: rolling, going through the history, pages and layouts.

use std::sync::Arc;

use gpui_kit::{Context, Window};
use librand_core::{Batch, MediaItem, constants::MAX_HISTORY_BATCHES, roll::valid_preset};
use serde_json::Value;

use super::{MainWindow, View, feed_memory::Start};
use crate::{
    backend::RollOutcome,
    card::Shown,
    dialogs::{Question, confirm, details},
    feed_model::Direction,
    icons::Icon,
    ui::EmptyNote,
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
    pub(super) fn shown_preset(&self, cx: &gpui_kit::App) -> (u32, u32) {
        if self.layouts_are_fixed() {
            return self.stored_preset();
        }
        let (rows, cols) = self.grid.read(cx).preset();
        let shown = valid_preset(&rows.into(), &cols.into());
        if shown == (rows, cols) {
            shown
        } else {
            self.stored_preset()
        }
    }

    pub(super) fn pages(&self, cx: &gpui_kit::App) -> usize {
        let (rows, cols) = self.grid.read(cx).preset();
        self.items
            .len()
            .div_ceil((rows * cols).max(1) as usize)
            .max(1)
    }

    pub(super) fn can_roll(&self) -> bool {
        self.counts.total > 0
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
        let backend = Arc::clone(&self.backend);
        let preset = self.stored_preset();
        let rolled = self.jobs.run(move || backend.roll(&filters, preset));
        self.tasks.roll = Some(cx.spawn(async move |this, cx| {
            let outcome = rolled.await;
            // Fails only when the window is gone.
            let _ = this.update(cx, |this, cx| {
                this.tasks.roll = None;
                match outcome {
                    Some(Ok(RollOutcome::Rolled(batch, items))) => {
                        this.show_new_roll(*batch, items, cx);
                    }
                    Some(Ok(RollOutcome::NoMatch(0))) => this.show_toast(EMPTY_LIBRARY, 5000, cx),
                    Some(Ok(RollOutcome::NoMatch(_))) => this.show_toast(NO_MATCH, 5000, cx),
                    Some(Err(error)) => tracing::error!(%error, "Could not roll"),
                    None => {}
                }
            });
        }));
    }

    fn show_new_roll(&mut self, batch: Batch, items: Vec<MediaItem>, cx: &mut Context<Self>) {
        self.batches.push(batch);
        let excess = self.batches.len().saturating_sub(MAX_HISTORY_BATCHES);
        self.batches.drain(..excess);
        self.batch = self.batches.len() - 1;
        self.page = 0;
        self.tasks.show = None;
        self.apply_batch_layout(cx);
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
            self.show_empty_state(cx);
            return;
        }
        self.batch = self.batch.min(self.batches.len() - 1);
        self.apply_batch_layout(cx);
        let paths = self.batches[self.batch].paths.clone();
        let library = Arc::clone(&self.backend.library);
        let items = self.jobs.run(move || library.items_for_paths(&paths));
        self.tasks.show = Some(cx.spawn(async move |this, cx| {
            let items = match items.await {
                Some(Ok(items)) => items,
                Some(Err(error)) => {
                    tracing::error!(%error, "Could not read the items of a roll");
                    return;
                }
                None => return,
            };
            let _ = this.update(cx, |this, cx| {
                this.items = items;
                this.show_page(cx);
            });
        }));
    }

    fn show_page(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.view != View::Grid {
            return;
        }
        self.page = self.page.min(self.pages(cx) - 1);
        let (rows, cols) = self.grid.read(cx).preset();
        let capacity = (rows * cols) as usize;
        let slots = capacity.min(self.items.len());
        let cards: Vec<Shown> = self
            .items
            .iter()
            .skip(self.page * capacity)
            .take(capacity)
            .map(|item| Shown {
                item: item.clone(),
                folder: self.roots.folder_of(&item.path).into(),
            })
            .collect();
        tracing::debug!(
            roll = self.batch + 1,
            page = self.page + 1,
            cards = cards.len(),
            "Showing a roll"
        );
        self.empty_kind = None;
        self.grid.update(cx, |grid, cx| {
            if cards.is_empty() {
                let note = EmptyNote {
                    icon: Icon::History,
                    title: "This roll is empty".into(),
                    text: "None of its items are in your library any more.".into(),
                    button: None,
                };
                grid.show_empty(note, cx);
            } else {
                grid.show_items(cards, slots, cx);
            }
        });
    }

    fn apply_batch_layout(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.batches.get(self.batch) else {
            return;
        };
        self.set_grid_preset((batch.rows, batch.cols), cx);
    }

    fn store_preset(&mut self, (rows, cols): (u32, u32)) {
        self.prefs.set_many([
            ("grid_rows".to_owned(), rows.into()),
            ("grid_cols".to_owned(), cols.into()),
        ]);
    }

    fn set_grid_preset(&mut self, preset: (u32, u32), cx: &mut Context<Self>) {
        if self.grid.read(cx).preset() == preset {
            return;
        }
        self.store_preset(preset);
        self.grid.update(cx, |grid, cx| grid.set_preset(preset, cx));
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
            self.feed
                .update(cx, |feed, cx| feed.scroll_page(direction, cx));
            return;
        }
        if let Some(next) = step.from(self.page, self.pages(cx)) {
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
        let (rows, cols) = self.grid.read(cx).preset();
        // The first card of the page stays on the page.
        let first = self.page * (rows * cols) as usize;
        if let Some(batch) = self.batches.get_mut(self.batch) {
            (batch.rows, batch.cols) = preset;
            let (backend, index) = (Arc::clone(&self.backend), self.batch);
            self.jobs
                .post(move || backend.set_batch_layout(index, preset));
        }
        self.set_grid_preset(preset, cx);
        self.page = first / (preset.0 * preset.1).max(1) as usize;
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
            self.feed.update(cx, |feed, cx| feed.stop(cx));
        }
        self.view = view;
        self.prefs.set("view", view.key());
        match view {
            View::Feed => {
                self.grid
                    .update(cx, |grid, cx| grid.show_items(Vec::new(), 0, cx));
                self.start_feed(Start::Remembered, window, cx);
            }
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
                    let backend = Arc::clone(&this.backend);
                    this.jobs.post(move || backend.clear_history());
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
                    let backend = Arc::clone(&this.backend);
                    this.jobs.post(move || {
                        if let Err(error) = backend.reset_karma() {
                            tracing::error!(%error, "Could not reset the dice");
                        }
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
