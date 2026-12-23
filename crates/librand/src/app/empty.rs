//! What is shown when there are no cards, and what to do about it.

use gpui_kit::{
    App, Context, FontWeight, IntoElement, SharedString, TestSupportExt as _, Window, div,
    prelude::*, px,
};

use super::{MainWindow, View};
use crate::{
    dialogs::settings::Page,
    format::items,
    icons::Icon,
    theme::palette,
    ui::{self, Usable, icon},
};

pub(super) struct EmptyNote {
    icon: Icon,
    title: &'static str,
    text: SharedString,
    /// The next step: the label of its button, and what that does.
    step: Option<(&'static str, NextStep)>,
}

type NextStep = fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>);

impl EmptyNote {
    fn new(icon: Icon, title: &'static str, text: impl Into<SharedString>) -> Self {
        Self {
            icon,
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
            View::Grid => self.items.is_empty() && self.tasks.show.is_none(),
            View::Feed => self.deck.read(cx).feed_is_empty(),
        };
        if !empty {
            return None;
        }
        if self.view == View::Grid && !self.batches.is_empty() {
            let text = "None of its items are in your library any more.";
            return Some(EmptyNote::new(Icon::History, "This roll is empty", text));
        }
        if self.prefs.texts("paths").is_empty() {
            let text = "Add a folder with videos or music to get started.";
            let note = EmptyNote::new(Icon::FolderPlus, "Build your library", text);
            return Some(note.step("Add folder…", |this, window, cx| {
                this.add_folder(window, cx)
            }));
        }
        let total = self.counts?.total;
        Some(
            if total == 0
                && let Some(progress) = &self.scan
            {
                EmptyNote::new(Icon::Refresh, "Indexing your library…", progress.clone())
            } else if total == 0 {
                let text = "None of your folders contain supported audio or video files.";
                EmptyNote::new(Icon::Folder, "No media found", text).step(
                    "Open settings",
                    |this, window, cx| {
                        this.open_settings(Page::Library, window, cx);
                    },
                )
            } else if self.view == View::Feed {
                let text = "No library items match the current search and filters.";
                EmptyNote::new(Icon::Search, "Nothing matches", text)
                    .step("Clear filters", Self::reset_filters)
            } else {
                let text = format!("{} in your library. Press Roll or Ctrl+R.", items(total));
                EmptyNote::new(Icon::Dice, "Ready when you are", text).step("Roll", Self::roll)
            },
        )
    }

    /// Centred icon, title and text, with a button for the next step.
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
        div()
            .id("empty-state")
            .test_support()
            .track_focus(&self.view_focus(cx))
            .size_full()
            .p(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .child(spring(1.0))
            .child(icon(note.icon, 48.0, p.faint))
            .child(
                div()
                    .mt(px(13.0))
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
