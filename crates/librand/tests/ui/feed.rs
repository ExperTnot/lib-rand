//! The endless feed.

use std::{fs, time::Duration};

use gpui_kit::{ScrollDelta, TestAppContext, point, px, test::TestWindowExt as _};
use librand_core::unix_now;
use serde_json::json;

use crate::support::{Home, Ui};

fn scroll(ui: &mut Ui<'_>, by: f32) {
    ui.update(|window, cx| {
        window.scroll("feed", ScrollDelta::Pixels(point(px(0.0), px(-by))), cx);
    });
    ui.wait(Duration::from_millis(200));
}

fn to_feed(ui: &mut Ui<'_>) {
    ui.click("cards");
    ui.click_label("Feed");
    ui.wait(Duration::from_secs(1));
}

#[gpui_kit::test]
fn the_feed_goes_on_and_builds_only_cards_in_sight(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    to_feed(&mut ui);
    assert_eq!(ui.label("cards"), "Cards per roll: Feed");
    assert!(!ui.has("previous-roll"));
    let first = ui.cards();
    assert!(!first.is_empty());
    for _ in 0..40 {
        scroll(&mut ui, 600.0);
        assert!(ui.cards().len() < 40);
    }
    assert!(!ui.cards().is_empty());
    assert_ne!(ui.cards(), first);
}

#[gpui_kit::test]
fn the_feed_comes_back_where_it_was(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    to_feed(&mut ui);
    for _ in 0..5 {
        scroll(&mut ui, 500.0);
    }
    ui.wait(Duration::from_secs(2));
    let shown = ui.cards();
    ui.close();
    let saved = Home::json(&home.paths().feed());
    assert!(!saved["feeds"][0]["recent"].as_array().unwrap().is_empty());
    assert_eq!(home.setting("view"), json!("feed"));

    let mut ui = home.open(cx);
    ui.wait(Duration::from_secs(1));
    assert_eq!(ui.cards(), shown);
}

#[gpui_kit::test]
fn a_feed_lasts_as_long_as_it_is_set(cx: &mut TestAppContext) {
    const HOUR: f64 = 3600.0;
    let home = Home::with_library();
    let mut ui = home.open(cx);
    to_feed(&mut ui);
    for _ in 0..5 {
        scroll(&mut ui, 500.0);
    }
    let shown = ui.cards();
    ui.close();
    let file = Home::json(&home.paths().feed());
    for (keep, hours, lasts) in [
        (None, 24.0 * 90.0, true),
        (Some(7_200), 1.0, true),
        (Some(7_200), 3.0, false),
    ] {
        let mut file = file.clone();
        file["feeds"][0]["savedAt"] = json!(unix_now() - hours * HOUR);
        fs::write(home.paths().feed(), file.to_string()).unwrap();
        if let Some(keep) = keep {
            home.set(json!({ "feed_keep_sec": keep }));
        }
        let mut ui = home.open(cx);
        ui.wait(Duration::from_secs(1));
        assert_eq!(ui.cards() == shown, lasts, "{keep:?} after {hours} hours");
        ui.close();
    }
}

#[gpui_kit::test]
fn only_a_shuffle_ends_a_feed(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    to_feed(&mut ui);
    for _ in 0..5 {
        scroll(&mut ui, 500.0);
    }
    let all = ui.cards();
    // At once, before the place is written down by itself.
    ui.press("ctrl-f");
    ui.type_text("clip");
    ui.wait(Duration::from_secs(1));
    scroll(&mut ui, 700.0);
    let clips = ui.cards();
    assert_ne!(clips, all);
    ui.press("ctrl-a backspace");
    ui.wait(Duration::from_secs(1));
    assert_eq!(ui.cards(), all, "without the search again");

    ui.click("cards");
    ui.click_label("9 cards");
    ui.wait(Duration::from_secs(1));
    to_feed(&mut ui);
    assert_eq!(ui.cards(), all, "after the rolls");

    ui.press("ctrl-r");
    ui.wait(Duration::from_secs(1));
    assert_ne!(ui.cards(), all);
    ui.press("ctrl-f");
    ui.type_text("clip");
    ui.wait(Duration::from_secs(1));
    assert_eq!(ui.cards(), clips, "the shuffle was for the other feed");
}

/// Version 0.2.0 held one feed and stored its filters twice. Its keys came from another
/// hash.
#[gpui_kit::test]
fn a_feed_of_an_older_version_goes_on(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-f");
    ui.type_text("clip");
    to_feed(&mut ui);
    for _ in 0..5 {
        scroll(&mut ui, 500.0);
    }
    ui.wait(Duration::from_secs(2));
    let shown = ui.cards();
    ui.close();
    let mut saved = Home::json(&home.paths().feed())["feeds"][0].take();
    saved["v"] = json!(1);
    saved["key"] = json!(r#"["clip", true, true, true]"#);
    saved["after"] = json!("7f3c91d0a55e2b18");
    for card in saved["recent"].as_array_mut().unwrap() {
        card["k"] = json!("7f3c91d0a55e2b18");
    }
    fs::write(home.paths().feed(), saved.to_string()).unwrap();

    let mut ui = home.open(cx);
    ui.wait(Duration::from_secs(1));
    assert_eq!(ui.query(), "clip");
    assert_eq!(ui.cards(), shown);
    for _ in 0..20 {
        scroll(&mut ui, 600.0);
    }
    assert!(!ui.cards().is_empty());
    assert_ne!(ui.cards(), shown);
    assert!(ui.cards().iter().all(|title| title.starts_with("Clip")));
}

#[gpui_kit::test]
fn a_search_makes_a_new_feed(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    to_feed(&mut ui);
    ui.press("ctrl-f");
    ui.type_text("song");
    ui.wait(Duration::from_millis(300));
    ui.wait(Duration::from_secs(1));
    let cards = ui.cards();
    assert!(!cards.is_empty());
    assert!(cards.iter().all(|title| title.starts_with("Song")));

    ui.type_text(" nothing");
    ui.wait(Duration::from_millis(300));
    ui.wait(Duration::from_secs(1));
    assert!(ui.cards().is_empty());
    ui.click("empty-action");
    ui.wait(Duration::from_secs(1));
    assert_eq!(ui.query(), "");
    assert!(!ui.cards().is_empty());
}

#[gpui_kit::test]
fn a_removed_card_keeps_its_place_in_the_feed(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    to_feed(&mut ui);
    ui.press("down");
    let gone = ui.selected().unwrap();
    ui.press("shift-f10");
    ui.click_label("Remove from library");
    let note = format!("{gone}, removed from the library");
    assert!(ui.cards().contains(&note));
    ui.click("undo");
    assert!(ui.cards().contains(&gone));
    ui.press("shift-f10");
    ui.click_label("Remove from library");
    ui.wait(Duration::from_secs(10));
    assert!(ui.cards().contains(&note));
    assert_eq!(ui.label("count"), "39 items");
    ui.press("ctrl-r");
    ui.wait(Duration::from_secs(1));
    assert!(!ui.cards().contains(&note));
}
