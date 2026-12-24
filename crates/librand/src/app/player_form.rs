//! Players the user added, and the form for one of them on the page of the settings.

use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, SharedString, Task, Window,
    base::input::{InputEvent, InputState},
    component::{h_flex, input::Input, v_flex},
    div,
    prelude::*,
    px,
};
use librand_core::media::resolve_tool;
use librand_shell::CustomPlayer;
use serde_json::{Value, json};

use super::settings_page::{SettingsPage, long};
use crate::{
    dialogs::{error, help, help_path},
    prefs,
    theme::{TEXT, palette},
    ui::{self, CONTROL, Usable},
};

const EXAMPLE: &str = if cfg!(windows) {
    r"C:\Program Files\VideoLAN\VLC\vlc.exe"
} else {
    "/usr/bin/vlc"
};

pub(super) struct PlayerForm {
    /// Which of the players it changes; `None` for a new one.
    index: Option<usize>,
    name: Entity<InputState>,
    program: Entity<InputState>,
    arguments: Entity<InputState>,
    missing: bool,
    search: Option<Task<()>>,
    /// What was in the fields when it was opened.
    opened: [SharedString; 3],
    /// The settings were to be closed although something here is not stored yet.
    unsaved: bool,
}

/// Splits arguments at spaces, except inside quotes.
fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let quoted = rest
            .strip_prefix('"')
            .and_then(|inner| Some((inner, inner.find('"')?)));
        if let Some((inner, end)) = quoted {
            args.push(inner[..end].to_owned());
            rest = inner[end + 1..].trim_start();
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            args.push(rest[..end].to_owned());
            rest = rest[end..].trim_start();
        }
    }
    args
}

/// The opposite of [`split_args`].
fn join_args(args: &[String]) -> String {
    let quoted = args.iter().map(|arg| {
        if arg.is_empty() || arg.contains(' ') {
            format!("\"{arg}\"")
        } else {
            arg.clone()
        }
    });
    quoted.collect::<Vec<_>>().join(" ")
}

impl PlayerForm {
    fn texts(&self, cx: &App) -> [SharedString; 3] {
        [&self.name, &self.program, &self.arguments].map(|field| field.read(cx).value())
    }

    fn program(&self, cx: &App) -> String {
        let program = self.program.read(cx).value();
        program.trim().trim_matches('"').to_owned()
    }

    /// The player, when name and program are filled in.
    fn player(&self, cx: &App) -> Option<CustomPlayer> {
        let name = self.name.read(cx).value().trim().to_owned();
        let program = self.program(cx);
        if name.is_empty() || program.is_empty() {
            return None;
        }
        let mut cmd = vec![program];
        cmd.extend(split_args(&self.arguments.read(cx).value()));
        Some(CustomPlayer { name, cmd })
    }
}

impl SettingsPage {
    fn custom(&self, cx: &App) -> Vec<CustomPlayer> {
        prefs::custom_players(self.prefs(cx).values())
    }

    fn edit_player(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let known = index.and_then(|index| self.custom(cx).into_iter().nth(index));
        let (name, cmd) = known.map_or_else(Default::default, |known| (known.name, known.cmd));
        let mut field = |value: String, hint: &'static str| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(value)
            });
            cx.subscribe(&field, |this: &mut Self, _, event: &InputEvent, cx| {
                if let (InputEvent::Change, Some(form)) = (event, &mut this.player) {
                    form.unsaved = false;
                    let program = form.program(cx);
                    let missing = cx.background_spawn(async move {
                        !program.is_empty() && resolve_tool(&program, &program).is_none()
                    });
                    // Takes the place of the search before it.
                    form.search = Some(cx.spawn(async move |this, cx| {
                        let missing = missing.await;
                        // Fails only when the dialog is gone.
                        let _ = this.update(cx, |this, cx| {
                            if let Some(form) = &mut this.player {
                                form.missing = missing;
                                cx.notify();
                            }
                        });
                    }));
                    cx.notify();
                }
            })
            .detach();
            field
        };
        let mut form = PlayerForm {
            index,
            name: field(name, "VLC fullscreen"),
            program: field(cmd.first().cloned().unwrap_or_default(), EXAMPLE),
            arguments: field(join_args(cmd.get(1..).unwrap_or_default()), "--fullscreen"),
            missing: false,
            search: None,
            opened: Default::default(),
            unsaved: false,
        };
        form.opened = form.texts(cx);
        form.name.update(cx, |name, cx| name.focus(window, cx));
        self.player = Some(form);
        cx.notify();
    }

    /// Whether the settings can be closed. Not while the form has something that would be
    /// lost: then it says so.
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(form) = &mut self.player else {
            return true;
        };
        if form.texts(cx) == form.opened {
            return true;
        }
        form.unsaved = true;
        // Brings the form into sight.
        let field = if form.name.read(cx).value().trim().is_empty() {
            &form.name
        } else {
            &form.program
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
        false
    }

    /// Stores the player in the form, when it is complete, and closes the form.
    pub(super) fn save_player(&mut self, cx: &mut Context<Self>) {
        let Some((index, player)) = self
            .player
            .as_ref()
            .and_then(|form| Some((form.index, form.player(cx)?)))
        else {
            return;
        };
        let mut players = self.custom(cx);
        let mut default = self.prefs(cx).text("default_player").to_owned();
        match index.and_then(|index| players.get_mut(index)) {
            Some(old) => {
                if old.name == default {
                    default.clone_from(&player.name);
                }
                *old = player;
            }
            None => players.push(player),
        }
        self.player = None;
        self.store_players(&players, default, cx);
    }

    fn store_players(&self, players: &[CustomPlayer], default: String, cx: &mut Context<Self>) {
        let players: Vec<Value> = players
            .iter()
            .map(|player| json!({ "name": player.name, "cmd": player.cmd }))
            .collect();
        self.change(
            [
                ("custom_players", players.into()),
                ("default_player", default.into()),
            ],
            cx,
        );
        cx.notify();
    }

    fn remove_player(&self, index: usize, cx: &mut Context<Self>) {
        let mut players = self.custom(cx);
        let mut default = self.prefs(cx).text("default_player").to_owned();
        if index < players.len() && players.remove(index).name == default {
            default.clear();
        }
        self.store_players(&players, default, cx);
    }

    /// Opens the form for another player.
    pub(super) fn add_player(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self
            .player
            .as_ref()
            .is_some_and(|form| form.index.is_none())
        {
            return None; // it is open
        }
        let add = ui::push("add-player", "Add player", Usable::Yes, cx)
            .on_click(cx.listener(|this, _, window, cx| this.edit_player(None, window, cx)));
        Some(add.into_any_element())
    }

    /// The players the user added, and the form for another one.
    pub(super) fn custom_players(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let edited = self.player.as_ref().map(|form| form.index);
        let mut rows = Vec::new();
        for (index, player) in self.custom(cx).into_iter().enumerate() {
            if edited == Some(Some(index)) {
                rows.extend(self.player_form(cx));
                continue;
            }
            let edit = ui::quiet(("edit-player", index), "Edit", cx)
                .accessibility_label(format!("Edit {}", player.name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.edit_player(Some(index), window, cx);
                }));
            let id = SharedString::from(format!("remove-player-{index}"));
            let remove = self.ask(
                (id.clone(), ui::quiet(id, "Remove", cx)),
                ("Remove this player?", "Remove"),
                move |this, cx| this.remove_player(index, cx),
                cx,
            );
            let command = help_path(join_args(&player.cmd), cx);
            rows.push(
                h_flex()
                    .gap(px(8.0))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(long(player.name))
                            .child(command),
                    )
                    .child(edit)
                    .child(remove)
                    .into_any_element(),
            );
        }
        if edited == Some(None) {
            rows.extend(self.player_form(cx));
        }
        rows
    }

    fn player_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.player.as_ref()?;
        let ground = palette(cx).bg;
        let row = |label: &'static str, id: &'static str, state: &Entity<InputState>| {
            h_flex()
                .gap(px(8.0))
                .child(div().w(px(80.0)).flex_shrink_0().child(label))
                .child(
                    Input::new(state)
                        .id(id)
                        .aria_label(label)
                        .h(px(CONTROL))
                        .bg(ground)
                        .text_size(px(TEXT))
                        .flex_1(),
                )
        };
        let browse = Self::browse(&form.program, "browse-player", cx);
        let usable = Usable::from(form.player(cx).is_some());
        let save = ui::primary("save-player", "Save", usable, cx)
            .on_click(cx.listener(|this, _, _, cx| this.save_player(cx)));
        let cancel = ui::push("cancel-player", "Cancel", Usable::Yes, cx).on_click(cx.listener(
            |this, _, _, cx| {
                this.player = None;
                cx.notify();
            },
        ));
        let note = if form.unsaved {
            error("Save or cancel this player first.", cx)
        } else if form.missing {
            help("This program was not found. Check the path.", cx)
        } else {
            help("The file to play is added at the end.", cx)
        };
        let form = v_flex()
            .py(px(4.0))
            .gap(px(8.0))
            .child(row("Name", "player-name", &form.name))
            .child(row("Program", "player-program", &form.program).child(browse))
            .child(row("Arguments", "player-arguments", &form.arguments))
            .child(
                h_flex()
                    .pl(px(88.0))
                    .gap(px(8.0))
                    .child(note.flex_1())
                    .child(cancel)
                    .child(save),
            );
        Some(form.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_keep_their_quotes_together() {
        let args = split_args(r#"  --title "My film"  -x "" "open"#);
        assert_eq!(args, ["--title", "My film", "-x", "", "\"open"]);
        let args = ["--title".to_owned(), "My film".to_owned(), String::new()];
        assert_eq!(join_args(&args), r#"--title "My film" """#);
        assert_eq!(split_args(&join_args(&args)), args);
    }
}
