//! The menu bar and the shortcuts.

use std::{thread, time::Duration};

use gpui_kit::{TestAppContext, point, px, test::TestQueryExt as _};
use serde_json::json;

use crate::support::Home;

#[gpui_kit::test]
fn the_menu_bar_opens_moves_and_closes(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.click("File");
    assert!(ui.has_label("Open data folder"));
    ui.press("right");
    assert!(!ui.has_label("Open data folder"));
    assert!(ui.has_label("Rescan"));
    ui.press("left left");
    assert!(ui.has_label("About lib-rand"));
    ui.press("escape");
    assert!(!ui.has_label("About lib-rand"));
    ui.press("alt-r");
    assert!(ui.has_label("Previous roll"));
    ui.click("Roll");
    assert!(!ui.has_label("Previous roll"));
}

#[gpui_kit::test]
fn menu_entries_do_their_work(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.click("Roll");
    ui.press("down enter");
    assert_eq!(ui.cards().len(), 9);
    ui.click("Help");
    ui.click_label("Keyboard shortcuts");
    assert!(ui.has("close"));
    ui.press("escape");
    assert!(!ui.has("close"));
}

#[gpui_kit::test]
fn the_theme_is_chosen_in_the_menu(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    for (name, key) in [
        ("Light", "light"),
        ("Dark", "dark"),
        ("Same as the device", "system"),
    ] {
        ui.click("View");
        ui.click_label("Theme");
        ui.click_label(name);
        assert!(!ui.has_label("Same as the device"));
        ui.cx.run_until_parked();
        let stored = Home::json(&home.paths().settings());
        assert_eq!(stored["theme"], json!(key));
    }
}

#[gpui_kit::test]
fn a_second_click_on_its_button_closes_a_menu(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("r");
    for (button, entry) in [
        ("cards", "4 cards"),
        ("past-rolls", "Picked from 40 items."),
    ] {
        let at = ui.center(button);
        for open in [true, false, true, false] {
            ui.click_at(at, 1);
            assert_eq!(ui.has_label(entry), open, "{button}");
        }
    }
    let card = |ui: &mut crate::support::Ui<'_>, index: usize| {
        let card = ui.find(("card", index)).bounds();
        point(card.right() - px(18.0), card.top() + px(18.0))
    };
    let (first, second) = (card(&mut ui, 0), card(&mut ui, 1));
    for (at, open) in [
        (first, true),
        (first, false),
        (first, true),
        (second, true),
        (second, false),
    ] {
        ui.click_at(at, 1);
        assert_eq!(ui.has_label("Remove from library"), open);
    }
}

#[gpui_kit::test]
fn the_keyboard_opens_the_menu_of_a_button(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-f");
    for _ in 0..10 {
        if ui.find("cards").focused() == Some(true) {
            break;
        }
        ui.press("tab");
    }
    assert_eq!(ui.find("cards").focused(), Some(true));
    ui.press("enter");
    assert!(ui.has_label("4 cards"));
}

/// What the app says about a player that does not start, if one was asked for.
fn failed_player(ui: &mut crate::support::Ui<'_>) -> Option<String> {
    for _ in 0..40 {
        ui.settle();
        if let Some(text) = ui.toast() {
            return Some(text);
        }
        thread::sleep(Duration::from_millis(5));
    }
    None
}

#[gpui_kit::test]
fn a_double_click_plays_only_a_card_that_got_both_clicks(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({
        "custom_players": [{ "name": "Nope", "cmd": ["no/such/player"] }],
        "default_player": "Nope",
    }));
    let mut ui = home.open(cx);
    ui.press("r");

    // An entry of a menu above the cards.
    let button = ui.center("cards");
    ui.click_at(button, 1);
    let entry = ui.update(|window, _| window.find_by_label("9 cards").bounds().center());
    ui.double_click_at(entry);
    assert!(!ui.has_label("4 cards"));
    assert_eq!(failed_player(&mut ui), None);

    // Beside a dialog, on a card that was clicked before.
    let mut card = ui.center(("card", 0_usize));
    card.x = gpui_kit::px(40.0);
    ui.click_at(card, 1);
    ui.press("ctrl-,");
    ui.double_click_at(card);
    assert!(!ui.has("settings-page"));
    assert_eq!(failed_player(&mut ui), None);

    // The button that brings a card back.
    ui.press("home shift-f10");
    ui.click_label("Remove from library");
    let undo = ui.center("undo");
    ui.double_click_at(undo);
    assert!(!ui.has("undo"));
    assert_eq!(failed_player(&mut ui), None);

    ui.double_click_at(card);
    assert!(failed_player(&mut ui).is_some());
}

#[gpui_kit::test]
fn a_shortcut_closes_the_open_menu(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("r");
    for keys in ["ctrl-r", "pagedown", "alt-left", "ctrl-f"] {
        // The keyboard has to be at the cards again after each of them.
        ui.press("home shift-f10");
        assert!(ui.has_label("Remove from library"), "before {keys}");
        ui.press(keys);
        assert!(!ui.has_label("Remove from library"), "{keys}");
    }
    assert_eq!(ui.find("search").focused(), Some(true));
    ui.press("escape escape");
    ui.press("home shift-f10");
    ui.press("ctrl-,");
    assert!(ui.has("settings-page"));
    ui.press("escape");
    assert!(!ui.has("settings-page"));
    assert!(!ui.has_label("Remove from library"));
}
