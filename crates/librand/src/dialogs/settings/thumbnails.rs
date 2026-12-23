//! Thumbnail quality, the tools that make thumbnails, and their cache.

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, Div, Entity, IntoElement, Task, Window,
    base::input::{InputEvent, InputState},
    component::input::Input,
    div,
    prelude::*,
    px,
};
use librand_core::{constants::THUMB_QUALITY, media::resolve_tool};

use super::{Choice, Event, SettingsDialog, Status, help, section_title, select};
use crate::{
    dialogs::{Question, confirm, muted, pick_program, status_line},
    format::{cache_size, thousands},
    prefs::{self, Values},
    theme::TEXT,
    ui::{self, CONTROL, Usable},
};

const NO_FFMPEG: &str = if cfg!(windows) {
    "Not found. Video thumbnails are taken from Explorer, which is slower and knows fewer formats."
} else {
    "Not found. Videos have no thumbnails without it."
};
const NO_FFPROBE: &str = "Not found. Video thumbnails use a fixed position.";

/// Where the tools were found.
#[derive(Default)]
pub(super) struct Tools {
    ffmpeg: Option<Status>,
    ffprobe: Option<Status>,
    looking: Option<Task<()>>,
}

/// What is known about the cache.
#[derive(Default)]
pub(super) struct Cache {
    text: String,
    filled: bool,
}

/// The widths to choose from; an unusual one that is stored is added.
pub(super) fn qualities(draft: &Values) -> Vec<Choice> {
    let quality = |name: &str, width: u32| Choice::new(format!("{name} ({width} px)"), width);
    let mut choices: Vec<_> = THUMB_QUALITY
        .into_iter()
        .map(|(name, width)| quality(name, width))
        .collect();
    let stored = u32::try_from(prefs::int(draft, "thumb_width")).unwrap_or(0);
    if THUMB_QUALITY.iter().all(|(_, width)| *width != stored) {
        choices.push(quality("Custom", stored));
    }
    choices
}

pub(super) fn tool_field(
    values: &Values,
    setting: &str,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Entity<InputState> {
    let stored = prefs::text(values, setting).to_owned();
    let field = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Auto-detect")
            .default_value(stored)
    });
    cx.subscribe(&field, |this, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            this.look_for_tools(cx);
        }
    })
    .detach();
    field
}

impl SettingsDialog {
    pub(super) fn look_for_tools(&mut self, cx: &mut Context<Self>) {
        let paths = [&self.ffmpeg, &self.ffprobe].map(|field| field.read(cx).value());
        let found = cx.background_spawn(async move {
            let [ffmpeg, ffprobe] = paths;
            let look = |path: &str, name: &str, missing: &'static str| match resolve_tool(
                path.trim(),
                name,
            ) {
                Some(found) => Status::Good(format!("Using {}", found.display()).into()),
                None => Status::Warning(missing.into()),
            };
            Tools {
                ffmpeg: Some(look(&ffmpeg, "ffmpeg", NO_FFMPEG)),
                ffprobe: Some(look(&ffprobe, "ffprobe", NO_FFPROBE)),
                looking: None,
            }
        });
        self.tools.looking = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            // Fails only when the dialog is gone.
            let _ = this.update(cx, |this, cx| {
                this.tools = found;
                cx.notify();
            });
        }));
    }

    pub(super) fn measure_cache(&self, cx: &mut Context<Self>) {
        let thumbs = Arc::clone(&self.thumbs);
        let stats = cx.background_spawn(async move { thumbs.stats() });
        cx.spawn(async move |this, cx| {
            let stats = stats.await;
            let _ = this.update(cx, |this, cx| {
                match stats {
                    Ok(stats) => {
                        this.cache.filled = stats.count > 0;
                        this.cache.text = if stats.count > 0 {
                            let count = thousands(stats.count);
                            format!("{count} thumbnails, {}", cache_size(stats.bytes))
                        } else {
                            "Cache is empty".to_owned()
                        };
                    }
                    Err(error) => tracing::warn!(%error, "Could not measure the thumbnails"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_to_clear(&self, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: "Clear thumbnail cache",
            text: "Delete all cached thumbnails?",
            info: "They are regenerated as you browse, which can be slow for videos.",
            confirm: "Clear cache",
        };
        let this = cx.weak_entity();
        confirm::open(
            question,
            move |_, cx| {
                let _ = this.update(cx, |this, cx| this.clear_cache(cx));
            },
            window,
            cx,
        );
    }

    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        self.cache.filled = false;
        let thumbs = Arc::clone(&self.thumbs);
        let cleared = cx.background_spawn(async move {
            let count = thumbs.stats().map(|stats| stats.count).unwrap_or_default();
            thumbs.clear().map(|freed| (freed, count))
        });
        cx.spawn(async move |this, cx| {
            let cleared = cleared.await;
            let _ = this.update(cx, |this, cx| {
                match cleared {
                    Ok((freed, count)) => {
                        tracing::info!(count, freed, "Thumbnail cache cleared");
                        let count = thousands(count);
                        this.cache.text =
                            format!("Freed {} ({count} thumbnails)", cache_size(freed));
                    }
                    Err(error) => tracing::warn!(%error, "Could not clear the thumbnails"),
                }
                cx.emit(Event::ThumbnailsCleared);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn tool_row(
        name: &'static str,
        about: &'static str,
        field: &Entity<InputState>,
        status: Option<&Status>,
        cx: &mut Context<Self>,
    ) -> Div {
        let picked = field.clone();
        let browse = ui::push((name, 1_usize), "Browse…", Usable::Yes, cx)
            .accessibility_label(format!("Browse for {name}"))
            .on_click(move |_, window, cx| {
                pick_program(&picked, "Choose executable", window, cx);
            });
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(name)
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id((name, 0_usize))
                            .flex_1()
                            .child(
                                Input::new(field)
                                    .id(name)
                                    .aria_label(name)
                                    .h(px(CONTROL))
                                    .text_size(px(TEXT)),
                            )
                            .tooltip(ui::tooltip_text(about.into())),
                    )
                    .child(browse),
            )
            .children(status.map(|status| status_line(status, cx)))
    }

    pub(super) fn thumbnails_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let clear = ui::push(
            "clear-cache",
            "Clear thumbnail cache",
            self.cache.filled.into(),
            cx,
        )
        .on_click(cx.listener(|this, _, window, cx| this.ask_to_clear(window, cx)));
        // Only Windows has thumbnails of its own.
        let system = cfg!(windows).then(|| {
            let name = "Use Explorer's thumbnails when ffmpeg is unavailable";
            self.checkbox("system-thumbnails", name, "native_video_thumbs", cx)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child("Quality")
                    .child(select("quality", "Quality", &self.quality, 200.0)),
            )
            .child(help(
                "Higher quality looks sharper in large layouts but uses more disk space and \
                 takes longer to generate. Changing it creates new thumbnails.",
                cx,
            ))
            .child(section_title("Video tools").mt(px(12.0)))
            .child(Self::tool_row(
                "ffmpeg",
                "Generates video thumbnails quickly.",
                &self.ffmpeg,
                self.tools.ffmpeg.as_ref(),
                cx,
            ))
            .child(
                Self::tool_row(
                    "ffprobe",
                    "Picks a good moment of each video to show.",
                    &self.ffprobe,
                    self.tools.ffprobe.as_ref(),
                    cx,
                )
                .mt(px(4.0)),
            )
            .children(system.map(|system| div().mt(px(4.0)).child(system)))
            .child(section_title("Cache").mt(px(12.0)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(clear)
                    .child(muted(self.cache.text.clone(), cx)),
            )
    }
}
