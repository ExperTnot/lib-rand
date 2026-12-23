//! The list of keyboard shortcuts.

use gpui_kit::{App, FontWeight, ScrollHandle, Window, div, prelude::*, px};

use super::{badge, page_title, show};
use crate::{theme::palette, ui};

const SHORTCUTS: [(&str, &str); 19] = [
    ("Ctrl+O", "Add folder"),
    ("Ctrl+,", "Settings"),
    ("Ctrl+Q", "Quit"),
    ("F5", "Rescan library"),
    ("Ctrl+R", "Randomize (in the feed: shuffle)"),
    ("Alt+Left", "Previous roll"),
    ("Alt+Right", "Next roll"),
    ("PgUp", "Previous page (in the feed: scroll)"),
    ("PgDn", "Next page (in the feed: scroll)"),
    ("Ctrl+I", "Roll details"),
    ("Ctrl+F", "Focus search"),
    ("Esc", "Clear search, filters, then selection"),
    ("F1", "Keyboard shortcuts"),
    ("Arrow keys", "Move selection"),
    ("Enter", "Play selected item"),
    ("Ctrl+C", "Copy path of selected item"),
    ("Menu / Shift+F10", "Open context menu"),
    ("Double-click", "Play"),
    ("Drag", "Drop an item into a player"),
];

const ROW: f32 = 34.0;

pub fn open(window: &mut Window, cx: &mut App) {
    let scroll = ScrollHandle::new();
    let content = move |window: &mut Window, cx: &mut App| {
        let p = palette(cx);
        let rows = SHORTCUTS.map(|(keys, action)| {
            let keys = keys
                .split(" / ")
                .map(|key| badge(key, cx).font_weight(FontWeight::SEMIBOLD));
            div()
                .h(px(ROW))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .w(px(160.0))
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
