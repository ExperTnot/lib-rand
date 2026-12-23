//! Thumbnail quality, the tools that make thumbnails, and their cache.

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, Div, Entity, IntoElement, Task, Window,
    base::input::{InputEvent, InputState},
    component::{checkbox::Checkbox, input::Input},
    div,
    prelude::*,
    px,
};
use librand_core::{constants::THUMB_QUALITY, media::resolve_tool};

use super::{Event, SettingsDialog, Status, help, section_title, select};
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

/// The widths to choose from and which of them is stored; an unusual one is added.
pub(super) fn qualities(stored: i64) -> (Vec<u32>, usize) {
    let mut widths: Vec<u32> = THUMB_QUALITY.iter().map(|(_, width)| *width).collect();
    let stored = u32::try_from(stored).ok().filter(|width| *width > 0);
    let stored = stored.unwrap_or(512);
    let at = widths.iter().position(|width| *width == stored);
    let at = at.unwrap_or_else(|| {
        widths.push(stored);
        widths.len() - 1
    });
    (widths, at)
}

pub(super) fn quality_label(width: u32) -> String {
    let known = THUMB_QUALITY.iter().find(|(_, known)| *known == width);
    let name = known.map_or("Custom", |(name, _)| name);
    format!("{name} ({width} px)")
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
            Checkbox::new("system-thumbnails")
                .label("Use Explorer's thumbnails when ffmpeg is unavailable")
                .checked(self.use_system_thumbs)
                .on_change(cx.listener(|this, on: &bool, _, cx| {
                    this.use_system_thumbs = *on;
                    cx.notify();
                }))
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
