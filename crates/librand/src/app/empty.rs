//! What is shown when there are no cards, and what to do about it.

use gpui_kit::{Context, Window};

use super::{MainWindow, View};
use crate::{dialogs::settings::Page, format::items, icons::Icon, ui::EmptyNote};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EmptyKind {
    NoFolders,
    Scanning,
    NoMedia,
    NoMatch,
    NoRolls,
}

impl MainWindow {
    fn empty_note(&self) -> (EmptyKind, EmptyNote) {
        let note =
            |icon, title: &'static str, text: String, button: Option<&'static str>| EmptyNote {
                icon,
                title: title.into(),
                text: text.into(),
                button: button.map(Into::into),
            };
        let total = self.counts.total;
        if self.prefs.texts("paths").is_empty() {
            let text = "Add a folder with videos or music to get started.";
            (
                EmptyKind::NoFolders,
                note(
                    Icon::FolderPlus,
                    "Build your library",
                    text.into(),
                    Some("Add folder…"),
                ),
            )
        } else if let Some(progress) = self.scan.as_ref().filter(|_| total == 0) {
            (
                EmptyKind::Scanning,
                note(
                    Icon::Refresh,
                    "Indexing your library…",
                    progress.to_string(),
                    None,
                ),
            )
        } else if total == 0 {
            let text = "None of your folders contain supported audio or video files.";
            (
                EmptyKind::NoMedia,
                note(
                    Icon::Folder,
                    "No media found",
                    text.into(),
                    Some("Open settings"),
                ),
            )
        } else if self.view == View::Feed {
            let text = "No library items match the current search and filters.";
            (
                EmptyKind::NoMatch,
                note(
                    Icon::Search,
                    "Nothing matches",
                    text.into(),
                    Some("Clear filters"),
                ),
            )
        } else {
            let text = format!("{} in your library. Press Roll or Ctrl+R.", items(total));
            (
                EmptyKind::NoRolls,
                note(Icon::Dice, "Ready when you are", text, Some("Roll")),
            )
        }
    }

    pub(super) fn show_empty_state(&mut self, cx: &mut Context<Self>) {
        let (kind, note) = self.empty_note();
        self.empty_kind = Some(kind);
        if !self.counted && kind != EmptyKind::NoFolders {
            return; // shown once the size of the library is known
        }
        match self.view {
            View::Grid => self.grid.update(cx, |grid, cx| grid.show_empty(note, cx)),
            View::Feed => self.feed.update(cx, |feed, cx| feed.show_empty(note, cx)),
        }
    }

    pub(super) fn refresh_scan_note(&mut self, cx: &mut Context<Self>) {
        if self.empty_kind == Some(EmptyKind::Scanning) {
            self.show_empty_state(cx);
        }
    }

    pub(super) fn on_empty_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.empty_kind {
            Some(EmptyKind::NoFolders) => self.add_folder(window, cx),
            Some(EmptyKind::NoMedia) => self.open_settings(Page::Library, window, cx),
            Some(EmptyKind::NoRolls) => self.roll(window, cx),
            Some(EmptyKind::NoMatch) => self.reset_filters(window, cx),
            Some(EmptyKind::Scanning) | None => {}
        }
    }
}
