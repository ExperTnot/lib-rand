//! The menu bar and the shortcuts.

use gpui_kit::TestAppContext;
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
    assert!(ui.has_label("About lib·rand"));
    ui.press("escape");
    assert!(!ui.has_label("About lib·rand"));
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
