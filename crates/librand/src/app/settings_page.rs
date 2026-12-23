//! The settings: one page, where every change counts at once.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, IntoElement, Render,
    ScrollHandle, SharedString, TestSupportExt as _, Window,
    base::input::{InputEvent, InputState},
    component::{
        WindowExt as _,
        button::Button,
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
    constants::{HALF_LIFE_HOURS, MAX_POOL_WINDOW, RESCAN_INTERVALS, THUMB_QUALITY},
    thumbs::ThumbStats,
};
use serde_json::Value;

use super::{MainWindow, logged, player_form::PlayerForm};
use crate::{
    backend::Backend,
    dialogs::{Pick, error, help, pick_path, shape},
    format::{count, file_size},
    prefs::Prefs,
    theme::{TEXT, ThemeChoice},
    ui::{self, CONTROL, Usable},
};

const WIDTH: f32 = 640.0;
/// Around the page: the title, and the room between the dialog and the window.
const AROUND: f32 = 94.0;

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

fn section(name: &'static str) -> AnyElement {
    div()
        .pt(px(16.0))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .child(name)
        .into_any_element()
}

/// A name with its control at the right end.
fn row(name: impl IntoElement, control: impl IntoElement) -> Div {
    h_flex()
        .min_h(px(CONTROL))
        .gap(px(16.0))
        .child(div().flex_1().min_w_0().child(name))
        .child(div().flex_shrink_0().child(control))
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
        let mut index = 0;
        let fields = keys.map(|key| {
            let this_one = index;
            index += 1;
            let text = shown(prefs, key);
            let state = cx.new(|cx| InputState::new(window, cx).default_value(text));
            cx.subscribe(&state, move |this: &mut Self, _, event, cx| match event {
                InputEvent::Change => {
                    this.fields[this_one].error = None;
                    cx.notify();
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => this.apply(this_one, cx),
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
                main.images.update(cx, |images, cx| images.clear(cx));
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

    /// A setting that is on or off.
    fn check(&self, name: &'static str, key: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let check = Checkbox::new(key)
            .label(name)
            .text_size(px(TEXT))
            .checked(self.prefs(cx).flag(key))
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                this.change([(key, (*on).into())], cx);
            }));
        h_flex().min_h(px(CONTROL)).child(check).into_any_element()
    }

    /// A drop-down list; what is stored but not offered is shown as its first entry.
    fn list(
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
        let label = options
            .get(chosen)
            .map(|(label, _)| label.clone())
            .unwrap_or_default();
        let this = cx.entity();
        ui::push(key, label.clone(), Usable::Yes, cx)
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
                            // The same number may be too large for another unit.
                            this.apply(THE_LAST, cx);
                        });
                    }))
                })
            })
    }

    fn list_row(
        &self,
        name: &'static str,
        key: &'static str,
        options: Options,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        row(name, self.list(name, key, options, cx)).into_any_element()
    }

    fn field(&self, index: usize, name: &'static str) -> Input {
        let field = &self.fields[index];
        Input::new(&field.state)
            .id(field.key)
            .aria_label(name)
            .h(px(CONTROL))
            .text_size(px(TEXT))
    }

    /// A button that asks before it acts. The question takes its place.
    pub(super) fn ask(
        &self,
        (id, button): (impl Into<SharedString>, &'static str),
        (question, yes): (&'static str, &'static str),
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = id.into();
        let (last, open) = &self.question;
        let this_one = *last == id;
        if !this_one || !open {
            let button = ui::push(id.clone(), button, Usable::Yes, cx)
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
        let go = ui::push("confirm", yes, Usable::Yes, cx).on_click(cx.listener(
            move |this, event: &ClickEvent, window, cx| {
                // It appears under the pointer: a double click is no answer.
                if event.click_count() > 1 {
                    return;
                }
                this.question.1 = false;
                window.focus(&this.answer, cx);
                act(this, cx);
                cx.notify();
            },
        ));
        h_flex().gap(px(8.0)).child(question).child(no).child(go)
    }

    // ---- sections

    fn library(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folders = self.prefs(cx).texts("paths");
        let main = self.main.read(cx);
        let scanning = main.scan.is_some();
        let stats = main.counts.filter(|counts| counts.total > 0);
        let stats = stats.map(|counts| {
            let (videos, songs) = (counts.videos, counts.total - counts.videos);
            format!("{}, {}", count(videos, "video"), count(songs, "audio file"))
        });
        let add = ui::push("add-folder", "Add folder", Usable::Yes, cx).on_click(cx.listener(
            |this, _, window, cx| {
                this.main.update(cx, |main, cx| main.add_folder(window, cx));
            },
        ));
        let label = if scanning {
            "Rescanning…"
        } else {
            "Rescan now"
        };
        let usable = !scanning && !folders.is_empty();
        let rescan = ui::push("rescan-now", label, usable.into(), cx).on_click(
            cx.listener(|this, _, _, cx| this.main.update(cx, |main, cx| main.rescan(cx))),
        );
        let mut rows = vec![
            section("Library"),
            h_flex()
                .gap(px(8.0))
                .child(add)
                .child(rescan)
                .children(stats.map(|stats| help(stats, cx)))
                .into_any_element(),
        ];
        for folder in &folders {
            let gone = folder.clone();
            let remove = self.ask(
                (format!("remove {folder}"), "Remove"),
                ("Remove this folder?", "Remove"),
                move |this, cx| {
                    let mut folders = this.prefs(cx).texts("paths");
                    folders.retain(|folder| *folder != gone);
                    this.change([("paths", folders.into())], cx);
                },
                cx,
            );
            rows.push(row(long(folder.clone()), remove).into_any_element());
        }
        rows.extend([
            self.check("Rescan when lib·rand starts", "rescan_on_start", cx),
            self.list_row(
                "Rescan automatically",
                "rescan_interval_sec",
                options(RESCAN_INTERVALS),
                cx,
            ),
        ]);
        rows
    }

    fn repeats(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ways = [
            ("The last ones rolled", "pool"),
            ("For some time after a roll", "time"),
        ];
        let units = [("% of the library", "percent"), ("items", "count")];
        let index = if self.prefs(cx).text("karma_mode") == "time" {
            HOURS
        } else {
            THE_LAST
        };
        let name = if index == HOURS {
            "Hours until half the chance is back"
        } else {
            "How many of the last ones"
        };
        let unit =
            (index == THE_LAST).then(|| self.list("Unit", "pool_window_unit", options(units), cx));
        let amount = h_flex()
            .gap(px(8.0))
            .child(div().w(px(80.0)).child(self.field(index, name)))
            .children(unit);
        let reset = self.ask(
            ("reset-chances", "Reset"),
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
        vec![
            section("Avoid repeats"),
            self.list_row("Make items less likely", "karma_mode", options(ways), cx),
            v_flex()
                .child(row(name, amount))
                .children(self.fields[index].error.map(|text| error(text, cx)))
                .into_any_element(),
            row("Give every item the same chance again", reset).into_any_element(),
        ]
    }

    fn players(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
        let mut rows = vec![
            section("Players"),
            self.list_row("Double-click plays with", "default_player", players, cx),
        ];
        rows.extend(self.custom_players(cx));
        rows
    }

    fn thumbnails(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut widths: Options = THUMB_QUALITY
            .into_iter()
            .map(|(name, width)| (format!("{name} ({width} px)").into(), width.into()))
            .collect();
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
        let tools = self.main.read(cx).tools.clone();
        let (ffmpeg, ffprobe) = tools.map_or((None, None), |(a, b)| (Some(a), Some(b)));
        let mut rows = vec![
            section("Thumbnails"),
            self.list_row("Thumbnail quality", "thumb_width", widths, cx),
            self.tool_row(FFMPEG, "ffmpeg", ffmpeg, no_ffmpeg, cx),
            self.tool_row(FFPROBE, "ffprobe", ffprobe, no_ffprobe, cx),
        ];
        if cfg!(windows) {
            let name = "Use Explorer's thumbnails when ffmpeg is missing";
            rows.push(self.check(name, "native_video_thumbs", cx));
        }
        let used = self.stored.as_ref().map(|stats| {
            let size = file_size(stats.bytes);
            format!("{}, {size}", count(stats.count, "file"))
        });
        let some = self.stored.as_ref().is_some_and(|stats| stats.count > 0);
        let delete = ui::push("delete-thumbnails", "Delete", some.into(), cx)
            .accessibility_label("Delete the stored thumbnails")
            .on_click(cx.listener(|this, _, _, cx| this.delete_thumbnails(cx)));
        let used = used.map(|used| {
            help(used.clone(), cx)
                .id("stored-thumbnails")
                .test_support()
                .role(gpui_kit::Role::Status)
                .aria_label(used)
        });
        let name = v_flex().child("Stored thumbnails").children(used);
        rows.push(row(name, delete).into_any_element());
        rows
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
        let below = match (field.error, found) {
            (Some(text), _) => Some(error(text, cx)),
            (None, Some(None)) => Some(help(missing, cx)),
            (None, Some(Some(path))) if path != Path::new(&*typed) => {
                Some(help(format!("Using {}", path.display()), cx))
            }
            _ => None,
        };
        v_flex()
            .gap(px(4.0))
            .child(
                h_flex()
                    .gap(px(8.0))
                    .child(div().w(px(64.0)).flex_shrink_0().child(name))
                    .child(div().flex_1().min_w_0().child(self.field(index, name)))
                    .child(
                        Self::browse(&field.state, format!("browse-{name}"), cx)
                            .accessibility_label(format!("Browse for {name}")),
                    ),
            )
            .children(below.map(|below| below.pl(px(72.0))))
            .into_any_element()
    }

    fn general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let themes = ThemeChoice::ALL.map(|theme| (theme.label(), theme.key()));
        let details = [
            ("Show on hover", "hover"),
            ("Show always", "always"),
            ("Hide", "never"),
        ];
        let mut rows = vec![
            section("General"),
            self.list_row("Theme", "theme", options(themes), cx),
            self.list_row("File type and size", "card_details", options(details), cx),
        ];
        let rolls = self.main.read(cx).batches.len() as u64;
        if rolls > 0 {
            let name = v_flex()
                .child("Past rolls")
                .child(help(format!("{} stored", count(rolls, "roll")), cx));
            let clear = self.ask(
                ("clear-rolls", "Clear"),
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
            rows.push(row(name, clear).into_any_element());
        }
        rows
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = self.library(cx);
        rows.extend(self.repeats(cx));
        rows.extend(self.players(cx));
        rows.extend(self.thumbnails(cx));
        rows.extend(self.general(cx));
        while self.rows.len() < rows.len() {
            self.rows.push(cx.focus_handle());
        }
        let mut handles = self.rows.iter();
        let focused = handles.position(|row| row.contains_focused(window, cx));
        if self.focused != focused {
            self.focused = focused;
            if let Some(row) = focused {
                self.scroll.scroll_to_item(row);
            }
        }
        let rows = self.rows.iter().zip(rows);
        let rows = rows.map(|(focus, row)| div().flex_shrink_0().track_focus(focus).child(row));
        div()
            .relative()
            .child(
                v_flex()
                    .id("settings-page")
                    .test_support()
                    .role(gpui_kit::Role::Group)
                    .aria_label("Settings")
                    .max_h(window.viewport_size().height - px(AROUND))
                    .px(px(24.0))
                    .pb(px(4.0))
                    .gap(px(6.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .child(ui::scrollbar(&self.scroll, cx))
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
        window.open_dialog(cx, move |dialog, _, cx| {
            let (entered, asked, left) = (shown.clone(), shown.clone(), shown.clone());
            shape(dialog, px(WIDTH), cx)
                .title(div().pl(px(24.0)).child("Settings"))
                .px(px(0.0))
                .pb(px(8.0))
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
