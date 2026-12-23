//! The settings: five pages of controls that only take effect with Save.

mod appearance;
mod library;
mod players;
mod randomness;
mod thumbnails;

use std::{collections::BTreeSet, sync::Arc};

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, EventEmitter, FocusHandle,
    FontWeight, IntoElement, KeyDownEvent, Pixels, Render, Role, ScrollHandle, SharedString, Task,
    TestSupportExt as _, Window,
    base::{
        input::InputState,
        slider::{SliderEvent, SliderState},
    },
    component::{
        IndexPath, WindowExt as _,
        checkbox::Checkbox,
        radio::Radio,
        searchable_list::SearchableListItem,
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
    Saved(Values),
    Rescan,
    ThumbnailsCleared,
    /// The players were searched for again.
    PlayersFound(Vec<Player>),
}

/// An entry of a drop-down list, and what is stored for it.
#[derive(Debug, Clone)]
struct Choice {
    name: SharedString,
    value: Value,
}

impl Choice {
    fn new(name: impl Into<SharedString>, value: impl Into<Value>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

impl SearchableListItem for Choice {
    type Value = Value;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &Value {
        &self.value
    }
}

type Choices = Entity<SelectState<Vec<Choice>>>;

pub struct SettingsDialog {
    page: Page,
    /// Of the list of pages.
    focus: FocusHandle,
    scroll: ScrollHandle,
    thumbs: Arc<Thumbnails>,
    /// What Save stores. The lists and text fields below are added then.
    draft: Values,

    folders: Vec<String>,
    marked_folders: BTreeSet<usize>,
    indexed: Option<u64>,
    interval: Choices,

    detected: Vec<Player>,
    custom: Vec<CustomPlayer>,
    /// Row in the list of detected and custom players.
    marked_player: Option<usize>,
    default_player: Choices,

    pool_window: Entity<InputState>,
    pool_unit: Choices,
    half_life: Entity<SliderState>,

    details: Choices,

    quality: Choices,
    ffmpeg: Entity<InputState>,
    ffprobe: Entity<InputState>,
    tools: thumbnails::Tools,
    cache: thumbnails::Cache,

    looking: Option<Task<()>>,
}

impl EventEmitter<Event> for SettingsDialog {}

/// The settings that are picked from a few values, with usable values in place of others.
fn draft(stored: &Values) -> Values {
    let one_of = |key: &str, known: &[&'static str]| {
        let text = prefs::text(stored, key);
        let at = known.iter().position(|known| *known == text);
        Value::from(known[at.unwrap_or(0)])
    };
    let interval = prefs::int(stored, "rescan_interval_sec");
    let interval = RESCAN_INTERVALS
        .into_iter()
        .map(|(_, seconds)| seconds)
        .find(|seconds| i64::from(*seconds) == interval);
    let width = u32::try_from(prefs::int(stored, "thumb_width")).unwrap_or(0);
    [
        (
            "rescan_on_start",
            prefs::flag(stored, "rescan_on_start").into(),
        ),
        ("rescan_interval_sec", interval.unwrap_or(0).into()),
        ("karma_mode", one_of("karma_mode", &["pool", "time"])),
        (
            "pool_window_unit",
            one_of("pool_window_unit", &["percent", "count"]),
        ),
        (
            "theme",
            ThemeChoice::from_key(prefs::text(stored, "theme"))
                .key()
                .into(),
        ),
        (
            "card_details",
            one_of("card_details", &["hover", "always", "never"]),
        ),
        (
            "layout_memory",
            one_of("layout_memory", &["sticky", "creation"]),
        ),
        ("thumb_width", if width > 0 { width } else { 512 }.into()),
        (
            "native_video_thumbs",
            prefs::flag(stored, "native_video_thumbs").into(),
        ),
        (
            "default_player",
            prefs::text(stored, "default_player").into(),
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect()
}

/// A drop-down list for a setting.
fn choices(
    key: &'static str,
    items: Vec<Choice>,
    draft: &Values,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Choices {
    let chosen = items
        .iter()
        .position(|item| Some(&item.value) == draft.get(key));
    let chosen = IndexPath::new(chosen.unwrap_or(0));
    let choices = cx.new(|cx| SelectState::new(items, Some(chosen), window, cx));
    cx.subscribe(&choices, move |this, _, event, cx| {
        let SelectEvent::Confirm(chosen) = event;
        if let Some(value) = chosen {
            this.set(key, value.clone(), cx);
        }
    })
    .detach();
    choices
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

/// A row of a list that can be selected.
struct Row {
    id: ElementId,
    role: Role,
    name: SharedString,
    selected: bool,
}

impl Row {
    fn show(
        self,
        cx: &App,
    ) -> impl IntoElement + Styled + ParentElement + StatefulInteractiveElement + use<> {
        let p = palette(cx);
        let row = div()
            .id(self.id)
            .test_support()
            .role(self.role)
            .aria_label(self.name)
            .aria_selected(self.selected)
            .px(px(8.0))
            .rounded(px(6.0));
        if self.selected {
            row.bg(p.accent_soft)
        } else {
            row.hover(|row| row.bg(p.hover))
        }
    }
}

/// The box around the rows of a list.
fn list(
    id: &'static str,
    name: &'static str,
    cx: &App,
) -> impl IntoElement + Styled + ParentElement + StatefulInteractiveElement + use<> {
    let p = palette(cx);
    div()
        .id(id)
        .test_support()
        .role(Role::ListBox)
        .aria_label(name)
        .flex_1()
        .p(px(4.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .overflow_y_scroll()
}

impl SettingsDialog {
    fn new(page: Page, known: Known, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Known {
            values,
            detected,
            indexed,
            thumbs,
        } = known;
        let draft = draft(&values);
        let half_life = cx.new(|_| randomness::half_life_slider(&values));
        cx.subscribe(&half_life, |_, _, _: &SliderEvent, cx| cx.notify())
            .detach();
        let mut choices = |key, items| choices(key, items, &draft, window, cx);
        let intervals = RESCAN_INTERVALS.map(|(name, seconds)| Choice::new(name, seconds));
        let interval = choices("rescan_interval_sec", intervals.into());
        let default_player = choices("default_player", Vec::new());
        let pool_unit = choices("pool_window_unit", randomness::units());
        let details = choices("card_details", appearance::details());
        let quality = choices("thumb_width", thumbnails::qualities(&draft));
        let mut this = Self {
            page,
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            draft,
            folders: prefs::texts(&values, "paths"),
            marked_folders: BTreeSet::new(),
            indexed,
            interval,
            detected,
            custom: prefs::custom_players(&values),
            marked_player: None,
            default_player,
            pool_window: randomness::window_field(&values, window, cx),
            pool_unit,
            half_life,
            details,
            quality,
            ffmpeg: thumbnails::tool_field(&values, "ffmpeg_path", window, cx),
            ffprobe: thumbnails::tool_field(&values, "ffprobe_path", window, cx),
            tools: thumbnails::Tools::default(),
            cache: thumbnails::Cache::default(),
            thumbs,
            looking: None,
        };
        this.list_default_players(window, cx);
        this.look_for_tools(cx);
        this.measure_cache(cx);
        this
    }

    fn set(&mut self, key: &str, value: impl Into<Value>, cx: &mut Context<Self>) {
        self.draft.insert(key.to_owned(), value.into());
        cx.notify();
    }

    /// One of the values a setting can have.
    fn radio(
        &self,
        id: &'static str,
        name: &'static str,
        (key, value): (&'static str, &'static str),
        cx: &Context<Self>,
    ) -> Radio {
        Radio::new(id)
            .label(name)
            .checked(prefs::text(&self.draft, key) == value)
            .on_change(cx.listener(move |this, _: &bool, _, cx| this.set(key, value, cx)))
    }

    /// A setting that is on or off.
    fn checkbox(
        &self,
        id: &'static str,
        name: &'static str,
        key: &'static str,
        cx: &Context<Self>,
    ) -> Checkbox {
        Checkbox::new(id)
            .label(name)
            .checked(prefs::flag(&self.draft, key))
            .on_change(cx.listener(move |this, on: &bool, _, cx| this.set(key, *on, cx)))
    }

    fn save(&self, cx: &mut Context<Self>) {
        tracing::info!("Settings saved");
        let program = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let players = self.custom.iter();
        let custom: Vec<Value> = players
            .map(|player| serde_json::json!({ "name": player.name, "cmd": player.cmd }))
            .collect();
        let mut values = self.draft.clone();
        for (key, value) in [
            ("paths", self.folders.clone().into()),
            ("custom_players", custom.into()),
            ("pool_window_value", self.pool_window(cx).into()),
            ("half_life_hours", self.half_life_hours(cx).into()),
            ("ffmpeg_path", program(&self.ffmpeg).into()),
            ("ffprobe_path", program(&self.ffprobe).into()),
        ] {
            values.insert(key.to_owned(), value);
        }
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
            let row = Row {
                id: name.into(),
                role: Role::Tab,
                name: name.into(),
                selected: shown,
            };
            row.show(cx)
                .h(px(36.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .when(shown, |row| row.text_color(p.accent))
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
