//! The settings: five pages of controls that only take effect with Save.

mod appearance;
mod library;
mod players;
mod randomness;
mod thumbnails;

use std::{collections::BTreeSet, sync::Arc};

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight,
    IntoElement, KeyDownEvent, Pixels, Render, Role, ScrollHandle, SharedString, Task,
    TestSupportExt as _, Window,
    base::{
        input::InputState,
        slider::{SliderEvent, SliderState},
    },
    component::{
        IndexPath, WindowExt as _,
        radio::Radio,
        select::{Select, SelectEvent, SelectState},
    },
    div,
    prelude::*,
    px,
};
use librand_core::{Thumbnails, constants::RESCAN_INTERVALS};
use librand_shell::{CustomPlayer, Player};
use serde_json::Value;

use super::{Status, buttons, close_on_click, help, page_title, section_title, shape};
use crate::{
    icons::Icon,
    prefs::{self, Values},
    theme::{ThemeChoice, palette},
    ui::{self, CONTROL, Usable, icon},
};

const WIDTH: f32 = 780.0;
const HEIGHT: f32 = 560.0;
/// Room that is kept around the dialog.
const MARGIN: f32 = 48.0;

/// The pages, in the order of the list on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    Players,
    Randomness,
    Appearance,
    Thumbnails,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Library,
        Self::Players,
        Self::Randomness,
        Self::Appearance,
        Self::Thumbnails,
    ];

    /// Name, icon and a line about it.
    fn about(self) -> (&'static str, Icon, &'static str) {
        match self {
            Self::Library => (
                "Library",
                Icon::Folder,
                "Folders are scanned recursively for audio and video files.",
            ),
            Self::Players => (
                "Players",
                Icon::Play,
                "Choose which player opens your media. Custom players are added by you.",
            ),
            Self::Randomness => (
                "Randomness",
                Icon::Dice,
                "Karmic dice: media you have seen recently is less likely to be rolled again.",
            ),
            Self::Appearance => (
                "Appearance",
                Icon::Sliders,
                "Theme, layouts and card details.",
            ),
            Self::Thumbnails => (
                "Thumbnails",
                Icon::Image,
                "Thumbnails are cached on disk and generated as you browse.",
            ),
        }
    }
}

/// What the dialog starts with.
pub struct Known {
    pub values: Values,
    pub detected: Vec<Player>,
    /// Items in the library, when that is known.
    pub indexed: Option<u64>,
    pub thumbs: Arc<Thumbnails>,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// The settings to store.
    Saved(Vec<(String, Value)>),
    Rescan,
    ThumbnailsCleared,
    /// The players were searched for again.
    PlayersFound(Vec<Player>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Karma {
    Pool,
    Time,
}

/// What a layout change does to the roll that is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayoutMemory {
    Sticky,
    Fixed,
}

type Choices = Entity<SelectState<Vec<SharedString>>>;

pub struct SettingsDialog {
    page: Page,
    /// Of the list of pages.
    focus: FocusHandle,
    scroll: ScrollHandle,
    thumbs: Arc<Thumbnails>,

    folders: Vec<String>,
    marked_folders: BTreeSet<usize>,
    indexed: Option<u64>,
    scan_on_start: bool,
    interval: Choices,

    detected: Vec<Player>,
    custom: Vec<CustomPlayer>,
    /// Row in the list of detected and custom players.
    marked_player: Option<usize>,
    default_player: String,
    default_choice: Choices,

    karma: Karma,
    window_value: Entity<InputState>,
    window_unit: Choices,
    half_life: Entity<SliderState>,

    theme: ThemeChoice,
    layout_memory: LayoutMemory,
    details: Choices,

    quality: Choices,
    /// The widths of the choices in `quality`.
    widths: Vec<u32>,
    ffmpeg: Entity<InputState>,
    ffprobe: Entity<InputState>,
    tools: thumbnails::Tools,
    use_system_thumbs: bool,
    cache: thumbnails::Cache,

    looking: Option<Task<()>>,
}

impl EventEmitter<Event> for SettingsDialog {}

/// A choice among texts.
fn choices(
    texts: impl IntoIterator<Item = impl Into<SharedString>>,
    chosen: usize,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Choices {
    let texts: Vec<SharedString> = texts.into_iter().map(Into::into).collect();
    cx.new(|cx| SelectState::new(texts, Some(IndexPath::new(chosen)), window, cx))
}

fn chosen(choice: &Choices, cx: &App) -> usize {
    choice.read(cx).selected_index(cx).map_or(0, |at| at.row)
}

fn select(id: &'static str, label: &'static str, state: &Choices, width: f32) -> Div {
    div().w(px(width)).child(
        Select::new(state)
            .id(id)
            .accessibility_label(label)
            .h(px(CONTROL)),
    )
}

/// An option with a bold name and an explanation below.
fn option(radio: Radio, explanation: &'static str, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(radio.font_weight(FontWeight::BOLD))
        .child(help(explanation, cx).pl(px(24.0)))
}

fn radio(
    id: &'static str,
    name: &'static str,
    act: impl Fn(&mut SettingsDialog) + 'static,
    cx: &Context<SettingsDialog>,
) -> Radio {
    Radio::new(id)
        .label(name)
        .on_change(cx.listener(move |this, _: &bool, _, cx| {
            act(this);
            cx.notify();
        }))
}

impl SettingsDialog {
    fn new(page: Page, known: Known, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Known {
            values,
            detected,
            indexed,
            thumbs,
        } = known;
        let interval = prefs::int(&values, "rescan_interval_sec");
        let interval = RESCAN_INTERVALS
            .iter()
            .position(|(_, seconds)| i64::from(*seconds) == interval)
            .unwrap_or(0);
        let (widths, quality) = thumbnails::qualities(prefs::int(&values, "thumb_width"));
        let labels = widths.iter().map(|width| thumbnails::quality_label(*width));
        let labels: Vec<_> = labels.collect();
        let default_choice = choices(["System default"], 0, window, cx);
        cx.subscribe(&default_choice, |this, _, SelectEvent::Confirm(_), cx| {
            this.on_default_player(cx);
        })
        .detach();
        let half_life = cx.new(|_| randomness::half_life_slider(&values));
        cx.subscribe(&half_life, |_, _, _: &SliderEvent, cx| cx.notify())
            .detach();
        let mut this = Self {
            page,
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            folders: prefs::texts(&values, "paths"),
            marked_folders: BTreeSet::new(),
            indexed,
            scan_on_start: prefs::flag(&values, "rescan_on_start"),
            interval: choices(RESCAN_INTERVALS.map(|(name, _)| name), interval, window, cx),
            detected,
            custom: prefs::custom_players(&values),
            marked_player: None,
            default_player: prefs::text(&values, "default_player").to_owned(),
            default_choice,
            karma: if prefs::text(&values, "karma_mode") == "time" {
                Karma::Time
            } else {
                Karma::Pool
            },
            window_value: randomness::window_value(&values, window, cx),
            window_unit: choices(
                ["% of library", "rolls"],
                usize::from(prefs::text(&values, "pool_window_unit") == "count"),
                window,
                cx,
            ),
            half_life,
            theme: ThemeChoice::from_key(prefs::text(&values, "theme")),
            layout_memory: if prefs::text(&values, "layout_memory") == "creation" {
                LayoutMemory::Fixed
            } else {
                LayoutMemory::Sticky
            },
            details: appearance::details_choice(&values, window, cx),
            quality: choices(labels, quality, window, cx),
            widths,
            ffmpeg: thumbnails::tool_field(&values, "ffmpeg_path", window, cx),
            ffprobe: thumbnails::tool_field(&values, "ffprobe_path", window, cx),
            tools: thumbnails::Tools::default(),
            use_system_thumbs: prefs::flag(&values, "native_video_thumbs"),
            cache: thumbnails::Cache::default(),
            thumbs,
            looking: None,
        };
        this.list_default_players(window, cx);
        this.look_for_tools(cx);
        this.measure_cache(cx);
        this
    }

    /// Everything on the pages, as it is stored.
    fn values(&self, cx: &App) -> Vec<(String, Value)> {
        let (window_value, window_unit) = self.pool_window(cx);
        let custom: Vec<Value> = self
            .custom
            .iter()
            .map(|player| serde_json::json!({ "name": player.name, "cmd": player.cmd }))
            .collect();
        let karma = match self.karma {
            Karma::Pool => "pool",
            Karma::Time => "time",
        };
        let layouts = match self.layout_memory {
            LayoutMemory::Sticky => "sticky",
            LayoutMemory::Fixed => "creation",
        };
        let program = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        [
            ("paths", self.folders.clone().into()),
            ("rescan_on_start", self.scan_on_start.into()),
            (
                "rescan_interval_sec",
                RESCAN_INTERVALS[chosen(&self.interval, cx)].1.into(),
            ),
            ("karma_mode", karma.into()),
            ("pool_window_value", window_value.into()),
            ("pool_window_unit", window_unit.into()),
            ("half_life_hours", self.half_life_hours(cx).into()),
            ("theme", self.theme.key().into()),
            ("card_details", self.chosen_details(cx).into()),
            ("layout_memory", layouts.into()),
            ("thumb_width", self.widths[chosen(&self.quality, cx)].into()),
            ("native_video_thumbs", self.use_system_thumbs.into()),
            ("ffmpeg_path", program(&self.ffmpeg).into()),
            ("ffprobe_path", program(&self.ffprobe).into()),
            ("custom_players", custom.into()),
            ("default_player", self.default_player.clone().into()),
        ]
        .into_iter()
        .map(|(name, value): (&str, Value)| (name.to_owned(), value))
        .collect()
    }

    fn save(&self, cx: &mut Context<Self>) {
        tracing::info!("Settings saved");
        let values = self.values(cx);
        cx.emit(Event::Saved(values));
    }

    fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.scroll.set_offset(gpui_kit::point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn pages(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let rows = Page::ALL.map(|page| {
            let (name, picture, _) = page.about();
            let shown = page == self.page;
            let color = if shown { p.accent } else { p.muted };
            div()
                .id(name)
                .test_support()
                .role(Role::Tab)
                .aria_label(name)
                .aria_selected(shown)
                .h(px(36.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(6.0))
                .map(|row| {
                    if shown {
                        row.bg(p.accent_soft).text_color(p.accent)
                    } else {
                        row.hover(|row| row.bg(p.hover))
                    }
                })
                .child(icon(picture, 18.0, color))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| this.show_page(page, cx)))
        });
        div()
            .id("settings-pages")
            .role(Role::TabList)
            .aria_label("Settings pages")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let at = this.page as usize;
                let next = match event.keystroke.key.as_str() {
                    "up" => at.checked_sub(1),
                    "down" => Some(at + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(page) = next.and_then(|next| Page::ALL.get(next)) {
                    this.show_page(*page, cx);
                }
            }))
            .w(px(170.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(rows)
    }

    fn footer(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let cancel = close_on_click(ui::push("cancel-settings", "Cancel", Usable::Yes, cx));
        let save = ui::primary("save-settings", "Save", Usable::Yes, cx).on_click(cx.listener(
            |this, _, window, cx| {
                this.save(cx);
                window.close_dialog(cx);
            },
        ));
        buttons([cancel, save])
            .flex_shrink_0()
            .px(px(16.0))
            .py(px(10.0))
            .bg(p.bar)
            .border_t_1()
            .border_color(p.border)
            .rounded_b(px(7.0))
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (name, _, about) = self.page.about();
        let page: AnyElement = match self.page {
            Page::Library => self.library_page(cx).into_any_element(),
            Page::Players => self.players_page(cx).into_any_element(),
            Page::Randomness => self.randomness_page(cx).into_any_element(),
            Page::Appearance => self.appearance_page(cx).into_any_element(),
            Page::Thumbnails => self.thumbnails_page(cx).into_any_element(),
        };
        let height: Pixels = px(HEIGHT).min(window.viewport_size().height - px(MARGIN));
        div()
            .id("settings-dialog")
            .test_support()
            .role(Role::Group)
            .aria_label("Settings")
            .h(height)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pl(px(12.0))
                    .pt(px(12.0))
                    .flex()
                    .child(self.pages(cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .id("settings-page")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(
                                        div()
                                            .min_h_full()
                                            .px(px(24.0))
                                            .pt(px(4.0))
                                            .pb(px(16.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.0))
                                            .child(page_title(name))
                                            .child(help(about, cx).mb(px(8.0)))
                                            .child(page),
                                    ),
                            )
                            .child(ui::scrollbar(&self.scroll, cx)),
                    ),
            )
            .child(Self::footer(cx))
    }
}

/// Opens the settings; they tell what happens with [`Event`]s.
pub fn open(page: Page, known: Known, window: &mut Window, cx: &mut App) -> Entity<SettingsDialog> {
    let view = cx.new(|cx| SettingsDialog::new(page, known, window, cx));
    let shown = view.clone();
    let focus = view.read(cx).focus.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let entered = shown.clone();
        shape(dialog, px(WIDTH), cx)
            .p_0()
            .child(shown.clone())
            .on_ok(move |_, _, cx| {
                entered.update(cx, |dialog, cx| dialog.save(cx));
                true
            })
    });
    focus.focus(window, cx);
    view
}
