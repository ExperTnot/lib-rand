//! Rolls: rolling, going through the history, and the number of cards.

use gpui_kit::{Context, Window};
use librand_core::{Batch, MediaItem, constants::MAX_HISTORY_BATCHES, roll::valid_preset};

use super::{MainWindow, View, feed_memory::Start, logged};
use crate::{
    backend::Backend,
    dialogs::{Question, confirm},
};

/// Backwards or forwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Back,
    On,
}

impl MainWindow {
    /// Rows and columns of the next roll. Only their product matters here: the window
    /// decides how the cards are arranged.
    pub(super) fn preset(&self) -> (u32, u32) {
        valid_preset(self.prefs.get("grid_rows"), self.prefs.get("grid_cols"))
    }

    pub(super) fn cards_per_roll(&self) -> u64 {
        let (rows, cols) = self.preset();
        u64::from(rows * cols)
    }

    pub(super) fn can_roll(&self) -> bool {
        self.counts.is_some_and(|counts| counts.matched > 0)
    }

    // ---- rolling

    pub(super) fn roll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_removal(cx);
        if self.view == View::Feed {
            tracing::info!("Shuffling the feed");
            self.start_feed(Start::Fresh, window, cx);
            return;
        }
        if self.tasks.roll.is_some() {
            return;
        }
        if self.tasks.debounce.take().is_some() {
            self.recount(cx);
        }
        let (filters, preset) = (self.filters(cx), self.preset());
        self.tasks.roll = Some(self.ask(
            move |backend| Some(logged("roll", backend.roll(&filters, preset))),
            |this, rolled, cx| {
                this.tasks.roll = None;
                match rolled {
                    Some(Some((batch, items))) => this.show_new_roll(batch, items, cx),
                    Some(None) => this.recount(cx),
                    None => {
                        this.show_toast("Could not roll. See the log for details.", 6000, cx);
                    }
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
        self.tasks.show = None;
        self.show_cards(items, cx);
    }

    // ---- showing

    /// Shows the current roll, with its items as the library knows them now.
    pub(super) fn render_roll(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.view == View::Feed {
            return;
        }
        if self.batches.is_empty() {
            self.tasks.show = None;
            self.deck.update(cx, |deck, cx| deck.clear(cx));
            return;
        }
        self.batch = self.batch.min(self.batches.len() - 1);
        let paths = self.batches[self.batch].paths.clone();
        self.tasks.show = Some(self.ask(
            move |backend| logged("read a roll", backend.library.items_for_paths(&paths)),
            |this, items, cx| {
                this.tasks.show = None;
                this.show_cards(items, cx);
            },
            cx,
        ));
    }

    fn show_cards(&mut self, items: Vec<MediaItem>, cx: &mut Context<Self>) {
        cx.notify();
        if self.view == View::Grid {
            let (roll, cards) = (self.batch + 1, items.len());
            tracing::debug!(roll, cards, "Showing a roll");
            self.deck.update(cx, |deck, cx| deck.show_page(items, cx));
        }
    }

    // ---- going through

    /// The roll before or after the shown one.
    pub(super) fn neighbour(&self, step: Step) -> Option<usize> {
        match step {
            Step::Back => self.batch.checked_sub(1),
            Step::On => Some(self.batch + 1).filter(|next| *next < self.batches.len()),
        }
    }

    pub(super) fn step_roll(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.view != View::Grid {
            return;
        }
        if let Some(next) = self.neighbour(step) {
            tracing::info!(from = self.batch + 1, to = next + 1, "Showing another roll");
            self.batch = next;
            self.render_roll(cx);
        }
    }

    // ---- number of cards and feed

    /// Chooses how many cards the next roll has.
    pub(super) fn pick_preset(
        &mut self,
        preset: (u32, u32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(rows = preset.0, cols = preset.1, "Number of cards chosen");
        if self.view == View::Feed {
            self.set_view(View::Grid, window, cx);
        }
        cx.notify();
        self.prefs.set_many([
            ("grid_rows", preset.0.into()),
            ("grid_cols", preset.1.into()),
        ]);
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
        confirm::open(
            question,
            |this: &mut Self, cx| {
                this.post(Backend::clear_history);
                this.batches.clear();
                this.batch = 0;
                this.render_roll(cx);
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
        confirm::open(
            question,
            |this: &mut Self, cx| {
                this.post(|backend| {
                    logged("reset the dice", backend.reset_karma());
                });
                let done = "Karmic dice reset. Every item has full weight again.";
                this.show_toast(done, 4000, cx);
            },
            window,
            cx,
        );
    }
}
