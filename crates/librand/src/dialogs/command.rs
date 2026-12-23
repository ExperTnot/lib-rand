//! Adds or changes a custom player.

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, IntoElement, Render, Window,
    base::input::{InputEvent, InputState},
    component::{WindowExt as _, input::Input},
    div,
    prelude::*,
    px,
};
use librand_core::media::resolve_tool;
use librand_shell::CustomPlayer;

use super::{Status, buttons, close_on_click, help, pick_program, shape, status_line};
use crate::{
    theme::TEXT,
    ui::{self, CONTROL, Usable},
};

/// The player as the user left it, when it was saved.
#[derive(Debug, Clone)]
pub struct Saved(pub CustomPlayer);

pub struct CommandDialog {
    name: Entity<InputState>,
    program: Entity<InputState>,
    arguments: Entity<InputState>,
    missing: bool,
}

impl EventEmitter<Saved> for CommandDialog {}

/// Splits arguments at spaces, except inside quotes.
#[must_use]
pub fn split_args(text: &str) -> Vec<String> {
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
#[must_use]
pub fn join_args(args: &[String]) -> String {
    let quoted = args.iter().map(|arg| {
        if arg.is_empty() || arg.contains(' ') {
            format!("\"{arg}\"")
        } else {
            arg.clone()
        }
    });
    quoted.collect::<Vec<_>>().join(" ")
}

impl CommandDialog {
    fn new(player: Option<&CustomPlayer>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (name, program, arguments) = match player {
            Some(player) => {
                let (program, arguments) = match player.cmd.split_first() {
                    Some((program, arguments)) => (program.clone(), join_args(arguments)),
                    None => Default::default(),
                };
                (player.name.clone(), program, arguments)
            }
            None => Default::default(),
        };
        let mut field = |value: String, hint: &'static str| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(value)
            });
            cx.subscribe(&field, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.check(cx);
                }
            })
            .detach();
            field
        };
        let example = if cfg!(windows) {
            r"C:\Program Files\VideoLAN\VLC\vlc.exe"
        } else {
            "/usr/bin/vlc"
        };
        let mut this = Self {
            name: field(name, "e.g. VLC (fullscreen)"),
            program: field(program, example),
            arguments: field(arguments, "Optional, e.g. --fullscreen --play-and-exit"),
            missing: false,
        };
        this.check(cx);
        this
    }

    fn program(&self, cx: &App) -> String {
        let program = self.program.read(cx).value();
        program.trim().trim_matches('"').to_owned()
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        let program = self.program(cx);
        self.missing = !program.is_empty() && resolve_tool(&program, &program).is_none();
        cx.notify();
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

    /// Returns whether the dialog can close.
    fn save(&self, cx: &mut Context<Self>) -> bool {
        let player = self.player(cx);
        if let Some(player) = player.clone() {
            cx.emit(Saved(player));
        }
        player.is_some()
    }

    fn browse(&self, window: &Window, cx: &mut Context<Self>) {
        pick_program(&self.program, "Choose program", window, cx);
    }
}

impl Render for CommandDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |label: &'static str, id: &'static str, state: &Entity<InputState>| {
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(div().w(px(64.0)).flex_shrink_0().child(label))
                .child(
                    Input::new(state)
                        .id(id)
                        .aria_label(label)
                        .h(px(CONTROL))
                        .text_size(px(TEXT))
                        .flex_1(),
                )
        };
        let browse = ui::push("browse", "Browse…", Usable::Yes, cx)
            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)));
        let usable = Usable::from(self.player(cx).is_some());
        let save = ui::primary("save-player", "Save", usable, cx).on_click(cx.listener(
            |this, _, window, cx| {
                if this.save(cx) {
                    window.close_dialog(cx);
                }
            },
        ));
        let cancel = close_on_click(ui::push("cancel-player", "Cancel", Usable::Yes, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(row("Name", "player-name", &self.name))
            .child(
                row("Program", "player-program", &self.program)
                    .child(div().ml(px(-4.0)).child(browse)),
            )
            .child(row("Arguments", "player-arguments", &self.arguments))
            .children(self.missing.then(|| {
                let text = "This program was not found. The player may fail to start.";
                status_line(&Status::Warning(text.into()), cx).mt(px(4.0))
            }))
            .child(help("The media file path is appended after the arguments.", cx).mt(px(4.0)))
            .child(buttons([cancel, save]).mt(px(4.0)))
    }
}

/// Opens the dialog for a new player, or to change one. Tells with [`Saved`].
pub fn open(
    player: Option<&CustomPlayer>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<CommandDialog> {
    let view = cx.new(|cx| CommandDialog::new(player, window, cx));
    let shown = view.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let entered = shown.clone();
        shape(dialog, px(520.0), cx)
            .title("Custom player")
            .child(shown.clone())
            .on_ok(move |_, _, cx| entered.update(cx, |dialog, cx| dialog.save(cx)))
    });
    let name = view.read(cx).name.clone();
    name.update(cx, |name, cx| name.focus(window, cx));
    view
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
