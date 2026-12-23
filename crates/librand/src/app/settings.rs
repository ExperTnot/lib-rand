//! Changing settings, and what follows from each change.

use std::{path::PathBuf, sync::Arc};

use gpui_kit::{AppContext as _, Context, Window};
use serde_json::Value;

use super::MainWindow;
use crate::{
    card::Details,
    dialogs::settings::{self, Known, Page},
    format::Roots,
    theme::{self, ThemeChoice},
};

impl MainWindow {
    pub(super) fn theme_choice(&self) -> ThemeChoice {
        ThemeChoice::from_key(self.prefs.text("theme"))
    }

    pub(super) fn choose_theme(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        tracing::info!(theme = choice.key(), "Theme chosen");
        self.change_settings([("theme".to_owned(), choice.key().into())], cx);
    }

    /// Changes settings and applies the ones that were different.
    pub(super) fn change_settings(
        &mut self,
        new: impl IntoIterator<Item = (String, Value)>,
        cx: &mut Context<Self>,
    ) {
        for name in self.prefs.set_many(new) {
            tracing::debug!(name, "Setting changed");
            match name.as_str() {
                "theme" => theme::apply(self.theme_choice(), cx),
                "card_details" => {
                    let details = Details::from_key(self.prefs.text("card_details"));
                    self.grid
                        .update(cx, |grid, cx| grid.set_details(details, cx));
                    self.feed
                        .update(cx, |feed, cx| feed.set_details(details, cx));
                }
                "rescan_interval_sec" => self.schedule_rescans(cx),
                "ffmpeg_path" | "ffprobe_path" | "native_video_thumbs" => {
                    // Files that failed before may work now.
                    let thumbs = Arc::clone(&self.thumbs);
                    self.jobs.post(move || {
                        if let Err(error) = thumbs.clear_failures() {
                            tracing::warn!(%error, "Could not forget failed thumbnails");
                        }
                    });
                    self.images.update(cx, |images, cx| images.clear(cx));
                    self.find_tools(cx);
                }
                "thumb_width" => self.images.update(cx, |images, cx| images.clear(cx)),
                "paths" => {
                    self.roots = Arc::new(Roots::new(&self.prefs.texts("paths")));
                    let roots = Arc::clone(&self.roots);
                    self.feed.update(cx, |feed, _| feed.set_roots(roots));
                    if self.empty_kind.is_some() {
                        self.show_empty_state(cx);
                    }
                }
                _ => {}
            }
        }
        cx.notify();
    }

    pub(super) fn open_settings(
        &mut self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(?page, "Settings opened");
        let known = Known {
            values: self.prefs.values().clone(),
            detected: self.detected.clone(),
            indexed: self.counted.then_some(self.counts.total),
            thumbs: Arc::clone(&self.thumbs),
        };
        let dialog = settings::open(page, known, window, cx);
        cx.subscribe(&dialog, |this, _, event, cx| this.on_settings(event, cx))
            .detach();
    }

    fn on_settings(&mut self, event: &settings::Event, cx: &mut Context<Self>) {
        match event {
            settings::Event::Rescan => self.start_scan(cx),
            settings::Event::ThumbnailsCleared => {
                self.images.update(cx, |images, cx| images.clear(cx));
            }
            settings::Event::PlayersFound(players) => self.detected.clone_from(players),
            settings::Event::Saved(values) => {
                let before = self.prefs.texts("paths");
                self.change_settings(values.clone(), cx);
                if self.prefs.texts("paths") != before {
                    self.start_scan(cx);
                }
            }
        }
    }

    pub(super) fn open_folder(&self, folder: PathBuf, cx: &mut Context<Self>) {
        let shown = folder.display().to_string();
        let opened = cx.background_spawn(async move {
            std::fs::create_dir_all(&folder)
                .map_err(|error| error.to_string())
                .and_then(|()| {
                    librand_shell::open_folder(&folder).map_err(|error| error.to_string())
                })
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = opened.await {
                tracing::warn!(folder = shown, error, "Could not open a folder");
                let _ = this.update(cx, |this, cx| {
                    this.show_toast(format!("Cannot open {shown}: {error}"), 6000, cx);
                });
            }
        })
        .detach();
    }
}
