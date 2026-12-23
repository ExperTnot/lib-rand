//! Installed players, players the user added, and the one a double click starts.

use gpui_kit::{
    AppContext as _, Context, IntoElement, Role, SharedString, Window, component::IndexPath, div,
    prelude::*, px,
};
use librand_shell::{CustomPlayer, detect_players, merge_custom_players};

use super::{Choice, Event, Row, SettingsDialog, list, section_title, select};
use crate::{
    dialogs::{badge, command, muted},
    prefs,
    ui::{self, Usable},
};

impl SettingsDialog {
    pub(super) fn players_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let custom = Usable::from(self.marked_custom().is_some());
        let add = ui::push("add-player", "Add…", Usable::Yes, cx)
            .on_click(cx.listener(|this, _, window, cx| this.add_player(window, cx)));
        let edit = ui::push("edit-player", "Edit…", custom, cx)
            .on_click(cx.listener(|this, _, window, cx| this.edit_player(window, cx)));
        let remove = ui::push("remove-player", "Remove", custom, cx)
            .on_click(cx.listener(|this, _, window, cx| this.remove_player(window, cx)));
        let again = ui::push("detect-players", "Re-detect", Usable::Yes, cx)
            .on_click(cx.listener(|this, _, window, cx| this.detect_again(window, cx)));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_title("Double-click opens with"))
            .child(select(
                "default-player",
                "Double-click opens with",
                &self.default_player,
                240.0,
            ))
            .child(section_title("Players").mt(px(12.0)))
            .child(self.player_list(cx))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(add)
                    .child(edit)
                    .child(remove)
                    .child(div().flex_1())
                    .child(again),
            )
    }

    fn player_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let detected = self.detected.iter().map(|player| {
            let exe = player.cmd.first();
            let path = exe.map(|exe| exe.to_string_lossy().into_owned());
            (player.name.clone(), path.unwrap_or_default(), true)
        });
        let custom = self
            .custom
            .iter()
            .map(|player| (player.name.clone(), command::join_args(&player.cmd), false));
        let rows: Vec<_> = detected
            .chain(custom)
            .enumerate()
            .map(|(index, (name, path, detected))| {
                let (name, path) = (SharedString::from(name), SharedString::from(path));
                let row = Row {
                    id: ("player", index).into(),
                    role: Role::ListBoxOption,
                    name: name.clone(),
                    selected: self.marked_player == Some(index),
                };
                row.show(cx)
                    .h(px(36.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().min_w(px(96.0)).flex_shrink_0().child(name))
                    .child(
                        muted(path.clone(), cx)
                            .flex_1()
                            .min_w(px(40.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_middle(),
                    )
                    .children(detected.then(|| badge("Detected", cx)))
                    .tooltip(ui::tooltip_text(path))
                    .on_click(
                        cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                            this.marked_player = Some(index);
                            if event.click_count() == 2 {
                                this.edit_player(window, cx);
                            }
                            cx.notify();
                        }),
                    )
            })
            .collect();
        list("players", "Players", cx)
            .min_h(px(120.0))
            .children(rows)
    }

    /// The marked player, when it is one the user added.
    fn marked_custom(&self) -> Option<usize> {
        self.marked_player?
            .checked_sub(self.detected.len())
            .filter(|index| *index < self.custom.len())
    }

    /// Offers the system's choice and every player as the default one.
    pub(super) fn list_default_players(&self, window: &mut Window, cx: &mut Context<Self>) {
        let players = merge_custom_players(self.detected.clone(), &self.custom);
        let players = players.into_iter().map(|player| player.name);
        let mut choices = vec![Choice::new("System default", "")];
        choices.extend(players.map(|name| Choice::new(name.clone(), name)));
        let chosen = prefs::text(&self.draft, "default_player");
        let chosen = choices.iter().position(|choice| choice.value == chosen);
        let chosen = IndexPath::new(chosen.unwrap_or(0));
        self.default_player.update(cx, |list, cx| {
            list.set_items(choices, window, cx);
            list.set_selected_index(Some(chosen), window, cx);
        });
    }

    fn players_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_default_players(window, cx);
        cx.notify();
    }

    fn add_player(&self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = command::open(None, window, cx);
        cx.subscribe_in(
            &dialog,
            window,
            |this, _, command::Saved(player), window, cx| {
                this.custom.push(player.clone());
                this.marked_player = Some(this.detected.len() + this.custom.len() - 1);
                this.players_changed(window, cx);
            },
        )
        .detach();
    }

    fn edit_player(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.marked_custom() else {
            return;
        };
        let dialog = command::open(self.custom.get(index), window, cx);
        cx.subscribe_in(
            &dialog,
            window,
            move |this, _, command::Saved(player), window, cx| {
                this.change_player(index, player, window, cx);
            },
        )
        .detach();
    }

    fn change_player(
        &mut self,
        index: usize,
        player: &CustomPlayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = self.custom.get_mut(index) {
            if prefs::text(&self.draft, "default_player") == old.name {
                let name = player.name.clone().into();
                self.draft.insert("default_player".to_owned(), name);
            }
            old.clone_from(player);
        }
        self.players_changed(window, cx);
    }

    fn remove_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.marked_custom() {
            self.custom.remove(index);
            self.marked_player = None;
            self.players_changed(window, cx);
        }
    }

    fn detect_again(&mut self, window: &Window, cx: &mut Context<Self>) {
        tracing::info!("Looking for players again");
        let players = cx.background_spawn(async { detect_players() });
        self.looking = Some(cx.spawn_in(window, async move |this, cx| {
            let players = players.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.emit(Event::PlayersFound(players.clone()));
                this.detected = players;
                this.marked_player = None;
                this.players_changed(window, cx);
            });
        }));
    }
}
