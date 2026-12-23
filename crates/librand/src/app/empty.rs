//! What is shown when there are no cards, and what to do about it.

use gpui_kit::{
    App, Context, FontWeight, IntoElement, SharedString, TestSupportExt as _, Window,
    component::v_flex, div, prelude::*, px,
};

use super::{MainWindow, View};
use crate::{
    dialogs::settings::Page,
    format::{items, thousands},
    theme::palette,
    ui::{self, Usable},
};

pub(super) struct EmptyNote {
    title: &'static str,
    text: SharedString,
    /// The next step, when the bar has no button for it.
    step: Option<(&'static str, NextStep)>,
}

type NextStep = fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>);

impl EmptyNote {
    fn new(title: &'static str, text: impl Into<SharedString>) -> Self {
        Self {
            title,
            text: text.into(),
            step: None,
        }
    }

    fn step(mut self, label: &'static str, step: NextStep) -> Self {
        self.step = Some((label, step));
        self
    }
}

impl MainWindow {
    /// What to show instead of the cards. `None` while there are some, or while it is not
    /// known yet whether there are.
    pub(super) fn empty_note(&self, cx: &App) -> Option<EmptyNote> {
        let empty = match self.view {
            View::Grid => self.deck.read(cx).count() == 0 && self.tasks.show.is_none(),
            View::Feed => self.deck.read(cx).feed_is_empty(),
        };
        if !empty {
            return None;
        }
        if self.view == View::Grid && !self.batches.is_empty() {
            let text = "They are no longer in your library.";
            return Some(EmptyNote::new("The items of this roll are gone", text));
        }
        if self.prefs.texts("paths").is_empty() {
            let text = "Add a folder with videos or music.";
            return Some(
                EmptyNote::new("No folders yet", text)
                    .step("Add folder", |this, window, cx| this.add_folder(window, cx)),
            );
        }
        let counts = self.counts?;
        Some(if counts.total == 0 && self.scan.is_some() {
            EmptyNote::new(
                "Reading your folders…",
                "The first items can take a minute.",
            )
        } else if counts.total == 0 {
            let text = "Add another folder, or rescan when there are files.";
            EmptyNote::new("No videos or music found", text)
                .step("Open settings", |this, window, cx| {
                    this.open_settings(Page::Library, window, cx)
                })
        } else if counts.matched == 0 {
            let text = "Nothing in your library matches the search and filters.";
            EmptyNote::new("No matches", text).step("Clear search and filters", Self::reset_filters)
        } else if self.view == View::Grid {
            let cards = self.cards_per_roll().min(counts.total);
            let text = format!(
                "Roll picks {} of your {} at random.",
                thousands(cards),
                items(counts.total)
            );
            EmptyNote::new("Nothing rolled yet", text)
        } else {
            return None;
        })
    }

    /// Centred title and text, with a button for the next step.
    pub(super) fn empty_view(
        &self,
        note: EmptyNote,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = palette(cx);
        let spring = |grow: f32| {
            let mut spring = div().min_h_0();
            spring.style().flex_grow = Some(grow);
            spring
        };
        v_flex()
            .id("empty-state")
            .test_support()
            .track_focus(&self.view_focus(cx))
            .size_full()
            .p(px(24.0))
            .items_center()
            .child(spring(1.0))
            .child(
                div()
                    .text_size(px(18.0))
                    .line_height(px(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_center()
                    .child(note.title),
            )
            .child(
                div()
                    .mt(px(8.0))
                    .max_w(px(380.0))
                    .text_center()
                    .text_color(p.muted)
                    .child(note.text),
            )
            .children(note.step.map(|(label, step)| {
                ui::primary("empty-action", label, Usable::Yes, cx)
                    .mt(px(16.0))
                    .min_w(px(140.0))
                    .on_click(cx.listener(move |this, _, window, cx| step(this, window, cx)))
            }))
            .child(spring(2.0))
    }
}
