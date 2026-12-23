//! What the menus and shortcuts can ask for, and the keys that do so.

use gpui_kit::{App, KeyBinding, actions};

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
        PreviousPage,
        NextPage,
        RollDetails,
        ClearHistory,
        FocusSearch,
        ShowShortcuts,
        ShowAbout,
        Escape,
        FileMenu,
        LibraryMenu,
        RollMenu,
        ViewMenu,
        HelpMenu,
    ]
);

actions!(
    cards,
    [
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectFirst,
        SelectLast,
        Play,
        CopyPath,
        ShowMenu,
    ]
);

/// Key context of the main window.
pub const WINDOW: &str = "Librand";
/// Key context of the grid and the feed.
pub const CARDS: &str = "Cards";

pub fn bind_keys(cx: &mut App) {
    let window = Some(WINDOW);
    let cards = Some(CARDS);
    cx.bind_keys([
        KeyBinding::new("ctrl-o", AddFolder, window),
        KeyBinding::new("ctrl-,", OpenSettings, window),
        KeyBinding::new("ctrl-q", Quit, window),
        KeyBinding::new("f5", Rescan, window),
        KeyBinding::new("ctrl-r", Roll, window),
        KeyBinding::new("alt-left", PreviousRoll, window),
        KeyBinding::new("alt-right", NextRoll, window),
        KeyBinding::new("pageup", PreviousPage, window),
        KeyBinding::new("pagedown", NextPage, window),
        KeyBinding::new("ctrl-i", RollDetails, window),
        KeyBinding::new("ctrl-f", FocusSearch, window),
        KeyBinding::new("f1", ShowShortcuts, window),
        KeyBinding::new("escape", Escape, window),
        KeyBinding::new("alt-f", FileMenu, window),
        KeyBinding::new("f10", FileMenu, window),
        KeyBinding::new("alt-l", LibraryMenu, window),
        KeyBinding::new("alt-r", RollMenu, window),
        KeyBinding::new("alt-v", ViewMenu, window),
        KeyBinding::new("alt-h", HelpMenu, window),
        KeyBinding::new("left", SelectLeft, cards),
        KeyBinding::new("right", SelectRight, cards),
        KeyBinding::new("up", SelectUp, cards),
        KeyBinding::new("down", SelectDown, cards),
        KeyBinding::new("home", SelectFirst, cards),
        KeyBinding::new("end", SelectLast, cards),
        KeyBinding::new("enter", Play, cards),
        KeyBinding::new("ctrl-c", CopyPath, cards),
        KeyBinding::new("menu", ShowMenu, cards),
        KeyBinding::new("shift-f10", ShowMenu, cards),
    ]);
}
