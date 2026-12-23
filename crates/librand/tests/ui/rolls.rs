//! Rolling, the history, pages and layouts.

use gpui_kit::TestAppContext;
use serde_json::json;

use crate::support::{Home, TOTAL};

#[gpui_kit::test]
fn a_roll_shows_cards_and_is_remembered(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    assert!(ui.has("empty-state"));
    assert!(!ui.has("roll-number"));

    ui.press("ctrl-r");
    let first = ui.cards();
    assert_eq!(first.len(), 9);
    assert_eq!(ui.label("roll-number"), "1 / 1");
    assert!(!ui.has("empty-state"));

    ui.click("roll");
    assert_eq!(ui.label("roll-number"), "2 / 2");
    let second = ui.cards();
    ui.close();

    // The last roll comes back after a restart.
    let mut ui = home.open(cx);
    assert_eq!(ui.label("roll-number"), "2 / 2");
    assert_eq!(ui.cards(), second);
    ui.press("alt-left");
    assert_eq!(ui.cards(), first);
}

#[gpui_kit::test]
fn the_history_is_walked_with_buttons_and_keys(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let first = ui.cards();
    ui.press("ctrl-r");
    let second = ui.cards();
    ui.press("ctrl-r");
    let third = ui.cards();

    assert_eq!(ui.find("next-roll").disabled(), Some(true));
    ui.click("previous-roll");
    assert_eq!(ui.cards(), second);
    ui.press("alt-left");
    assert_eq!(ui.cards(), first);
    assert_eq!(ui.label("roll-number"), "1 / 3");
    assert_eq!(ui.find("previous-roll").disabled(), Some(true));
    ui.press("alt-left");
    assert_eq!(ui.label("roll-number"), "1 / 3");
    ui.press("alt-right alt-right");
    assert_eq!(ui.cards(), third);

    ui.press("alt-left ctrl-r");
    assert_eq!(ui.label("roll-number"), "4 / 4");
}

#[gpui_kit::test]
fn a_smaller_layout_gives_pages_and_keeps_the_roll(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let all = ui.cards();
    assert!(!ui.has("page-number"));

    ui.click("layout");
    ui.click_label("4 items");
    assert_eq!(ui.label("page-number"), "1 / 3");
    assert_eq!(ui.cards(), all[..4]);
    ui.press("pagedown");
    assert_eq!(ui.cards(), all[4..8]);
    ui.click("next-page");
    assert_eq!(ui.cards(), all[8..]);
    ui.press("pagedown");
    assert_eq!(ui.label("page-number"), "3 / 3");
    ui.click("previous-page");
    assert_eq!(ui.label("page-number"), "2 / 3");

    // The first card of the page stays in sight.
    ui.click("layout");
    ui.click_label("1 item");
    assert_eq!(ui.cards(), all[4..5]);
    assert_eq!(ui.label("page-number"), "5 / 9");
}

#[gpui_kit::test]
fn sticky_layouts_belong_to_their_roll(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    ui.click("layout");
    ui.click_label("4 items");
    ui.press("ctrl-r");
    assert_eq!(ui.cards().len(), 4);
    ui.click("layout");
    ui.click_label("9 items");
    assert_eq!(ui.label("layout"), "Layout: 9");
    ui.press("alt-left");
    assert_eq!(ui.label("layout"), "Layout: 4");
    assert_eq!(ui.label("page-number"), "1 / 3");
    ui.close();

    let history = Home::json(&home.paths().history());
    let layouts: Vec<_> = history["batches"]
        .as_array()
        .or_else(|| history.as_array())
        .unwrap()
        .iter()
        .map(|batch| (batch["rows"].clone(), batch["cols"].clone()))
        .collect();
    assert_eq!(layouts, [(json!(2), json!(2)), (json!(3), json!(3))]);
}

#[gpui_kit::test]
fn fixed_layouts_only_change_the_next_roll(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "layout_memory": "creation" }));
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let first = ui.cards();
    ui.click("layout");
    ui.click_label("4 items");
    assert_eq!(ui.cards(), first);
    assert_eq!(ui.label("layout"), "Layout: 4");
    ui.press("ctrl-r");
    assert_eq!(ui.cards().len(), 4);
    ui.press("alt-left");
    assert_eq!(ui.cards(), first);
}

#[gpui_kit::test]
fn a_removed_item_leaves_the_roll_and_the_library(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let before = ui.cards();
    ui.press("home");
    assert_eq!(ui.selected().as_ref(), Some(&before[0]));
    ui.press("shift-f10");
    ui.click_label("Remove from library");
    assert_eq!(ui.cards(), before[1..]);
    assert_eq!(
        ui.toast().unwrap(),
        "Removed from the library index. Rescan (F5) to bring it back."
    );
    assert_eq!(ui.label("count"), "39 items");
    assert_eq!(home.library().total_count().unwrap(), TOTAL - 1);
}

#[gpui_kit::test]
fn the_keyboard_moves_the_selection(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let cards = ui.cards();
    for (keys, index) in [
        ("home", 0),
        ("right", 1),
        ("down", 4),
        ("left", 3),
        ("end", 8),
        ("up", 5),
    ] {
        ui.press(keys);
        assert_eq!(ui.selected().as_ref(), Some(&cards[index]), "{keys}");
    }
    ui.press("ctrl-c");
    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert!(copied.unwrap().contains(&cards[5]));
    assert_eq!(ui.toast().unwrap(), "Path copied.");
    ui.press("escape");
    assert_eq!(ui.selected(), None);
}
