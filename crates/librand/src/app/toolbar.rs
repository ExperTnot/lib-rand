//! The toolbar, and the bar at the bottom that takes over the navigation in a narrow
//! window.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Context, Focusable as _, FontWeight,
    IntoElement, SharedString, TestSupportExt as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
        input::Input,
    },
    div,
    prelude::*,
    px, relative,
};
use librand_core::Kind;

use super::{MainWindow, View, rolls::Step};
use crate::{
    dialogs::settings::Page,
    format::{items, thousands},
    icons::Icon,
    theme::{TEXT, palette},
    ui::{self, BAR_CONTROL, Usable, icon, kit_icon, separator, text_tool, tool},
};

/// Below this window width the type filters show only icons,
const WIDE: f32 = 1100.0;
/// below this one the dice, the count and the label of the roll button go,
const MEDIUM: f32 = 980.0;
/// and below this one the navigation moves to the bottom.
const NARROW: f32 = 760.0;

const SEARCH_TIP: &str =
    "Search titles and paths (Ctrl+F)\nSpace = AND, | = OR. Example: summer 2023 | winter";
const CODEC_TIP: &str = if cfg!(windows) {
    "Slow thumbnails: ffmpeg was not found, so video thumbnails are taken from Explorer.\n\
     Click to set it up under Settings ▸ Thumbnails."
} else {
    "No video thumbnails: ffmpeg was not found.\n\
     Click to set it up under Settings ▸ Thumbnails."
};

/// How much of the text on the toolbar fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Room {
    Narrow,
    Medium,
    Wide,
    Full,
}

/// What the bars show at the window's width.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bars {
    room: Room,
    navigation: bool,
    /// Whether the navigation is in a bar of its own at the bottom.
    pub(super) bottom: bool,
}

impl Bars {
    pub(super) fn new(width: f32, window: &MainWindow) -> Self {
        let room = match width {
            width if width < NARROW => Room::Narrow,
            width if width < MEDIUM => Room::Medium,
            width if width < WIDE => Room::Wide,
            _ => Room::Full,
        };
        let navigation = window.view == View::Grid && !window.batches.is_empty();
        Self {
            room,
            navigation,
            bottom: navigation && room == Room::Narrow,
        }
    }
}

impl MainWindow {
    pub(super) fn top_bar(
        &self,
        bars: Bars,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = palette(cx);
        let roomy = bars.room >= Room::Wide;
        let count =
            (roomy && self.counts.total > 0).then(|| self.count_label(cx).into_any_element());
        let scan = self
            .scan
            .clone()
            .filter(|_| bars.room > Room::Narrow)
            .map(|text| {
                div()
                    .id("scan-label")
                    .test_support()
                    .aria_label(text.clone())
                    .min_w(px(60.0))
                    .max_w(px(260.0))
                    .px(px(2.0))
                    .text_size(px(12.0))
                    .text_color(p.faint)
                    .truncate()
                    .child(text)
            });
        let navigation = (bars.navigation && !bars.bottom).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                .child(self.roll_navigation(cx))
                .children(self.page_navigation(cx))
        });
        div()
            .id("toolbar")
            .test_support()
            .role(gpui_kit::Role::Toolbar)
            .aria_label("Toolbar")
            .flex_shrink_0()
            .w_full()
            .px(px(10.0))
            .pt(px(8.0))
            .pb(px(7.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .bg(p.bar)
            .border_b_1()
            .border_color(p.border)
            .when(roomy, |bar| {
                bar.child(
                    div()
                        .id("brand")
                        .test_support()
                        .child(icon(Icon::Dice, 20.0, p.accent)),
                )
            })
            .child(self.search_field(window, cx))
            .child(self.kind_filters(bars, cx))
            .children(count)
            .children(scan)
            .child(div().flex_1().min_w_0())
            .children(navigation)
            .child(self.layout_button(bars, cx))
            .child(self.roll_button(bars, cx))
            .child(
                tool(
                    "settings",
                    Icon::Settings,
                    "Settings (Ctrl+,)",
                    Usable::Yes,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_settings(Page::Library, window, cx);
                })),
            )
            .when(self.ffmpeg_missing, |bar| {
                bar.child(
                    tool("no-ffmpeg", Icon::Warning, CODEC_TIP, Usable::Yes, cx)
                        .icon(kit_icon(Icon::Warning, 16.0, p.warning))
                        .accessibility_label("ffmpeg was not found")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings(Page::Thumbnails, window, cx);
                        })),
                )
            })
    }

    fn search_field(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let match_case = !self.prefs.flag("ignore_case");
        let small = |id: &'static str, picture, tip: &'static str, color| {
            tool(id, picture, tip, Usable::Yes, cx)
                .size(px(24.0))
                .rounded(px(5.0))
                .icon(kit_icon(picture, 14.0, color))
                .tab_stop(false)
        };
        let clear = self.filters_dirty(cx).then(|| {
            small(
                "clear-filters",
                Icon::Close,
                "Clear search and filters (Esc)",
                p.faint,
            )
            .on_click(cx.listener(|this, _, window, cx| this.reset_filters(window, cx)))
        });
        let case_color = if match_case { p.accent } else { p.faint };
        let case = small("match-case", Icon::Case, "Match case", case_color)
            .icon(kit_icon(Icon::Case, 16.0, case_color))
            .toggled(match_case)
            .when(match_case, |button| button.bg(p.accent_soft))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_case(window, cx)));
        div()
            .id("search-field")
            .flex_1()
            .flex_basis(px(440.0))
            .min_w(px(120.0))
            .max_w(px(440.0))
            .h(px(BAR_CONTROL))
            .pl(px(8.0))
            .pr(px(4.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .rounded(px(8.0))
            .bg(p.bg)
            .border_1()
            .border_color(if focused { p.accent } else { p.border })
            .when(!focused, |field| {
                field.hover(|field| field.border_color(p.border_strong))
            })
            .child(icon(Icon::Search, 14.0, p.faint))
            .child(
                Input::new(&self.search)
                    .id("search")
                    .aria_label("Search")
                    .appearance(false)
                    .h(px(BAR_CONTROL - 2.0))
                    .px(px(2.0))
                    .text_size(px(TEXT))
                    .flex_1()
                    .min_w_0(),
            )
            .children(clear)
            .child(case)
            .tooltip(ui::tooltip_text(SEARCH_TIP.into()))
    }

    fn kind_filters(&self, bars: Bars, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let button = |kind: Kind, cx: &mut Context<Self>| {
            let (id, label, picture, setting, tip) = match kind {
                Kind::Video => (
                    "filter-video",
                    "Video",
                    Icon::Video,
                    "filter_video",
                    "Include video files",
                ),
                Kind::Audio => (
                    "filter-audio",
                    "Audio",
                    Icon::Audio,
                    "filter_audio",
                    "Include audio files",
                ),
            };
            let on = self.prefs.flag(setting);
            let clear = p.hover.opacity(0.0);
            let colors = ButtonCustomVariant::new(cx)
                .color(clear)
                .foreground(p.faint)
                .hover(p.hover)
                .hover_foreground(p.muted)
                .active(p.pressed);
            Button::new(id)
                .custom(colors)
                .bg(if on { p.card } else { clear })
                .h(px(26.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .text_size(px(TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .when(on, |button| button.text_color(p.text))
                .icon(kit_icon(picture, 14.0, if on { p.accent } else { p.faint }))
                .when(bars.room == Room::Full, |button| button.label(label))
                .accessibility_label(label)
                .toggled(on)
                .tooltip(tip)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.toggle_kind(kind, window, cx);
                }))
        };
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(p.bg)
            .border_1()
            .border_color(p.border)
            .child(button(Kind::Video, cx))
            .child(button(Kind::Audio, cx))
    }

    /// "21 items", or "3 of 21" when some do not match.
    pub(super) fn count_text(&self) -> String {
        let counts = self.counts;
        if counts.matched == counts.total {
            items(counts.total)
        } else {
            format!(
                "{} of {}",
                thousands(counts.matched),
                thousands(counts.total)
            )
        }
    }

    fn count_label(&self, cx: &App) -> impl IntoElement + use<> {
        let text = SharedString::from(self.count_text());
        div()
            .id("count")
            .test_support()
            .aria_label(text.clone())
            .flex_shrink_0()
            .px(px(2.0))
            .text_size(px(12.0))
            .text_color(palette(cx).faint)
            .child(text)
            .tooltip(ui::tooltip_text(
                "Library items matching the search and type filters".into(),
            ))
    }

    fn roll_navigation(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (roll, rolls) = (self.batch, self.batches.len());
        let mut tip = "Roll details (Ctrl+I)".to_owned();
        if let Some(rolled) = self.rolled_at() {
            tip = format!("{tip}\nRolled {rolled}");
        }
        let step = |id, picture, tip, step: Step, usable: bool, cx: &mut Context<Self>| {
            tool(id, picture, tip, usable.into(), cx)
                .on_click(cx.listener(move |this, _, _, cx| this.step_roll(step, cx)))
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .child(step(
                "previous-roll",
                Icon::ChevronLeft,
                "Previous roll (Alt+←)",
                Step::Back,
                roll > 0,
                cx,
            ))
            .child(
                text_tool("roll-number", Usable::Yes, cx)
                    .px(px(6.0))
                    .label(format!("{} / {rolls}", roll + 1))
                    .tooltip(tip)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_roll_details(window, cx);
                    })),
            )
            .child(step(
                "next-roll",
                Icon::ChevronRight,
                "Next roll (Alt+→)",
                Step::On,
                roll + 1 < rolls,
                cx,
            ))
    }

    fn page_navigation(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (page, pages) = (self.page, self.pages(cx));
        if pages < 2 {
            return None;
        }
        let step = |id, picture, tip, step: Step, usable: bool, cx: &mut Context<Self>| {
            tool(id, picture, tip, usable.into(), cx)
                .on_click(cx.listener(move |this, _, _, cx| this.step_page(step, cx)))
        };
        let number = SharedString::from(format!("{} / {pages}", page + 1));
        Some(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .child(separator(px(20.0), cx))
                .child(div().w(px(4.0)))
                .child(step(
                    "previous-page",
                    Icon::ChevronUp,
                    "Previous page (PgUp)",
                    Step::Back,
                    page > 0,
                    cx,
                ))
                .child(
                    div()
                        .id("page-number")
                        .test_support()
                        .aria_label(number.clone())
                        .px(px(4.0))
                        .text_color(palette(cx).muted)
                        .child(number),
                )
                .child(step(
                    "next-page",
                    Icon::ChevronDown,
                    "Next page (PgDn)",
                    Step::On,
                    page + 1 < pages,
                    cx,
                )),
        )
    }

    fn layout_button(&self, bars: Bars, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = palette(cx).muted;
        let (picture, label) = match self.view {
            View::Feed => (Icon::Feed, "Feed".to_owned()),
            View::Grid => {
                let (rows, cols) = self.shown_preset(cx);
                (Icon::Grid, (rows * cols).to_string())
            }
        };
        div()
            .relative()
            .flex_shrink_0()
            .child(
                text_tool("layout", Usable::Yes, cx)
                    .icon(kit_icon(picture, 16.0, muted))
                    .accessibility_label(format!("Layout: {label}"))
                    .map(|button| {
                        if bars.room > Room::Narrow {
                            button.px(px(10.0)).label(label)
                        } else {
                            button.w(px(36.0))
                        }
                    })
                    .tooltip("Layout: how many items each roll shows, or the endless feed")
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_layout_menu(window, cx);
                    })),
            )
            .children(
                self.layout_popup()
                    .map(|menu| div().absolute().left_0().top_full().child(menu)),
            )
    }

    fn roll_tip(&self) -> &'static str {
        if self.view == View::Feed {
            "Shuffle the feed (Ctrl+R)"
        } else if self.can_roll() {
            "Roll a new set (Ctrl+R)"
        } else if self.scan.is_some() {
            "Waiting for the library to finish indexing"
        } else {
            "The library is empty. Add a folder first (Ctrl+O)"
        }
    }

    fn roll_button(&self, bars: Bars, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let usable = self.can_roll();
        let label = match self.view {
            View::Grid => "Roll",
            View::Feed => "Shuffle",
        };
        let color = if usable { p.on_accent } else { p.faint };
        Button::new("roll")
            .primary()
            .h(px(BAR_CONTROL))
            .flex_shrink_0()
            .rounded(px(8.0))
            .text_size(px(TEXT))
            .font_weight(FontWeight(650.0))
            .icon(kit_icon(Icon::Dice, 16.0, color))
            .map(|button| {
                if bars.room >= Room::Wide {
                    button.pl(px(11.0)).pr(px(14.0)).label(label)
                } else {
                    button.w(px(46.0))
                }
            })
            .accessibility_label(label)
            .disabled(!usable)
            .when(!usable, |button| button.bg(p.border).text_color(p.faint))
            .tooltip(self.roll_tip())
            .on_click(cx.listener(|this, _, window, cx| this.roll(window, cx)))
    }

    /// A thin line that runs under the toolbar while the library is scanned.
    pub(super) fn scan_line(&self, cx: &App) -> Option<AnyElement> {
        self.scan.as_ref()?;
        let accent = palette(cx).accent;
        let line = div()
            .id("scan-line")
            .test_support()
            .role(gpui_kit::Role::ProgressIndicator)
            .aria_label("Scanning the library")
            .flex_shrink_0()
            .relative()
            .w_full()
            .h(px(2.0))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(relative(0.25))
                    .bg(accent)
                    .with_animation(
                        "scan",
                        Animation::new(Duration::from_millis(1600)).repeat(),
                        |chunk, progress| chunk.left(relative(progress * 1.25 - 0.25)),
                    ),
            );
        Some(line.into_any_element())
    }

    pub(super) fn bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        div()
            .id("bottom-bar")
            .test_support()
            .flex_shrink_0()
            .w_full()
            .px(px(10.0))
            .py(px(4.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .bg(p.bar)
            .border_t_1()
            .border_color(p.border)
            .child(self.roll_navigation(cx))
            .child(div().flex_1())
            .children(self.page_navigation(cx))
    }
}
