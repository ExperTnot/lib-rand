//! Rolling, the history and the number of cards.

use std::time::Duration;

use gpui_kit::{Role, TestAppContext, test::TestQueryExt as _};
use serde_json::json;

use crate::support::{Home, SONGS, TOTAL, Ui};

const UNDO: Duration = Duration::from_secs(10);

#[gpui_kit::test]
fn a_roll_shows_cards_and_is_remembered(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    assert!(ui.has("empty-state"));
    assert!(!ui.has("previous-roll"));

    ui.press("ctrl-r");
    let first = ui.cards();
    assert_eq!(first.len(), 9);
    assert!(!ui.has("empty-state"));

    ui.click("roll");
    let second = ui.cards();
    ui.close();

    // The last roll comes back after a restart.
    let mut ui = home.open(cx);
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
    assert_eq!(ui.find("previous-roll").disabled(), Some(true));
    ui.press("alt-left");
    assert_eq!(ui.cards(), first);
    ui.press("alt-right alt-right");
    assert_eq!(ui.cards(), third);

    ui.press("alt-left ctrl-r");
    assert_eq!(ui.find("next-roll").disabled(), Some(true));
    ui.press("alt-left");
    assert_eq!(ui.cards(), third);
}

#[gpui_kit::test]
fn a_new_number_of_cards_is_for_the_next_roll(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "layout_memory": "sticky" }));
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let first = ui.cards();
    assert_eq!(first.len(), 9);

    ui.click("cards");
    ui.click_label("4 cards");
    assert_eq!(ui.cards(), first);
    ui.press("ctrl-r");
    assert_eq!(ui.cards().len(), 4);
    ui.press("alt-left");
    assert_eq!(ui.cards(), first);
    ui.press("ctrl-r");
    assert_eq!(ui.cards().len(), 4, "going back does not change the number");
    ui.close();

    let history = Home::json(&home.paths().history());
    let layouts: Vec<_> = history["batches"]
        .as_array()
        .or_else(|| history.as_array())
        .unwrap()
        .iter()
        .map(|batch| batch["rows"].as_u64().unwrap() * batch["cols"].as_u64().unwrap())
        .collect();
    assert_eq!(layouts, [9, 4, 4]);
    assert_eq!(home.setting("layout_memory"), json!("sticky"));
}

#[gpui_kit::test]
fn a_roll_shows_all_its_cards(cx: &mut TestAppContext) {
    let home = Home::with_library();
    home.set(json!({ "grid_rows": 6, "grid_cols": 8 }));
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    assert_eq!(ui.cards().len() as u64, TOTAL);

    // Where they do not fit, the keys scroll.
    ui.resize(560.0, 380.0);
    let top = |ui: &mut Ui<'_>| ui.find(("card", 0_usize)).bounds().top();
    let before = top(&mut ui);
    ui.press("pagedown");
    assert!(top(&mut ui) < before);
    ui.press("pageup");
    assert_eq!(top(&mut ui), before);
}

#[gpui_kit::test]
fn enter_in_the_search_rolls_at_once(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-f");
    ui.type_text("song");
    ui.press("enter");
    let cards = ui.cards();
    assert_eq!(cards.len(), SONGS.min(9));
    assert!(cards.iter().all(|title| title.starts_with("Song")));
    assert_eq!(ui.find("search").focused(), Some(true));

    // Without a match the shown roll stays.
    ui.type_text(" nothing");
    ui.press("enter");
    assert_eq!(ui.cards(), cards);
    assert_eq!(ui.find("roll").disabled(), Some(true));
    ui.press("ctrl-a");
    ui.type_text("clip");
    ui.press("enter");
    assert!(ui.cards().iter().all(|title| title.starts_with("Clip")));
}

#[gpui_kit::test]
fn a_roll_does_not_wait_for_thumbnails(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let wait = parking_lot::Mutex::new(wait);
    let mut ui = home.open_with(
        move |_, _, _| {
            // Ends when the test does.
            let _ = wait.lock().recv();
            false
        },
        cx,
    );
    ui.press("ctrl-r");
    let first = ui.cards();
    assert_eq!(first.len(), 9);
    ui.press("ctrl-r");
    assert_ne!(ui.cards(), first);
    drop(go_on);
}

fn removed(title: &str) -> String {
    format!("{title}, removed from the library")
}

/// Selects a card and removes its item with the keyboard.
fn remove(ui: &mut Ui<'_>, keys: &str) {
    ui.press(keys);
    ui.press("shift-f10");
    ui.click_label("Remove from library");
}

#[gpui_kit::test]
fn a_removed_item_can_come_back(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    let before = ui.cards();
    let mut after = before.clone();
    after[0] = removed(&before[0]);

    // With Enter, and with the button in the card.
    remove(&mut ui, "home");
    assert_eq!(ui.cards(), after);
    ui.press("ctrl-c shift-f10");
    assert!(ui.toast().is_none() && !ui.has_label("Copy"));
    ui.press("enter");
    assert_eq!(ui.cards(), before);
    remove(&mut ui, "home");
    ui.click("undo");
    assert_eq!(ui.cards(), before);
    ui.wait(UNDO);
    assert_eq!(home.library().total_count().unwrap(), TOTAL);
}

#[gpui_kit::test]
fn a_removed_item_leaves_the_library_in_the_end(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    let left = |home: &Home| home.library().total_count().unwrap();
    ui.press("ctrl-r");
    let before = ui.cards();

    // After some time,
    remove(&mut ui, "home");
    assert_eq!(left(&home), TOTAL);
    ui.wait(UNDO);
    assert_eq!(left(&home), TOTAL - 1);
    assert_eq!(ui.label("count"), "39 items");
    assert!(!ui.has("undo"));
    assert_eq!(ui.cards()[0], removed(&before[0]));

    // with the next one,
    remove(&mut ui, "end");
    remove(&mut ui, "left");
    assert_eq!(left(&home), TOTAL - 2);
    // with the next roll,
    ui.press("ctrl-r");
    assert_eq!(left(&home), TOTAL - 3);
    assert!(ui.cards().iter().all(|title| !before[7..].contains(title)));
    ui.press("alt-left");
    assert_eq!(ui.cards(), before[1..7]);
    // and when the window closes.
    remove(&mut ui, "home");
    ui.close();
    assert_eq!(left(&home), TOTAL - 4);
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

#[gpui_kit::test]
fn letters_are_shortcuts_only_outside_of_text_fields(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("r");
    let cards = ui.cards();
    assert_eq!(cards.len(), 9);
    ui.press("/");
    assert_eq!(ui.find("search").focused(), Some(true));
    ui.press("r /");
    assert_eq!(ui.cards(), cards);
    ui.press("escape escape");
    ui.press("?");
    assert!(ui.has("close"));
    ui.press("r");
    ui.press("escape");
    assert_eq!(ui.cards(), cards);
}

#[gpui_kit::test]
fn past_rolls_open_from_their_list(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-h");
    assert!(
        !ui.has_label("Picked from 40 items."),
        "nothing to list yet"
    );
    ui.click("filter-audio");
    ui.press("ctrl-f");
    ui.type_text("clip 0");
    ui.press("enter");
    let first = ui.cards();
    ui.click("clear-filters");
    ui.press("ctrl-r");
    let second = ui.cards();

    let list = |ui: &mut Ui<'_>| {
        ui.update(|window, _| {
            window
                .find_all_by_role(Role::MenuItem)
                .iter()
                .filter_map(|row| row.label().map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        })
    };
    ui.click("past-rolls");
    assert!(ui.has_label("Picked from 40 items."));
    assert!(!ui.has_label("Use its search and filters"));
    let rows = list(&mut ui);
    let old = rows.last().unwrap().clone();
    assert!(old.ends_with("clip 0, Video only, 9 cards"), "{rows:?}");
    ui.click_label(&old);
    assert_eq!(ui.cards(), first);
    assert_ne!(first, second);

    ui.press("ctrl-h");
    ui.click_label("Use its search and filters");
    assert_eq!(ui.query(), "clip 0");
    assert_eq!(ui.label("count"), "12 items");
    assert_eq!(ui.cards(), first);
}
