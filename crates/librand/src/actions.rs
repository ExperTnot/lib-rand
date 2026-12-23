//! What the menus and shortcuts can ask for, and the keys that do so.

use gpui_kit::{Action, App, KeyBinding, actions};

actions!(
    librand,
    [
        AddFolder,
        OpenSettings,
        OpenDataFolder,
        OpenLogFolder,
        Quit,
        Rescan,
        ResetKarma,
        Roll,
        PreviousRoll,
        NextRoll,
        ShowPastRolls,
        ClearHistory,
        FocusSearch,
        ShowShortcuts,
        ShowAbout,
        Escape,
    ]
);

actions!(cards, [SelectFirst, SelectLast, Play, CopyPath, ShowMenu]);

/// A menu of the menu bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarMenu {
    File,
    Library,
    Roll,
    View,
    Help,
}

/// Opens a menu of the menu bar, or closes it.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = librand, no_json)]
pub struct ShowBarMenu(pub BarMenu);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Selects the card next to the selected one.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = cards, no_json)]
pub struct Select(pub Direction);

/// Scrolls the cards by a screen.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = cards, no_json)]
pub struct ScrollPage(pub Direction);

/// Key context of the main window.
pub const WINDOW: &str = "Librand";
/// Key context of the grid and the feed.
pub const CARDS: &str = "Cards";

pub fn bind_keys(cx: &mut App) {
    let window = Some(WINDOW);
    let not_typing = Some("Librand && !Input && !PopupMenu");
    let cards = Some(CARDS);
    cx.bind_keys([
        KeyBinding::new("ctrl-o", AddFolder, window),
        KeyBinding::new("ctrl-,", OpenSettings, window),
        KeyBinding::new("ctrl-q", Quit, window),
        KeyBinding::new("f5", Rescan, window),
        KeyBinding::new("ctrl-r", Roll, window),
        KeyBinding::new("alt-left", PreviousRoll, window),
        KeyBinding::new("alt-right", NextRoll, window),
        KeyBinding::new("pageup", ScrollPage(Direction::Up), window),
        KeyBinding::new("pagedown", ScrollPage(Direction::Down), window),
        KeyBinding::new("ctrl-h", ShowPastRolls, window),
        KeyBinding::new("ctrl-f", FocusSearch, window),
        KeyBinding::new("f1", ShowShortcuts, window),
        KeyBinding::new("r", Roll, not_typing),
        KeyBinding::new("/", FocusSearch, not_typing),
        KeyBinding::new("?", ShowShortcuts, not_typing),
        KeyBinding::new("escape", Escape, window),
        KeyBinding::new("alt-f", ShowBarMenu(BarMenu::File), window),
        KeyBinding::new("f10", ShowBarMenu(BarMenu::File), window),
        KeyBinding::new("alt-l", ShowBarMenu(BarMenu::Library), window),
        KeyBinding::new("alt-r", ShowBarMenu(BarMenu::Roll), window),
        KeyBinding::new("alt-v", ShowBarMenu(BarMenu::View), window),
        KeyBinding::new("alt-h", ShowBarMenu(BarMenu::Help), window),
        KeyBinding::new("left", Select(Direction::Left), cards),
        KeyBinding::new("right", Select(Direction::Right), cards),
        KeyBinding::new("up", Select(Direction::Up), cards),
        KeyBinding::new("down", Select(Direction::Down), cards),
        KeyBinding::new("home", SelectFirst, cards),
        KeyBinding::new("end", SelectLast, cards),
        KeyBinding::new("enter", Play, cards),
        KeyBinding::new("ctrl-c", CopyPath, cards),
        KeyBinding::new("menu", ShowMenu, cards),
        KeyBinding::new("shift-f10", ShowMenu, cards),
    ]);
}
