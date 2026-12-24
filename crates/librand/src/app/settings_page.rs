//! The settings: one page, where every change counts at once.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    IntoElement, Render, ScrollHandle, SharedString, TestSupportExt as _, Window,
    base::input::{InputEvent, InputState},
    component::{
        WindowExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::Input,
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::*,
    px,
};
use librand_core::{
    Thumbnails,
    compat::{same_value, to_float},
    constants::{FEED_KEEP, HALF_LIFE_HOURS, MAX_POOL_WINDOW, RESCAN_INTERVALS, THUMB_QUALITY},
    karma::{KarmaMode, chance_by_age, chance_by_rank},
    thumbs::ThumbStats,
};
use serde_json::Value;

use super::{MainWindow, logged, player_form::PlayerForm};
use crate::{
    backend::Backend,
    dialogs::{Pick, error, help, help_path, pick_path, shape},
    format::{count, file_size},
    icons::Icon,
    images::Images,
    prefs::Prefs,
    theme::{TEXT, ThemeChoice, palette},
    ui::{self, CONTROL, Usable},
};

const WIDTH: f32 = 640.0;
/// Width of the list of the sections. It is only there in a window that has room for it.
const LIST: f32 = 172.0;
const WITH_LIST: f32 = 880.0;
/// Around the page: the title, and the room between the dialog and the window.
const AROUND: f32 = 102.0;
/// Corners of the panel around the rows of a section.
const RADIUS: f32 = 8.0;
/// The strip that shows the chances has this many cards.
const STRIP: u32 = 40;

/// The largest number of "the last ones", as a share or as a number of items.
const PERCENT: u32 = 100;

const THE_LAST: usize = 0;
const HOURS: usize = 1;
const FFMPEG: usize = 2;
const FFPROBE: usize = 3;

pub(super) struct SettingsPage {
    main: Entity<MainWindow>,
    thumbs: Arc<Thumbnails>,
    scroll: ScrollHandle,
    /// One for every row, so that the row with the keyboard focus can be brought into sight.
    rows: Vec<FocusHandle>,
    focused: Option<usize>,
    /// The section chosen in the list, until the page is scrolled in another way.
    jumped: Option<usize>,
    /// The control that asked a question last, and whether it still does.
    question: (SharedString, bool),
    /// Of the safe answer, and of the control once the question is answered.
    answer: FocusHandle,
    fields: [Field; 4],
    pub(super) player: Option<PlayerForm>,
    /// The thumbnails on the disk, once they are counted.
    stored: Option<ThumbStats>,
}

/// A setting that is typed. It is stored when the field is left or confirmed.
struct Field {
    key: &'static str,
    state: Entity<InputState>,
    error: Option<&'static str>,
}

/// The value for a typed text, or what is wrong with it. `most` is for "the last ones".
fn parse(key: &str, text: &str, most: u32) -> Result<Value, &'static str> {
    let text = text.trim();
    match key {
        "pool_window_value" => match text.parse::<u32>() {
            Ok(number) if (1..=most).contains(&number) => Ok(number.into()),
            _ if most == PERCENT => Err("Enter a whole number from 1 to 100."),
            _ => Err("Enter a whole number from 1 to 100,000."),
        },
        "half_life_hours" => match text.replace(',', ".").parse::<f64>() {
            Ok(hours) if HALF_LIFE_HOURS.contains(&hours) => Ok(hours.into()),
            _ => Err("Enter a number of hours from 0.05 to 100,000."),
        },
        _ => {
            let path = text.trim_matches('"');
            if path.is_empty() || Path::new(path).is_file() {
                Ok(path.into())
            } else {
                Err("There is no such file. Check the path, or clear it to search for the program.")
            }
        }
    }
}

/// The text of a stored value in its field.
fn shown(prefs: &Prefs, key: &str) -> String {
    match prefs.get(key) {
        Value::String(text) => text.clone(),
        value => to_float(value).map_or_else(String::new, |number| number.to_string()),
    }
}

/// What a drop-down list offers, and what is stored for it.
type Options = Vec<(SharedString, Value)>;

fn options<V: Into<Value>>(list: impl IntoIterator<Item = (&'static str, V)>) -> Options {
    let list = list.into_iter();
    list.map(|(name, value)| (name.into(), value.into()))
        .collect()
}

/// A part of the page: a heading with what can be done there, and a panel with rows.
struct Section {
    name: &'static str,
    /// How things are at the moment.
    state: Option<SharedString>,
    actions: Vec<AnyElement>,
    rows: Vec<AnyElement>,
}

impl Section {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            state: None,
            actions: Vec::new(),
            rows: Vec::new(),
        }
    }

    fn heading(&mut self, cx: &App) -> Div {
        h_flex()
            .min_h(px(CONTROL))
            .mb(px(8.0))
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::BOLD)
                    .child(self.name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .children(self.state.take().map(|state| help(state, cx).pt(px(3.0)))),
            )
            .children(std::mem::take(&mut self.actions))
    }
}

/// The name of a setting, and what there is to know about it.
fn label(name: impl IntoElement, hint: Option<impl IntoElement>) -> Div {
    v_flex().gap(px(1.0)).child(name).children(hint)
}

/// A name with its control at the right end.
fn row(name: impl IntoElement, control: impl IntoElement) -> AnyElement {
    h_flex()
        .min_h(px(CONTROL))
        .gap(px(16.0))
        .child(div().flex_1().min_w_0().child(name))
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

/// A text that is cut in the middle where there is no room for it.
pub(super) fn long(text: impl Into<SharedString>) -> Div {
    div()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_middle()
        .child(text.into())
}

impl SettingsPage {
    fn new(
        main: Entity<MainWindow>,
        (prefs, thumbs): (&Prefs, Arc<Thumbnails>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&main, |_, _, cx| cx.notify()).detach();
        let keys = [
            "pool_window_value",
            "half_life_hours",
            "ffmpeg_path",
            "ffprobe_path",
        ];
        let fields = std::array::from_fn(|index| {
            let key = keys[index];
            let text = shown(prefs, key);
            let hint = if key.ends_with("_path") {
                "Found automatically"
            } else {
                ""
            };
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(text)
                    .placeholder(hint)
            });
            cx.subscribe(&state, move |this: &mut Self, _, event, cx| match event {
                InputEvent::Change => {
                    this.fields[index].error = None;
                    cx.notify();
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => this.apply(index, cx),
                InputEvent::Focus => {}
            })
            .detach();
            Field {
                key,
                state,
                error: None,
            }
        });
        let this = Self {
            main,
            thumbs,
            scroll: ScrollHandle::new(),
            rows: Vec::new(),
            focused: None,
            jumped: None,
            question: Default::default(),
            answer: cx.focus_handle(),
            fields,
            player: None,
            stored: None,
        };
        this.count_thumbnails(cx);
        this
    }

    pub(super) fn focus_ffmpeg(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields[FFMPEG]
            .state
            .update(cx, |field, cx| field.focus(window, cx));
    }

    pub(super) fn prefs<'a>(&self, cx: &'a App) -> &'a Prefs {
        &self.main.read(cx).prefs
    }

    pub(super) fn change(
        &self,
        new: impl IntoIterator<Item = (&'static str, Value)>,
        cx: &mut Context<Self>,
    ) {
        self.main
            .update(cx, |main, cx| main.change_settings(new, cx));
    }

    /// Stores what is in a field, when that is valid.
    fn apply(&mut self, index: usize, cx: &mut Context<Self>) {
        let items = self.prefs(cx).text("pool_window_unit") == "count";
        let most = if items { MAX_POOL_WINDOW } else { PERCENT };
        let field = &mut self.fields[index];
        match parse(field.key, &field.state.read(cx).value(), most) {
            Ok(value) => {
                field.error = None;
                let key = field.key;
                self.change([(key, value)], cx);
            }
            Err(error) => field.error = Some(error),
        }
        cx.notify();
    }

    fn apply_all(&mut self, cx: &mut Context<Self>) {
        for index in 0..self.fields.len() {
            self.apply(index, cx);
        }
    }

    /// Lets the user choose a program for a field.
    pub(super) fn browse(
        field: &Entity<InputState>,
        id: impl Into<ElementId>,
        cx: &mut Context<Self>,
    ) -> Button {
        let field = field.clone();
        ui::push(id, "Browse…", Usable::Yes, cx).on_click(cx.listener(move |_, _, window, cx| {
            let program = pick_path(Pick::Program, "Choose program", cx);
            let field = field.clone();
            cx.spawn_in(window, async move |this, cx| {
                let program = program.await?;
                // Fails only when the dialog is gone.
                let _ = this.update_in(cx, |this, window, cx| {
                    field.update(cx, |field, cx| field.set_value(program, window, cx));
                    this.apply_all(cx);
                });
                Some(())
            })
            .detach();
        }))
    }

    fn delete_thumbnails(&self, cx: &mut Context<Self>) {
        let (thumbs, main) = (Arc::clone(&self.thumbs), self.main.downgrade());
        let deleted = cx.background_spawn(async move { thumbs.clear() });
        cx.spawn(async move |this, cx| {
            logged("delete the thumbnails", deleted.await);
            // Also when some are left, and when the settings are closed by now.
            let _ = main.update(cx, |main, cx| {
                main.images.update(cx, Images::clear);
            });
            let _ = this.update(cx, |this, cx| this.count_thumbnails(cx));
        })
        .detach();
    }

    fn count_thumbnails(&self, cx: &mut Context<Self>) {
        let thumbs = Arc::clone(&self.thumbs);
        let stats = cx.background_spawn(async move { thumbs.stats() });
        cx.spawn(async move |this, cx| {
            let stats = logged("count the thumbnails", stats.await);
            // Fails only when the dialog is gone.
            let _ = this.update(cx, |this, cx| {
                this.stored = stats;
                cx.notify();
            });
        })
        .detach();
    }

    // ---- controls

    /// A setting that is on or off. A click on its name counts too.
    fn check(
        &self,
        name: &'static str,
        hint: Option<&'static str>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = self.prefs(cx).flag(key);
        let check = Checkbox::new(key)
            .accessibility_label(name)
            .checked(on)
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                this.change([(key, (*on).into())], cx);
            }));
        let name = label(name, hint.map(|hint| help(hint, cx)))
            .id(format!("{key}-name"))
            .test_support()
            .on_click(cx.listener(move |this, _, _, cx| this.change([(key, (!on).into())], cx)));
        row(name, check)
    }

    /// A few choices side by side; what is stored but not offered counts as the first one.
    fn choices(
        &self,
        name: &'static str,
        key: &'static str,
        options: Options,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let stored = self.prefs(cx).get(key);
        let chosen = options
            .iter()
            .position(|(_, value)| same_value(value, stored))
            .unwrap_or(0);
        let options = options.into_iter().enumerate();
        let options = options.map(|(index, (label, value))| {
            let mut choice = ui::choice(format!("{key}-{index}"), label, cx);
            if index == chosen {
                choice = ui::chosen(choice, cx);
            }
            choice.on_click(cx.listener(move |this, _, _, cx| {
                this.change([(key, value.clone())], cx);
                // The same number may be too large for another unit.
                this.apply(THE_LAST, cx);
            }))
        });
        let options: Vec<_> = options.collect();
        ui::choices(cx)
            .id(key)
            .test_support()
            .role(gpui_kit::Role::Group)
            .aria_label(name)
            .children(options)
    }

    /// A drop-down list; what is stored but not offered is shown as its first entry.
    fn list_row(
        &self,
        name: &'static str,
        key: &'static str,
        options: Options,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stored = self.prefs(cx).get(key);
        let chosen = options
            .iter()
            .position(|(_, value)| same_value(value, stored))
            .unwrap_or(0);
        let label = options
            .get(chosen)
            .map_or_default(|(label, _)| label.clone());
        let this = cx.entity();
        let list = ui::push(key, label.clone(), Usable::Yes, cx)
            .accessibility_label(format!("{name}: {label}"))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                let options = options.iter().cloned().enumerate();
                options.fold(menu, |menu, (index, (label, value))| {
                    let this = this.clone();
                    let item = PopupMenuItem::new(label).checked(index == chosen);
                    menu.item(item.on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| {
                            this.change([(key, value.clone())], cx);
                        });
                    }))
                })
            });
        row(name, list)
    }

    fn field(&self, index: usize, name: &'static str, cx: &App) -> Input {
        let field = &self.fields[index];
        Input::new(&field.state)
            .id(field.key)
            .aria_label(name)
            .h(px(CONTROL))
            .bg(palette(cx).bg)
            .text_size(px(TEXT))
    }

    /// A button that asks before it acts. The question takes its place.
    pub(super) fn ask(
        &self,
        (id, button): (SharedString, Button),
        (question, yes): (&'static str, &'static str),
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let (last, open) = &self.question;
        let this_one = *last == id;
        if !this_one || !open {
            let button = button
                .when(this_one, |button| button.track_focus(&self.answer))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.question = (id.clone(), true);
                    window.focus(&this.answer, cx);
                    cx.notify();
                }));
            return div().child(button);
        }
        let no = ui::push("cancel", "Cancel", Usable::Yes, cx)
            .track_focus(&self.answer)
            .on_click(cx.listener(|this, _, _, cx| {
                this.question.1 = false;
                cx.notify();
            }));
        let go = ui::push("confirm", yes, Usable::Yes, cx)
            .danger()
            .outline()
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // It appears under the pointer: a double click is no answer.
                if event.click_count() > 1 {
                    return;
                }
                this.question.1 = false;
                window.focus(&this.answer, cx);
                act(this, cx);
                cx.notify();
            }));
        h_flex().gap(px(8.0)).child(question).child(no).child(go)
    }

    // ---- sections

    fn library(&self, cx: &mut Context<Self>) -> Section {
        let folders = self.prefs(cx).texts("paths");
        let main = self.main.read(cx);
        let scanning = main.scanning;
        let mut section = Section::new("Library");
        let stats = main.counts.filter(|counts| counts.total > 0);
        section.state = stats.map(|counts| {
            let (videos, songs) = (counts.videos, counts.total - counts.videos);
            format!("{}, {}", count(videos, "video"), count(songs, "audio file")).into()
        });
        // The one thing to do while there is no folder.
        let look = if folders.is_empty() {
            ui::primary
        } else {
            ui::push
        };
        let add = look("add-folder", "Add folder", Usable::Yes, cx).on_click(cx.listener(
            |this, _, window, cx| {
                this.main.update(cx, |main, cx| main.add_folder(window, cx));
            },
        ));
        let label_now = if scanning {
            "Rescanning…"
        } else {
            "Rescan now"
        };
        let usable = !scanning && !folders.is_empty();
        let rescan = ui::push("rescan-now", label_now, usable.into(), cx)
            .on_click(cx.listener(|this, _, _, cx| this.main.update(cx, MainWindow::rescan)));
        section.actions = vec![rescan.into_any_element(), add.into_any_element()];
        if folders.is_empty() {
            let note = help("No folders yet. Add one with videos or music.", cx);
            section.rows.push(note.py(px(8.0)).into_any_element());
        }
        for folder in folders {
            let name = self.folder(&folder, cx);
            let id = SharedString::from(format!("remove {folder}"));
            let button =
                ui::quiet(id.clone(), "Remove", cx).accessibility_label(format!("Remove {folder}"));
            let remove = self.ask(
                (id, button),
                ("Remove this folder?", "Remove"),
                move |this, cx| {
                    let mut folders = this.prefs(cx).texts("paths");
                    folders.retain(|other| *other != folder);
                    this.change([("paths", folders.into())], cx);
                },
                cx,
            );
            section.rows.push(row(name, remove));
        }
        section.rows.extend([
            self.check("Rescan when lib-rand starts", None, "rescan_on_start", cx),
            self.list_row(
                "Rescan automatically",
                "rescan_interval_sec",
                options(RESCAN_INTERVALS),
                cx,
            ),
        ]);
        section
    }

    /// The name of a folder, and below it where it is.
    fn folder(&self, folder: &str, cx: &App) -> Div {
        let path = Path::new(folder);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let place = name.is_some().then(|| help_path(folder.to_owned(), cx));
        h_flex()
            .gap(px(12.0))
            .child(ui::icon(Icon::Folder, 16.0, palette(cx).muted))
            .child(
                label(long(name.unwrap_or_else(|| folder.to_owned())), place)
                    .flex_1()
                    .min_w_0(),
            )
    }

    /// What "avoid repeats" does: a row of small cards, the last rolled at the left. The
    /// brighter a card, the better its chance.
    fn strip(&self, mode: KarmaMode, cx: &App) -> AnyElement {
        let prefs = self.prefs(cx);
        let total = self.main.read(cx).counts.map_or(0, |counts| counts.total);
        let total = (total as f64).max(1.0);
        let value = to_float(prefs.get("pool_window_value")).unwrap_or(1.0);
        let window = if prefs.text("pool_window_unit") == "count" {
            value.min(total)
        } else {
            total * value / 100.0
        };
        let ink = palette(cx).text;
        let cards = (0..STRIP).map(|index| {
            let place = f64::from(index) / f64::from(STRIP);
            let chance = match mode {
                KarmaMode::Time => chance_by_age(2.0 * place),
                KarmaMode::Pool => chance_by_rank(place * total, window),
            };
            div()
                .flex_1()
                .h_full()
                .rounded(px(2.0))
                .bg(ink.opacity(0.1 + 0.75 * chance as f32))
        });
        let middle = (mode == KarmaMode::Time).then(|| {
            let hours = to_float(prefs.get("half_life_hours")).unwrap_or(1.0);
            let unit = if (hours - 1.0).abs() < f64::EPSILON {
                "hour"
            } else {
                "hours"
            };
            help(format!("Half after {hours} {unit}"), cx)
        });
        v_flex()
            .py(px(6.0))
            .gap(px(6.0))
            .child(h_flex().h(px(22.0)).gap(px(2.0)).children(cards))
            .child(
                h_flex()
                    .justify_between()
                    .child(help("Just rolled: hardly any chance", cx))
                    .children(middle)
                    .child(help("Full chance", cx)),
            )
            .into_any_element()
    }

    fn repeats(&self, cx: &mut Context<Self>) -> Section {
        let ways = [("The last ones rolled", "pool"), ("For some time", "time")];
        let units = [("% of the library", "percent"), ("items", "count")];
        let mode = KarmaMode::from_setting(self.prefs(cx).text("karma_mode"));
        let (index, name) = match mode {
            KarmaMode::Time => (HOURS, "Hours until half the chance is back"),
            KarmaMode::Pool => (THE_LAST, "How many of the last ones"),
        };
        let unit = (index == THE_LAST)
            .then(|| self.choices("Unit", "pool_window_unit", options(units), cx));
        let amount = h_flex()
            .gap(px(8.0))
            .child(div().w(px(72.0)).child(self.field(index, name, cx)))
            .children(unit);
        let reset = self.ask(
            (
                "reset-chances".into(),
                ui::push("reset-chances", "Reset", Usable::Yes, cx),
            ),
            ("Forget what was rolled?", "Reset"),
            |this, cx| {
                this.main.update(cx, |main, cx| {
                    main.post(|backend| {
                        logged("forget what was rolled", backend.reset_karma());
                    });
                    main.show_toast("Every item has the same chance again.", 4000, cx);
                });
            },
            cx,
        );
        let ways = self.choices("Make items less likely", "karma_mode", options(ways), cx);
        let mut section = Section::new("Avoid repeats");
        section.rows = vec![
            self.strip(mode, cx),
            row("Make items less likely", ways),
            v_flex()
                .child(row(name, amount))
                .children(self.fields[index].error.map(|text| error(text, cx)))
                .into_any_element(),
            row("Give every item the same chance again", reset),
        ];
        section
    }

    fn playing(&self, cx: &mut Context<Self>) -> Section {
        let known = self.main.read(cx).players();
        let mut players = options([("System default", "")]);
        players.extend(known.into_iter().map(|player| {
            let name = SharedString::from(player.name);
            (name.clone(), name.as_ref().into())
        }));
        let stored = self.prefs(cx).get("default_player");
        if !players.iter().any(|(_, value)| same_value(value, stored))
            && let Some(name) = stored.as_str()
        {
            players.push((format!("{name} (not found)").into(), name.into()));
        }
        let mut section = Section::new("Playing");
        section.actions.extend(self.add_player(cx));
        let default = self.list_row("Double-click plays with", "default_player", players, cx);
        section.rows.push(default);
        section.rows.extend(self.custom_players(cx));
        section
    }

    fn thumbnails(&self, cx: &mut Context<Self>) -> Section {
        let mut widths = options(THUMB_QUALITY);
        let stored = self.prefs(cx).int("thumb_width");
        if stored > 0 && !widths.iter().any(|(_, value)| *value == stored) {
            widths.push((format!("{stored} px").into(), stored.into()));
        }
        let explorer = cfg!(windows) && self.prefs(cx).flag("native_video_thumbs");
        let no_ffmpeg = if explorer {
            "Not found. Video thumbnails come from Explorer, which takes longer."
        } else {
            "Not found, so videos have no thumbnails."
        };
        let no_ffprobe = "Not found, so thumbnails show a fixed moment of a video.";
        let (ffmpeg, ffprobe) = self.main.read(cx).tools.clone().unzip();
        let quality = label("Quality", Some(help(format!("{stored} pixels wide"), cx)));
        let widths = self.choices("Quality", "thumb_width", widths, cx);
        let mut section = Section::new("Thumbnails");
        section.rows = vec![
            row(quality, widths),
            self.tool_row(FFMPEG, "ffmpeg", ffmpeg, no_ffmpeg, cx),
            self.tool_row(FFPROBE, "ffprobe", ffprobe, no_ffprobe, cx),
        ];
        if cfg!(windows) {
            let name = "Use Explorer's thumbnails when ffmpeg is missing";
            let hint = Some("They take longer.");
            section
                .rows
                .push(self.check(name, hint, "native_video_thumbs", cx));
        }
        let some = self.stored.as_ref().is_some_and(|stats| stats.count > 0);
        let delete = ui::push("delete-thumbnails", "Delete", some.into(), cx)
            .accessibility_label("Delete the stored thumbnails")
            .on_click(cx.listener(|this, _, _, cx| this.delete_thumbnails(cx)));
        let used = self.stored.as_ref().map(|stats| {
            let size = file_size(stats.bytes);
            let used = format!("{}, {size}", count(stats.count, "file"));
            help(used.clone(), cx)
                .id("stored-thumbnails")
                .test_support()
                .role(gpui_kit::Role::Status)
                .aria_label(used)
        });
        section
            .rows
            .push(row(label("Stored thumbnails", used), delete));
        section
    }

    /// The path of a program; `found` is where it was found, once that is known.
    fn tool_row(
        &self,
        index: usize,
        name: &'static str,
        found: Option<Option<PathBuf>>,
        missing: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = &self.fields[index];
        let typed = field.state.read(cx).value();
        let state = match (field.error, found) {
            (Some(text), _) => Some(error(text, cx)),
            (None, Some(None)) => Some(help(missing, cx).text_color(palette(cx).warning)),
            (None, Some(Some(path))) if path != Path::new(&*typed) => {
                Some(help_path(format!("Using {}", path.display()), cx))
            }
            _ => None,
        };
        let browse = Self::browse(&field.state, format!("browse-{name}"), cx)
            .accessibility_label(format!("Browse for {name}"));
        let field = self.field(index, name, cx);
        v_flex()
            .gap(px(6.0))
            .child(label(name, state))
            .child(
                h_flex()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(field))
                    .child(browse),
            )
            .into_any_element()
    }

    fn general(&self, cx: &mut Context<Self>) -> Section {
        let themes = ThemeChoice::ALL.map(|theme| (theme.label(), theme.key()));
        let details = [
            ("On hover", "hover"),
            ("Always", "always"),
            ("Never", "never"),
        ];
        let themes = self.choices("Theme", "theme", options(themes), cx);
        let details = self.choices("File type and size", "card_details", options(details), cx);
        let shown = label(
            "File type and size",
            Some(help("In the corner of a card", cx)),
        );
        let keep = self.choices("Keep the feed", "feed_keep_sec", options(FEED_KEEP), cx);
        let kept = label(
            "Keep the feed",
            Some(help("Your place in it while you are away", cx)),
        );
        let mut section = Section::new("General");
        section.rows = vec![row("Theme", themes), row(shown, details), row(kept, keep)];
        let rolls = self.main.read(cx).batches.len() as u64;
        if rolls > 0 {
            let stored = help(format!("{} stored", count(rolls, "roll")), cx);
            let name = label("Past rolls", Some(stored));
            let clear = self.ask(
                (
                    "clear-rolls".into(),
                    ui::push("clear-rolls", "Clear", Usable::Yes, cx),
                ),
                ("Clear all past rolls?", "Clear"),
                |this, cx| {
                    this.main.update(cx, |main, cx| {
                        main.post(Backend::clear_history);
                        main.batches.clear();
                        main.batch = 0;
                        main.render_roll(cx);
                    });
                },
                cx,
            );
            section.rows.push(row(name, clear));
        }
        section
    }

    /// The names of the sections with the rows of their headings, to go to one.
    fn list_of_sections(
        &self,
        sections: &[(&'static str, usize)],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let end = -self.scroll.offset().y >= self.scroll.max_offset().y - px(1.0);
        let here = match self.jumped {
            Some(section) => section,
            None if end && self.scroll.max_offset().y > px(0.0) => sections.len() - 1,
            None => {
                let top = self.scroll.top_item();
                let above = sections.iter().rposition(|(_, start)| *start <= top);
                above.unwrap_or(0)
            }
        };
        let p = palette(cx);
        let buttons = sections.iter().enumerate();
        let buttons = buttons.map(|(index, &(name, start))| {
            ui::text_tool(("section", index), Usable::Yes, cx)
                .accessibility_label(name)
                .child(div().w_full().child(name))
                .w_full()
                .px(px(10.0))
                // The keyboard gets everywhere without it.
                .tab_stop(false)
                .when(index == here, |button| {
                    button.bg(p.accent_soft).text_color(p.text)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.jumped = Some(index);
                    this.scroll.scroll_to_top_of_item(start);
                    cx.notify();
                }))
        });
        let buttons: Vec<_> = buttons.collect();
        v_flex()
            .w(px(LIST))
            .flex_shrink_0()
            .pl(px(14.0))
            .gap(px(2.0))
            .children(buttons)
    }
}

/// Whether the window has room for the list of the sections.
fn has_list(window: &Window) -> bool {
    window.viewport_size().width >= px(WITH_LIST)
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sections = [
            self.library(cx),
            self.repeats(cx),
            self.playing(cx),
            self.thumbnails(cx),
            self.general(cx),
        ];
        let p = palette(cx);
        let mut rows = Vec::new();
        // Headings and rows are all direct children of the page: only those can be brought
        // into sight. So every row draws its part of the panel.
        let sections = sections.map(|mut section| {
            let start = rows.len();
            rows.push(
                section
                    .heading(cx)
                    .when(start > 0, |heading| heading.mt(px(24.0))),
            );
            let last = section.rows.len().saturating_sub(1);
            let content = section.rows.into_iter().enumerate();
            rows.extend(content.map(|(index, content)| {
                div()
                    .px(px(14.0))
                    .py(px(8.0))
                    .bg(p.surface)
                    .border_color(p.border)
                    .border_x_1()
                    .border_t_1()
                    .when(index == 0, |row| row.rounded_t(px(RADIUS)))
                    .when(index == last, |row| row.rounded_b(px(RADIUS)).border_b_1())
                    .child(content)
            }));
            (section.name, start)
        });
        let list = has_list(window).then(|| self.list_of_sections(&sections, cx));
        while self.rows.len() < rows.len() {
            self.rows.push(cx.focus_handle());
        }
        let mut handles = self.rows.iter();
        let focused = handles.position(|row| row.contains_focused(window, cx));
        if self.focused != focused {
            self.focused = focused;
            if let Some(row) = focused {
                self.jumped = None;
                self.scroll.scroll_to_item(row);
            }
        }
        let rows = self.rows.iter().zip(rows);
        let rows = rows.map(|(focus, row)| row.flex_shrink_0().track_focus(focus));
        let page = div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(
                v_flex()
                    .id("settings-page")
                    .test_support()
                    .role(gpui_kit::Role::Group)
                    .aria_label("Settings")
                    .max_h(window.viewport_size().height - px(AROUND))
                    .pl(px(if list.is_some() { 16.0 } else { 24.0 }))
                    .pr(px(24.0))
                    .pb(px(16.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|this, _, _, _| this.jumped = None))
                    .children(rows),
            )
            .child(ui::scrollbar(&self.scroll, cx));
        h_flex().items_start().children(list).child(page)
    }
}

impl MainWindow {
    pub(super) fn open_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SettingsPage> {
        tracing::info!("Settings opened");
        self.find_players(cx);
        self.find_tools(cx);
        let main = cx.entity();
        let page = cx.new(|cx| {
            let thumbs = Arc::clone(&self.backend.thumbs);
            SettingsPage::new(main, (&self.prefs, thumbs), window, cx)
        });
        let shown = page.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let width = if has_list(window) {
                WIDTH + LIST
            } else {
                WIDTH
            };
            let (entered, asked, left) = (shown.clone(), shown.clone(), shown.clone());
            shape(dialog, px(width), cx)
                .bg(palette(cx).bg)
                .title(
                    div()
                        .pl(px(24.0))
                        .pb(px(6.0))
                        .text_size(px(17.0))
                        .font_weight(FontWeight::BOLD)
                        .child("Settings"),
                )
                .px(px(0.0))
                .pb(px(0.0))
                .child(shown.clone())
                .on_ok(move |_, _, cx| {
                    entered.update(cx, SettingsPage::save_player);
                    false
                })
                .on_cancel(move |_, window, cx| {
                    asked.update(cx, |page, cx| page.may_close(window, cx))
                })
                .on_close(move |_, _, cx| left.update(cx, SettingsPage::apply_all))
        });
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_usable_texts_become_settings() {
        let last = |text, most| parse("pool_window_value", text, most).ok();
        assert_eq!(last(" 30 ", PERCENT), Some(30.into()));
        assert_eq!(last("300", PERCENT), None);
        assert_eq!(last("300", MAX_POOL_WINDOW), Some(300.into()));
        for text in ["", "0", "1.5", "many"] {
            assert_eq!(last(text, MAX_POOL_WINDOW), None, "{text}");
        }
        let hours = |text| parse("half_life_hours", text, MAX_POOL_WINDOW).ok();
        assert_eq!(hours("1,5"), Some(1.5.into()));
        assert_eq!(hours("0"), None);
        assert_eq!(hours("inf"), None);
        assert_eq!(parse("ffmpeg_path", "", MAX_POOL_WINDOW), Ok("".into()));
        assert!(parse("ffmpeg_path", "/no/such/ffmpeg", MAX_POOL_WINDOW).is_err());
    }
}
