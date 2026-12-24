//! The settings and the other dialogs.

use std::{fs, sync::Arc, time::Duration};

use gpui_kit::{
    TestAppContext,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::support::{Home, Ui};

/// Opens the settings in a window that shows all of them.
fn settings<'a>(home: &Home, cx: &'a mut TestAppContext) -> Ui<'a> {
    let mut ui = home.open(cx);
    ui.resize(1180.0, 1600.0);
    ui.press("ctrl-,");
    assert!(ui.has("settings-page"));
    ui
}

/// Replaces the text of a field.
fn retype(ui: &mut Ui<'_>, field: &'static str, text: &str) {
    ui.click(field);
    ui.press("ctrl-a backspace");
    ui.type_text(text);
}

#[gpui_kit::test]
fn settings_take_effect_at_once(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let kept = json!({
        "from_the_future": [1, 2], "win_geometry": "AdnQywAD", "layout_memory": "fixed",
    });
    home.set(kept.clone());
    let mut ui = settings(&home, cx);
    for (control, name, value) in [
        ("rescan_on_start", "rescan_on_start", json!(true)),
        ("rescan_on_start-name", "rescan_on_start", json!(false)),
        ("karma_mode-1", "karma_mode", json!("time")),
        ("theme-2", "theme", json!("light")),
        ("card_details-2", "card_details", json!("never")),
        ("feed_keep_sec-2", "feed_keep_sec", json!(7200)),
    ] {
        ui.click(control);
        assert_eq!(home.setting(name), value, "{control}");
    }
    ui.click("rescan_interval_sec");
    ui.click_label("Every hour");
    assert_eq!(home.setting("rescan_interval_sec"), json!(3600));
    assert_eq!(
        ui.label("rescan_interval_sec"),
        "Rescan automatically: Every hour"
    );
    ui.press("escape");
    assert!(!ui.has("settings-page"));

    // The main window has the keyboard again.
    ui.wait(Duration::from_millis(500));
    ui.press("r");
    assert_eq!(ui.cards().len(), 9);
    ui.close();
    let Value::Object(kept) = kept else {
        unreachable!()
    };
    for (name, value) in kept {
        assert_eq!(home.setting(&name), value, "{name}");
    }
    assert!(home.setting("win_bounds").is_object());
}

#[gpui_kit::test]
fn a_typed_value_counts_when_it_is_confirmed_or_left(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "pool_window_value": 30, "pool_window_unit": "percent" }));
    let mut ui = settings(&home, cx);
    retype(&mut ui, "pool_window_value", "45");
    assert_eq!(home.setting("pool_window_value"), json!(30), "still typing");
    ui.press("enter");
    assert_eq!(home.setting("pool_window_value"), json!(45));
    assert!(ui.has("settings-page"));

    retype(&mut ui, "pool_window_value", "50");
    ui.press("tab");
    assert_eq!(home.setting("pool_window_value"), json!(50));

    retype(&mut ui, "pool_window_value", "400");
    ui.press("enter");
    assert_eq!(home.setting("pool_window_value"), json!(50), "not valid");
    // As a number of items it is.
    ui.click_label("items");
    assert_eq!(home.setting("pool_window_value"), json!(400));

    ui.click_label("For some time");
    retype(&mut ui, "half_life_hours", "1,5");
    ui.click("close");
    assert!(!ui.has("settings-page"));
    assert_eq!(home.setting("half_life_hours"), json!(1.5));
}

#[gpui_kit::test]
fn a_program_that_is_not_there_is_not_stored(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let program = home.paths().settings();
    let mut ui = settings(&home, cx);
    retype(&mut ui, "ffmpeg_path", "/no/such/ffmpeg");
    ui.press("enter");
    assert_eq!(home.setting("ffmpeg_path"), json!(""));
    let program = program.display().to_string();
    retype(&mut ui, "ffmpeg_path", &format!("\"{program}\""));
    ui.press("escape");
    assert!(!ui.has("settings-page"));
    assert_eq!(home.setting("ffmpeg_path"), json!(program));
}

#[gpui_kit::test]
fn removing_a_folder_asks_in_its_place(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "paths": ["/a", "/b", "/c"] }));
    let mut ui = settings(&home, cx);
    ui.click("remove /b");
    assert!(ui.has("confirm"));
    // Enter is the safe answer.
    ui.press("enter");
    assert!(!ui.has("confirm"));
    assert_eq!(home.setting("paths"), json!(["/a", "/b", "/c"]));
    // The keyboard is where it was before the question.
    ui.press("enter");
    ui.press("tab enter");
    assert!(!ui.has("confirm"));
    assert!(!ui.has("remove /b"));
    assert_eq!(home.setting("paths"), json!(["/a", "/c"]));
    // The keyboard still works when the control that had the focus is gone.
    ui.press("escape");
    assert!(!ui.has("settings-page"));
}

#[gpui_kit::test]
fn past_rolls_are_cleared_after_a_question(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.resize(1180.0, 1600.0);
    ui.press("r r ctrl-,");
    ui.click("clear-rolls");
    ui.click("cancel");
    assert!(ui.has("clear-rolls"));
    ui.click("clear-rolls");
    ui.click("confirm");
    assert!(!ui.has("clear-rolls"), "nothing left to clear");
    ui.press("escape");
    assert!(ui.has("empty-state"));
    assert!(!ui.has("past-rolls"));
}

#[gpui_kit::test]
fn stored_thumbnails_are_counted_and_deleted(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let thumbs = home.paths().cache.join("thumbs");
    fs::create_dir_all(&thumbs).unwrap();
    for name in ["a.jpg", "b.jpg"] {
        fs::write(thumbs.join(name), [0; 1536]).unwrap();
    }
    let mut ui = settings(&home, cx);
    assert_eq!(ui.label("stored-thumbnails"), "2 files, 3.0 KB");
    ui.click("delete-thumbnails");
    assert_eq!(ui.label("stored-thumbnails"), "0 files, 0 B");
    assert_eq!(fs::read_dir(thumbs).unwrap().count(), 0);
}

#[gpui_kit::test(iterations = 5)]
fn a_new_quality_reaches_every_picture(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "thumb_width": 256 }));
    let made = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&made);
    let mut ui = home.open_with(
        move |item, _, width| {
            seen.lock().push((item.title.clone(), width));
            false
        },
        cx,
    );
    ui.resize(1180.0, 1600.0);
    ui.press("ctrl-r");
    let wait = |ui: &mut Ui<'_>, width| {
        for _ in 0..200 {
            ui.settle();
            let mut titles: Vec<_> = made
                .lock()
                .iter()
                .filter(|made| made.1 == width)
                .cloned()
                .collect();
            titles.sort();
            titles.dedup();
            if titles.len() == 9 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    };
    assert!(wait(&mut ui, 256));
    ui.press("ctrl-,");
    // The cards are drawn before the setting is stored.
    ui.update(|window, cx| {
        let choice = window.find_by_label("Extra large").bounds().center();
        window.drag(choice, choice, cx);
        window.render_frame(cx);
    });
    assert!(wait(&mut ui, 768), "{:?}", made.lock());
}

#[gpui_kit::test]
fn players_are_added_changed_and_removed(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = settings(&home, cx);
    ui.click("add-player");
    ui.type_text("Cinema");
    ui.click("player-program");
    ui.type_text("cinema.exe");
    ui.click("player-arguments");
    ui.type_text("--title \"My film\"");
    ui.press("enter");
    assert!(!ui.has("save-player"));
    ui.press("escape");
    assert!(!ui.has("settings-page"));
    ui.press("ctrl-,");
    let cinema = json!({ "name": "Cinema", "cmd": ["cinema.exe", "--title", "My film"] });
    assert_eq!(home.setting("custom_players"), json!([cinema]));

    ui.click("default_player");
    ui.click_label("Cinema");
    assert_eq!(home.setting("default_player"), json!("Cinema"));
    ui.click(("edit-player", 0_usize));
    retype(&mut ui, "player-name", "Big screen");
    ui.click("save-player");
    assert_eq!(
        home.setting("custom_players")[0]["name"],
        json!("Big screen")
    );
    assert_eq!(home.setting("default_player"), json!("Big screen"));

    ui.click("remove-player-0");
    ui.click("confirm");
    assert_eq!(home.setting("custom_players"), json!([]));
    assert_eq!(home.setting("default_player"), json!(""));
    // The keyboard still works when the control that had the focus is gone.
    ui.press("escape");
    assert!(!ui.has("settings-page"));
}

#[gpui_kit::test]
fn the_row_with_the_keyboard_focus_is_in_sight(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.resize(560.0, 380.0);
    ui.press("ctrl-,");
    ui.click("add-folder");
    for _ in 0..17 {
        ui.press("tab");
        ui.settle();
    }
    let page = ui.find("settings-page").bounds();
    let field = ui.find("ffmpeg_path").bounds();
    assert!(page.contains(&field.center()), "{field:?} in {page:?}");
}

#[gpui_kit::test]
fn the_list_goes_to_a_section(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.resize(700.0, 500.0);
    ui.press("ctrl-,");
    assert!(!ui.has(("section", 0_usize)), "no room for it");
    ui.resize(1180.0, 500.0);
    let page = ui.find("settings-page").bounds();
    assert!(!page.contains(&ui.center("theme")));
    ui.click(("section", 4_usize));
    let page = ui.find("settings-page").bounds();
    assert!(page.contains(&ui.center("theme")));
    ui.click(("section", 0_usize));
    assert!(page.contains(&ui.center("add-folder")));
}

#[gpui_kit::test]
fn a_double_click_does_not_answer_a_question(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "paths": ["/a", "/b"] }));
    let mut ui = settings(&home, cx);
    let button = ui.center("remove /b");
    ui.double_click_at(button);
    assert!(ui.has("confirm"));
    assert_eq!(home.setting("paths"), json!(["/a", "/b"]));
    let confirm = ui.center("confirm");
    ui.click_at(confirm, 1);
    assert_eq!(home.setting("paths"), json!(["/a"]));
}

#[gpui_kit::test]
fn settings_stay_open_while_a_player_is_not_saved(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = settings(&home, cx);
    // An untouched form holds nothing back.
    ui.click("add-player");
    ui.press("escape");
    assert!(!ui.has("settings-page"));

    ui.wait(Duration::from_millis(500));
    ui.press("ctrl-,");
    ui.click("add-player");
    ui.type_text("Cinema");
    ui.press("escape");
    assert!(ui.has("settings-page"));
    let beside = gpui_kit::point(gpui_kit::px(20.0), gpui_kit::px(800.0));
    ui.click_at(beside, 1);
    assert!(ui.has("settings-page"));
    ui.click("close");
    assert!(ui.has("settings-page"));
    assert_eq!(ui.find("player-name").value(), Some("Cinema"));

    ui.click("cancel-player");
    ui.press("escape");
    assert!(!ui.has("settings-page"));
    assert_eq!(home.setting("custom_players"), json!([]));
}
