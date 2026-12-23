//! The bar above the cards: search, filters, number of cards, rolls and settings.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, App, ClickEvent, Context, IntoElement, TestSupportExt as _,
    Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::Input,
    },
    div,
    prelude::*,
    px, relative,
};
use librand_core::Kind;

use super::{MainWindow, View, menus::Place, rolls::Step};
use crate::{
    format::{count, items, thousands},
    icons::Icon,
    theme::{TEXT, palette},
    ui::{BAR_CONTROL, Usable, icon, kit_icon, text_tool, tool},
};

/// In narrower windows icons take the place of some words.
const WIDE: f32 = 900.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Narrow,
    Wide,
}

const NO_FFMPEG: &str = if cfg!(windows) {
    "ffmpeg was not found, so video thumbnails take longer. Open settings"
} else {
    "ffmpeg was not found, so videos have no thumbnails. Open settings"
};

impl MainWindow {
    pub(super) fn toolbar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = palette(cx);
        let room = match f32::from(window.viewport_size().width) {
            width if width < WIDE => Room::Narrow,
            _ => Room::Wide,
        };
        let wide = room == Room::Wide;
        let rolled = !self.batches.is_empty();
        let steps = (rolled && self.view == View::Grid).then(|| self.steps(cx));
        let past = rolled.then(|| {
            let button = if wide {
                text_tool("past-rolls", Usable::Yes, cx).label("Past rolls")
            } else {
                tool("past-rolls", Icon::History, "Past rolls", Usable::Yes, cx)
            };
            self.menu_button(button.tooltip("Past rolls (Ctrl+H)"), Place::Past, cx)
        });
        let settings = tool(
            "settings",
            Icon::Settings,
            "Settings (Ctrl+,)",
            Usable::Yes,
            cx,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            this.open_settings(window, cx);
        }));
        let no_ffmpeg = matches!(self.tools, Some((None, _))).then(|| {
            tool("no-ffmpeg", Icon::Warning, NO_FFMPEG, Usable::Yes, cx)
                .icon(kit_icon(Icon::Warning, 16.0, p.warning))
                .on_click(cx.listener(|this, _, window, cx| {
                    let page = this.open_settings(window, cx);
                    page.update(cx, |page, cx| page.focus_ffmpeg(window, cx));
                }))
        });
        h_flex()
            .id("toolbar")
            .test_support()
            .role(gpui_kit::Role::Toolbar)
            .aria_label("Toolbar")
            .relative()
            .flex_shrink_0()
            .w_full()
            .px(px(10.0))
            .pt(px(8.0))
            .pb(px(7.0))
            .gap(px(if wide { 10.0 } else { 6.0 }))
            .bg(p.bar)
            .border_b_1()
            .border_color(p.border)
            .child(self.search_field(room, cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap(px(12.0))
                    .child(self.kind_box(Kind::Video, room, cx))
                    .child(self.kind_box(Kind::Audio, room, cx)),
            )
            .child(self.cards_button(room, cx))
            .child(self.roll_button(cx))
            .child(div().flex_1().min_w_0())
            .children(steps)
            .children(past)
            .children(no_ffmpeg)
            .child(settings)
            .children(self.scan.is_some().then(|| scan_line(cx)))
    }

    fn search_field(&self, room: Room, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let small = |id: &'static str, picture, tip: &'static str, color| {
            tool(id, picture, tip, Usable::Yes, cx)
                .size(px(24.0))
                .rounded(px(5.0))
                .icon(kit_icon(picture, 16.0, color))
        };
        let count = self.counts.filter(|counts| counts.total > 0).map(|counts| {
            let (text, color) = match counts.matched {
                0 => ("No matches".to_owned(), p.text),
                matched => (items(matched), p.faint),
            };
            let short = thousands(counts.matched);
            div()
                .id("count")
                .test_support()
                .role(gpui_kit::Role::Status)
                .aria_label(text.clone())
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(color)
                .child(if room == Room::Wide { text } else { short })
        });
        let clear = self.filters_dirty(cx).then(|| {
            let tip = "Clear search and filters (Esc)";
            small("clear-filters", Icon::Close, tip, p.muted)
                .on_click(cx.listener(|this, _, window, cx| this.reset_filters(window, cx)))
        });
        let match_case = !self.prefs.flag("ignore_case");
        let case_color = if match_case { p.accent } else { p.muted };
        let case = small("match-case", Icon::Case, "Match case", case_color)
            .toggled(match_case)
            .when(match_case, |button| button.bg(p.accent_soft))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_case(window, cx)));
        div()
            .flex_1()
            .flex_basis(px(560.0))
            .min_w(px(120.0))
            .max_w(px(560.0))
            .child(
                Input::new(&self.search)
                    .id("search")
                    .aria_label("Search")
                    .h(px(BAR_CONTROL))
                    .rounded(px(8.0))
                    .bg(p.bg)
                    .pr(px(4.0))
                    .text_size(px(TEXT))
                    .prefix(icon(Icon::Search, 14.0, p.faint))
                    .suffix(
                        h_flex()
                            .gap(px(4.0))
                            .children(count)
                            .children(clear)
                            .child(case),
                    ),
            )
    }

    fn kind_box(&self, kind: Kind, room: Room, cx: &mut Context<Self>) -> Checkbox {
        let (id, name, picture, setting) = match kind {
            Kind::Video => ("filter-video", "Video", Icon::Video, "filter_video"),
            Kind::Audio => ("filter-audio", "Audio", Icon::Audio, "filter_audio"),
        };
        Checkbox::new(id)
            .flex_shrink_0()
            .text_size(px(TEXT))
            .checked(self.prefs.flag(setting))
            .accessibility_label(name)
            .map(|check| {
                if room == Room::Wide {
                    check.label(name)
                } else {
                    let color = palette(cx).muted;
                    check.child(icon(picture, 16.0, color)).tooltip(name)
                }
            })
            .on_change(cx.listener(move |this, _: &bool, window, cx| {
                this.toggle_kind(kind, window, cx);
            }))
    }

    /// A button that opens and closes the menu under it.
    fn menu_button(
        &self,
        button: Button,
        place: Place,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let popup = self.popup(place);
        div()
            .relative()
            .flex_shrink_0()
            .child(
                button
                    .aria_expanded(popup.is_some())
                    // The press closes an open menu, so the release is too late to toggle it.
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.toggle_menu(place, window, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if !matches!(event, ClickEvent::Mouse(_)) {
                            this.toggle_menu(place, window, cx);
                        }
                    })),
            )
            .children(popup.map(|menu| div().absolute().left_0().top_full().child(menu)))
    }

    fn cards_button(&self, room: Room, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let cards = self.cards_per_roll();
        let label = match self.view {
            View::Feed => "Feed".to_owned(),
            View::Grid if room == Room::Wide => count(cards, "card"),
            View::Grid => cards.to_string(),
        };
        let button = text_tool("cards", Usable::Yes, cx)
            .px(px(8.0))
            .accessibility_label(format!("Cards per roll: {label}"))
            .label(label)
            .dropdown_caret(true)
            .tooltip("Number of cards, or the feed");
        self.menu_button(button, Place::Cards, cx)
    }

    fn roll_button(&self, cx: &mut Context<Self>) -> Button {
        let p = palette(cx);
        let usable = self.can_roll();
        let label = match self.view {
            View::Grid => "Roll",
            View::Feed => "Shuffle",
        };
        Button::new("roll")
            .primary()
            .h(px(BAR_CONTROL))
            .px(px(16.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .text_size(px(TEXT))
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .label(label)
            .tooltip(format!("{label} (R)"))
            .disabled(!usable)
            .when(!usable, |button| button.bg(p.border).text_color(p.faint))
            .on_click(cx.listener(|this, _, window, cx| this.roll(window, cx)))
    }

    /// Back and forward through the rolls.
    fn steps(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id, picture, tip, step: Step| {
            let usable = self.neighbour(step).is_some();
            tool(id, picture, tip, usable.into(), cx)
                .on_click(cx.listener(move |this, _, _, cx| this.step_roll(step, cx)))
        };
        h_flex()
            .flex_shrink_0()
            .child(button(
                "previous-roll",
                Icon::ChevronLeft,
                "Previous roll (Alt+←)",
                Step::Back,
            ))
            .child(button(
                "next-roll",
                Icon::ChevronRight,
                "Next roll (Alt+→)",
                Step::On,
            ))
    }
}

/// Runs along the lower edge of the bar while the library is scanned.
fn scan_line(cx: &App) -> impl IntoElement + use<> {
    div()
        .id("scan-line")
        .test_support()
        .role(gpui_kit::Role::ProgressIndicator)
        .aria_label("Scanning the library")
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(-1.0))
        .h(px(2.0))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.25))
                .bg(palette(cx).accent)
                .with_animation(
                    "scan",
                    Animation::new(Duration::from_millis(1600))
                        .repeat()
                        .with_max_fps(30.0),
                    |chunk, progress| chunk.left(relative(progress * 1.25 - 0.25)),
                ),
        )
}
