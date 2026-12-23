//! What can be done with a card: play, open with, show, copy, drag, remove.

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, FontWeight, IntoElement,
    SharedString, Task, Window, anchored,
    component::menu::{PopupMenu, PopupMenuItem},
    deferred, div,
    prelude::*,
    px,
};
use librand_core::MediaItem;
use librand_shell::Player;

use super::{
    MainWindow, View, logged,
    menus::{OpenMenu, Place, entry},
};
use crate::{
    actions::CopyPath,
    card::{Gone, type_name},
    deck::DeckEvent,
    format::{day, file_size, play_time},
};

/// Above other content, below dialogs.
const MENU_LAYER: usize = 1;
/// How long a removed item can be brought back.
const UNDO: Duration = Duration::from_secs(10);

/// An item that was removed here, but that the library still has.
pub(super) struct Removal {
    id: i64,
    path: Arc<str>,
    _timer: Task<()>,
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
            DeckEvent::Menu(item, at) => {
                self.open_card_menu(item.clone(), Place::Pointer(*at), window, cx);
            }
            // The press has closed the menu that was open; a second one on ⋯ ends there.
            DeckEvent::More(item, _) if self.pressed_more == Some(item.id) => {}
            DeckEvent::More(item, at) => {
                self.open_card_menu(item.clone(), Place::More(*at, item.id), window, cx);
            }
            DeckEvent::CopyPath(item) => self.copy_text(&item.path, "Path copied.", cx),
            DeckEvent::Drag(item) => drag(item, window, cx),
            DeckEvent::Undo => self.undo_removal(cx),
            DeckEvent::FeedMoved => self.save_feed_soon(cx),
        }
    }

    // ---- menu

    fn open_card_menu(
        &mut self,
        item: MediaItem,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity();
        let players = self.players();
        let default = self.default_player(&players).cloned();
        let focus = self.view_focus(cx);
        let length = self.images.read(cx).known_length(&item);
        let size = file_size(item.size.max(0).unsigned_abs());
        let facts = [Some(type_name(&item)), Some(size), length.map(play_time)];
        let facts = facts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let changed = day(item.mtime).map(|day| format!("Changed {day}"));
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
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
                .label(facts)
                .when_some(changed, |menu, changed| menu.label(changed))
                .separator()
                .item(play)
                .submenu("Open with", window, cx, open_with)
                .separator()
                .item(entry("Show in folder", &this, move |this, _, cx| {
                    this.show_in_folder(&shown, cx);
                }))
                .submenu("Copy", window, cx, copy)
                .separator()
                .item(entry("Remove from library", &this, move |this, _, cx| {
                    this.remove(&gone, cx);
                }))
        });
        self.show_menu(menu, place, window, cx);
    }

    /// The open card menu, at the pointer.
    pub(super) fn card_menu(&self) -> Option<AnyElement> {
        let Some(OpenMenu {
            menu,
            place: Place::Pointer(at) | Place::More(at, _),
            ..
        }) = &self.open_menu
        else {
            return None;
        };
        let menu = deferred(
            anchored()
                .position(*at)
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

    fn remove(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        tracing::info!(path = %item.path, "Removing from the library");
        self.commit_removal(cx);
        let timer = cx.background_executor().timer(UNDO);
        self.removal = Some(Removal {
            id: item.id,
            path: Arc::clone(&item.path),
            _timer: cx.spawn(async move |this, cx| {
                timer.await;
                // Fails only when the window is gone.
                let _ = this.update(cx, |this, cx| this.commit_removal(cx));
            }),
        });
        self.mark_gone(item.id, Some(Gone::Undoable), cx);
    }

    fn undo_removal(&mut self, cx: &mut Context<Self>) {
        if let Some(removal) = self.removal.take() {
            tracing::info!(path = %removal.path, "Not removed after all");
            self.mark_gone(removal.id, None, cx);
        }
    }

    /// Tells the library about a removed item. From now on it cannot be brought back.
    pub(super) fn commit_removal(&mut self, cx: &mut Context<Self>) {
        let Some(Removal { id, path, .. }) = self.removal.take() else {
            return;
        };
        self.mark_gone(id, Some(Gone::Final), cx);
        self.ask(
            move |backend| Some(logged("remove", backend.library.remove_paths(&[path]))),
            move |this, removed, cx| {
                if removed.is_none() {
                    this.mark_gone(id, None, cx);
                    this.show_toast("Could not remove it. See the log for details.", 6000, cx);
                    return;
                }
                this.recount(cx);
                if this.view == View::Feed {
                    this.refresh_feed_pool(cx);
                }
            },
            cx,
        )
        .detach();
    }

    fn mark_gone(&self, id: i64, gone: Option<Gone>, cx: &mut Context<Self>) {
        self.deck
            .update(cx, |deck, cx| deck.mark_gone(id, gone, cx));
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
