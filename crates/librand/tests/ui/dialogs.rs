//! The settings and the details of a roll.

use std::fs;

use gpui_kit::TestAppContext;
use serde_json::json;

use crate::support::Home;

#[gpui_kit::test]
fn cancelled_settings_change_nothing(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let before = Home::json(&home.paths().settings());
    let mut ui = home.open(cx);
    for leave in ["escape", "cancel"] {
        ui.press("ctrl-,");
        assert!(ui.has("settings-dialog"));
        ui.click("Appearance");
        ui.click("light");
        ui.click("layout-fixed");
        match leave {
            "escape" => ui.press("escape"),
            _ => ui.click("cancel-settings"),
        }
        assert!(!ui.has("settings-dialog"));
    }
    assert_eq!(Home::json(&home.paths().settings()), before);
}

#[gpui_kit::test]
fn saved_settings_are_used_and_stored(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "from_the_future": [1, 2], "win_geometry": "AdnQywAD" }));
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    ui.click("settings");
    ui.click("scan-on-start");
    ui.click("Randomness");
    ui.click("karma-time");
    ui.click("Appearance");
    ui.click("light");
    ui.click("layout-fixed");
    ui.click("save-settings");
    assert!(!ui.has("settings-dialog"));
    ui.close();
    for (name, value) in [
        ("rescan_on_start", json!(true)),
        ("karma_mode", json!("time")),
        ("theme", json!("light")),
        ("layout_memory", json!("creation")),
        ("from_the_future", json!([1, 2])),
        ("win_geometry", json!("AdnQywAD")),
    ] {
        assert_eq!(home.setting(name), value, "{name}");
    }
    assert!(home.setting("win_bounds").is_object());
}

#[gpui_kit::test]
fn folders_are_marked_and_removed(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "paths": ["/a", "/b", "/c"] }));
    let mut ui = home.open(cx);
    ui.press("ctrl-,");
    ui.click(("folder", 1_usize));
    ui.click("remove-folder");
    assert!(ui.has(("folder", 1_usize)));
    assert!(!ui.has(("folder", 2_usize)));
    ui.click("cancel-settings");
    assert_eq!(home.setting("paths"), json!(["/a", "/b", "/c"]));
}

#[gpui_kit::test]
fn the_filters_of_a_roll_come_back(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.click("filter-video");
    ui.press("ctrl-f");
    ui.type_text("song 0");
    ui.wait(std::time::Duration::from_millis(300));
    ui.press("ctrl-r");
    ui.click("clear-filters");
    assert_eq!(ui.label("count"), "40 items");

    ui.press("ctrl-i");
    ui.click("use-filters");
    assert_eq!(ui.query(), "song 0");
    assert_eq!(ui.label("count"), "10 of 40");
    assert_eq!(
        ui.toast().unwrap(),
        "Applied the search and filters from that roll."
    );
}

#[gpui_kit::test]
fn the_settings_work_with_the_keyboard(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-,");
    ui.press("down down down");
    assert_eq!(ui.find("Appearance").selected(), Some(true));
    ui.press("up");
    ui.click("karma-time");
    ui.press("enter");
    assert!(!ui.has("settings-dialog"));
    assert_eq!(home.setting("karma_mode"), json!("time"));

    // The main window has the keyboard again.
    ui.wait(std::time::Duration::from_millis(500));
    ui.press("ctrl-r");
    assert_eq!(ui.cards().len(), 9);
}

#[gpui_kit::test]
fn clearing_the_thumbnails_tells_how_much_was_freed(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let thumbs = home.paths().cache.join("thumbs");
    fs::create_dir_all(&thumbs).unwrap();
    for name in ["a.jpg", "b.jpg"] {
        fs::write(thumbs.join(name), [0; 1536]).unwrap();
    }
    let mut ui = home.open(cx);
    ui.press("ctrl-,");
    ui.click("Thumbnails");
    assert_eq!(ui.label("cache-state"), "2 thumbnails, 3.0 KB");
    ui.click("clear-cache");
    ui.click("confirm");
    assert_eq!(ui.label("cache-state"), "Freed 3.0 KB (2 thumbnails)");
    assert_eq!(fs::read_dir(thumbs).unwrap().count(), 0);
}
