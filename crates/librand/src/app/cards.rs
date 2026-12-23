//! What can be done with a card: play, open with, show, copy, drag, remove.

use std::{path::Path, sync::Arc};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FontWeight, IntoElement,
    Pixels, Point, SharedString, Window, anchored,
    component::menu::{PopupMenu, PopupMenuItem},
    deferred, div,
    prelude::*,
    px,
};
use librand_core::MediaItem;
use librand_shell::Player;

use super::{MainWindow, menus::OpenMenu};
use crate::{actions::CopyPath, deck::DeckEvent, icons::Icon, theme::palette, ui};

/// Above other content, below dialogs.
const MENU_LAYER: usize = 1;

/// A menu entry that calls the main window.
fn entry(
    label: impl Into<SharedString>,
    this: &Entity<MainWindow>,
    act: impl Fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>) + 'static,
) -> PopupMenuItem {
    let this = this.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        this.update(cx, |this, cx| act(this, window, cx));
    })
}

impl MainWindow {
    pub(super) fn on_deck(
        &mut self,
        event: &DeckEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DeckEvent::Play(item) => self.play(item, cx),
            DeckEvent::Menu(item, at) => self.open_card_menu(item.clone(), *at, window, cx),
            DeckEvent::CopyPath(item) => self.copy_text(&item.path, "Path copied.", cx),
            DeckEvent::Drag(item) => drag(item, window, cx),
            DeckEvent::EmptyAction => self.on_empty_action(window, cx),
        }
    }

    // ---- menu

    fn open_card_menu(
        &mut self,
        item: MediaItem,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity();
        let players = self.players();
        let default = self.default_player(&players).cloned();
        let focus = self.view_focus(cx);
        let icon_color = palette(cx).text;
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            let icon = |icon| ui::kit_icon(icon, 16.0, icon_color);
            let play_label: SharedString = match &default {
                Some(player) => format!("Play with {}", player.name).into(),
                None => "Play".into(),
            };
            let play = {
                let (this, item, label) = (this.clone(), item.clone(), play_label.clone());
                PopupMenuItem::element(move |_, _| {
                    div().font_weight(FontWeight::BOLD).child(label.clone())
                })
                .accessibility_label(play_label)
                .icon(icon(Icon::Play))
                .on_click(move |_, _, cx| this.update(cx, |this, cx| this.play(&item, cx)))
            };
            let open_with = {
                let (this, item) = (this.clone(), item.clone());
                move |mut menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                    for player in &players {
                        let (player, item) = (player.clone(), item.clone());
                        menu = menu.item(entry(player.name.clone(), &this, move |this, _, cx| {
                            this.launch(&player, &item, cx);
                        }));
                    }
                    if !players.is_empty() {
                        menu = menu.separator();
                    }
                    let item = item.clone();
                    menu.item(entry("System default", &this, move |this, _, cx| {
                        this.open_with_system(&item, cx);
                    }))
                }
            };
            let copy = {
                let (this, item, focus) = (this.clone(), item.clone(), focus.clone());
                move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                    let (name, file) = (item.clone(), item.clone());
                    menu.action_context(focus.clone())
                        .item(PopupMenuItem::new("Path").action(Box::new(CopyPath)))
                        .item(entry("File name", &this, move |this, _, cx| {
                            this.copy_text(&name.title, "File name copied.", cx);
                        }))
                        .item(entry("File", &this, move |this, _, cx| {
                            this.copy_file(&file, cx);
                        }))
                }
            };
            let (shown, gone) = (item.clone(), item.clone());
            menu.accessibility_label(SharedString::from(Arc::clone(&item.title)))
                .action_context(focus.clone())
                .min_w(px(190.0))
                .item(play)
                .submenu_with_icon(
                    Some(icon(Icon::External)),
                    "Open with",
                    window,
                    cx,
                    open_with,
                )
                .separator()
                .item(
                    entry("Show in folder", &this, move |this, _, cx| {
                        this.show_in_folder(&shown, cx);
                    })
                    .icon(icon(Icon::Folder)),
                )
                .submenu_with_icon(Some(icon(Icon::Copy)), "Copy", window, cx, copy)
                .separator()
                .item(
                    entry("Remove from library", &this, move |this, _, cx| {
                        this.remove_from_library(&gone, cx);
                    })
                    .icon(ui::kit_icon(Icon::Trash, 16.0, palette(cx).danger)),
                )
        });
        self.show_menu(OpenMenu::card(menu, at), window, cx);
    }

    /// The open card menu, at the pointer.
    pub(super) fn card_menu(&self) -> Option<AnyElement> {
        let (menu, at) = self.open_menu.as_ref()?.at_pointer()?;
        let menu = deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(8.0))
                .child(menu.clone()),
        )
        .with_priority(MENU_LAYER);
        Some(menu.into_any_element())
    }

    // ---- playing

    /// The player that a double click starts; `None` for the system's own choice.
    fn default_player<'a>(&self, players: &'a [Player]) -> Option<&'a Player> {
        let name = self.prefs.text("default_player");
        players
            .iter()
            .find(|player| !name.is_empty() && player.name == name)
    }

    fn play(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        let players = self.players();
        if let Some(player) = self.default_player(&players) {
            self.launch(player, item, cx);
            return;
        }
        let wanted = self.prefs.text("default_player");
        if !wanted.is_empty() {
            tracing::warn!(player = wanted, "The default player was not found");
            let text =
                format!("Default player “{wanted}” was not found. Using the system default.");
            self.show_toast(text, 5000, cx);
        }
        self.open_with_system(item, cx);
    }

    /// Does something slow with a file in the background; `failed` is shown when that
    /// does not work.
    fn with_file<E: std::fmt::Display + Send + 'static>(
        &self,
        item: &MediaItem,
        failed: String,
        act: impl FnOnce(&Path) -> Result<(), E> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let path = Arc::clone(&item.path);
        let done = cx.background_spawn(async move {
            let result = act(Path::new(&*path));
            if let Err(error) = &result {
                tracing::warn!(%path, %error, "Could not hand over a file");
            }
            result.is_ok()
        });
        cx.spawn(async move |this, cx| {
            if !done.await {
                // Fails only when the window is gone.
                let _ = this.update(cx, |this, cx| this.show_toast(failed, 6000, cx));
            }
        })
        .detach();
    }

    fn launch(&self, player: &Player, item: &MediaItem, cx: &mut Context<Self>) {
        tracing::info!(player = player.name, path = %item.path, "Starting a player");
        let failed = format!("Could not start {}. See the log for details.", player.name);
        let cmd = player.cmd.clone();
        self.with_file(
            item,
            failed,
            move |path| librand_shell::launch(&cmd, path),
            cx,
        );
    }

    fn open_with_system(&self, item: &MediaItem, cx: &mut Context<Self>) {
        tracing::info!(path = %item.path, "Opening with the system default");
        self.with_file(
            item,
            "No application could open that file.".into(),
            librand_shell::open_with_default,
            cx,
        );
    }

    fn show_in_folder(&self, item: &MediaItem, cx: &mut Context<Self>) {
        self.with_file(
            item,
            "Could not show that file in its folder.".into(),
            librand_shell::reveal_in_file_manager,
            cx,
        );
    }

    // ---- copying

    fn copy_text(&self, text: &str, done: &'static str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.show_toast(done, 2500, cx);
    }

    fn copy_file(&self, item: &MediaItem, cx: &mut Context<Self>) {
        match librand_shell::copy_file_to_clipboard(Path::new(&*item.path)) {
            Ok(()) => self.show_toast("File copied to the clipboard.", 2500, cx),
            Err(error) => {
                tracing::debug!(%error, "Could not copy a file");
                self.copy_text(
                    &item.path,
                    "Copied the path; files cannot be copied here.",
                    cx,
                );
            }
        }
    }

    // ---- removing

    fn remove_from_library(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        tracing::info!(path = %item.path, "Removing from the library");
        let (library, path) = (Arc::clone(&self.backend.library), Arc::clone(&item.path));
        self.jobs.post(move || {
            if let Err(error) = library.remove_paths(&[path]) {
                tracing::error!(%error, "Could not remove an item");
            }
        });
        self.feed.update(cx, |feed, cx| feed.remove(item.id, cx));
        self.render_roll(cx);
        self.recount(cx);
        let done = "Removed from the library index. Rescan (F5) to bring it back.";
        self.show_toast(done, 5000, cx);
    }
}

/// Hands the card over to the system's drag and drop. That runs its own message loop
/// until the file is dropped, so it must not start inside the event handler.
#[cfg(windows)]
fn drag(item: &MediaItem, window: &Window, cx: &App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window);
    let Ok(RawWindowHandle::Win32(handle)) = handle.map(|handle| handle.as_raw()) else {
        return;
    };
    let (hwnd, path) = (handle.hwnd.get(), Arc::clone(&item.path));
    cx.spawn(
        async move |_| match librand_shell::start_file_drag(hwnd, Path::new(&*path)) {
            Ok(outcome) => tracing::info!(%path, ?outcome, "Dragged a card"),
            Err(error) => tracing::warn!(%path, %error, "Could not start a drag"),
        },
    )
    .detach();
}

/// Elsewhere the cards themselves take part in the toolkit's drag and drop.
#[cfg(not(windows))]
fn drag(_: &MediaItem, _: &Window, _: &App) {}
