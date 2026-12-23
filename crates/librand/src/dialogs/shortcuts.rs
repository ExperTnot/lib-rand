//! The list of keyboard shortcuts.

use gpui_kit::{App, FontWeight, ScrollHandle, Window, component::h_flex, div, prelude::*, px};

use super::{badge, page_title, show};
use crate::{theme::palette, ui};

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

const ROW: f32 = 34.0;

pub fn open(window: &mut Window, cx: &mut App) {
    let scroll = ScrollHandle::new();
    let content = move |window: &mut Window, cx: &mut App| {
        let p = palette(cx);
        let rows = SHORTCUTS.map(|(keys, action)| {
            let keys = keys
                .split(", ")
                .map(|key| badge(key, cx).font_weight(FontWeight::SEMIBOLD));
            h_flex()
                .h(px(ROW))
                .flex_shrink_0()
                .child(
                    div()
                        .w(px(210.0))
                        .pl(px(8.0))
                        .flex()
                        .gap(px(4.0))
                        .children(keys),
                )
                .child(div().px(px(8.0)).child(action))
        });
        let height = (window.viewport_size().height - px(200.0)).min(px(456.0));
        div()
            .child(page_title("Keyboard shortcuts"))
            .child(
                div()
                    .relative()
                    .mt(px(16.0))
                    .h(height)
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(
                        div()
                            .id("shortcuts")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .children(rows),
                    )
                    .child(ui::scrollbar(&scroll, cx)),
            )
            .into_any_element()
    };
    show(px(520.0), "Keyboard shortcuts", content, window, cx);
}
