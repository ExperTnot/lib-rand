//! Changing settings, and what follows from each change.

use std::path::Path;

use gpui_kit::{AppContext as _, Context};
use serde_json::Value;

use super::{MainWindow, logged};
use crate::{
    backend::Backend,
    card::Details,
    format::Roots,
    theme::{self, ThemeChoice},
};

impl MainWindow {
    pub(super) fn theme_choice(&self) -> ThemeChoice {
        ThemeChoice::from_key(self.prefs.text("theme"))
    }

    pub(super) fn choose_theme(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        tracing::info!(theme = choice.key(), "Theme chosen");
        self.change_settings([("theme", choice.key().into())], cx);
    }

    /// Changes settings and applies the ones that were different.
    pub(super) fn change_settings<K: Into<String>>(
        &mut self,
        new: impl IntoIterator<Item = (K, Value)>,
        cx: &mut Context<Self>,
    ) {
        for name in self.prefs.set_many(new) {
            tracing::debug!(name, "Setting changed");
            match name.as_str() {
                "theme" => theme::apply(self.theme_choice(), cx),
                "card_details" => {
                    let details = Details::from_key(self.prefs.text("card_details"));
                    self.deck
                        .update(cx, |deck, cx| deck.set_details(details, cx));
                }
                "rescan_interval_sec" => self.schedule_rescans(cx),
                "ffmpeg_path" | "ffprobe_path" | "native_video_thumbs" => {
                    // Files that failed before may work now.
                    self.reload_pictures_after(
                        |backend| {
                            logged("forget failed thumbnails", backend.thumbs.clear_failures());
                        },
                        cx,
                    );
                    self.find_tools(cx);
                }
                "thumb_width" => self.reload_pictures_after(|_| {}, cx),
                "paths" => {
                    let roots = Roots::new(&self.prefs.texts("paths"));
                    self.deck.update(cx, |deck, cx| deck.set_roots(roots, cx));
                    self.start_scan(cx);
                }
                _ => {}
            }
        }
        cx.notify();
    }

    /// Loads the pictures anew once `job` and the changes of settings before it are done.
    /// Any earlier, they would come back as they were.
    pub(super) fn reload_pictures_after(
        &self,
        job: impl FnOnce(&Backend) + Send + 'static,
        cx: &Context<Self>,
    ) {
        let reload = |this: &mut Self, (), cx: &mut Context<Self>| {
            this.images.update(cx, |images, cx| images.clear(cx));
        };
        self.ask(
            |backend| {
                job(backend);
                Some(())
            },
            reload,
            cx,
        )
        .detach();
    }

    pub(super) fn open_folder(&self, folder: &Path, cx: &mut Context<Self>) {
        let (shown, folder) = (folder.display().to_string(), folder.to_owned());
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
