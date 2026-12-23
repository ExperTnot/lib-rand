//! The list of keyboard shortcuts.

use gpui_kit::{App, Window, component::h_flex, div, prelude::*, px};

use super::{muted, show};

const SHORTCUTS: [(&str, &str); 18] = [
    ("R, Ctrl+R", "Roll, or shuffle the feed"),
    ("Alt+Left, Alt+Right", "Previous and next roll"),
    ("Ctrl+H", "Past rolls"),
    ("/, Ctrl+F", "Search"),
    ("Enter", "In the search: roll"),
    ("|", "In the search: or, as in beach | snow"),
    ("Esc", "Clear the search, then the filters"),
    ("Arrow keys", "Move between the cards"),
    ("Page Up, Page Down", "Scroll"),
    ("Enter, Double-click", "Play the card"),
    ("Drag", "Drop the card into a player or a folder"),
    ("Ctrl+C", "Copy the path of the card"),
    ("Shift+F10", "Menu of the card"),
    ("Ctrl+O", "Add folder"),
    ("F5", "Rescan"),
    ("Ctrl+,", "Settings"),
    ("Ctrl+Q", "Quit"),
    ("?, F1", "Keyboard shortcuts"),
];

pub fn open(window: &mut Window, cx: &mut App) {
    let content = |cx: &mut App| {
        let rows = SHORTCUTS.map(|(keys, action)| {
            h_flex()
                .items_start()
                .py(px(4.0))
                .gap(px(16.0))
                .child(div().w(px(150.0)).flex_shrink_0().child(keys))
                .child(muted(action, cx).flex_1())
        });
        div().children(rows).into_any_element()
    };
    show("Keyboard shortcuts", px(480.0), content, window, cx);
}
