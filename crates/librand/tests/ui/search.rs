//! The search field, the filters and the order in which Escape takes them back.

use std::time::Duration;

use gpui_kit::TestAppContext;
use serde_json::json;

use crate::support::Home;

const PAUSE: Duration = Duration::from_millis(300);

#[gpui_kit::test]
fn typing_counts_after_a_pause_and_filters_the_next_roll(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    assert_eq!(ui.label("count"), "40 items");
    ui.press("ctrl-f");
    ui.type_text("song");
    ui.wait(Duration::from_millis(100));
    assert_eq!(ui.label("count"), "40 items");
    ui.wait(PAUSE);
    assert_eq!(ui.label("count"), "10 of 40");

    ui.press("ctrl-r");
    let cards = ui.cards();
    assert_eq!(cards.len(), 9);
    assert!(cards.iter().all(|title| title.starts_with("Song")));

    ui.press("ctrl-f");
    ui.type_text("nothing");
    ui.wait(PAUSE);
    assert_eq!(ui.label("count"), "0 of 40");
    ui.press("ctrl-r");
    assert_eq!(
        ui.toast().unwrap(),
        "No library items match the current search and filters."
    );
    assert_eq!(ui.label("roll-number"), "1 / 1");
}

#[gpui_kit::test]
fn matching_case_changes_what_is_found(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-f");
    ui.type_text("CLIP 05");
    ui.wait(PAUSE);
    assert_eq!(ui.label("count"), "1 of 40");
    ui.click("match-case");
    assert_eq!(ui.label("count"), "0 of 40");
    ui.click("match-case");
    assert_eq!(ui.label("count"), "1 of 40");
}

#[gpui_kit::test]
fn one_type_has_to_stay_on(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.click("filter-video");
    assert_eq!(ui.label("count"), "10 of 40");
    ui.click("filter-audio");
    assert_eq!(ui.label("count"), "10 of 40");
    assert_eq!(
        ui.toast().unwrap(),
        "At least one media type must stay selected."
    );
    ui.press("ctrl-r");
    assert!(ui.cards().iter().all(|title| title.starts_with("Song")));
    ui.close();
    assert_eq!(home.setting("filter_video"), json!(false));
    assert_eq!(home.setting("filter_audio"), json!(true));
}

#[gpui_kit::test]
fn escape_clears_one_thing_at_a_time(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    ui.press("home");
    ui.click("filter-audio");
    ui.press("ctrl-f");
    ui.type_text("clip");
    ui.wait(PAUSE);
    assert_eq!(ui.label("count"), "30 of 40");

    ui.press("escape");
    assert_eq!(ui.query(), "");
    assert_eq!(ui.label("count"), "30 of 40");
    assert!(ui.has("clear-filters"));
    ui.press("escape");
    assert_eq!(ui.label("count"), "40 items");
    assert!(!ui.has("clear-filters"));
    assert!(ui.selected().is_some());
    ui.press("escape");
    assert_eq!(ui.selected(), None);
    assert_eq!(ui.find("search").focused(), Some(true));
    ui.press("escape");
    assert_eq!(ui.find("search").focused(), Some(false));
}

#[gpui_kit::test]
fn the_cross_clears_search_and_filters(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.click("filter-video");
    ui.press("ctrl-f");
    ui.type_text("song 01");
    ui.wait(PAUSE);
    ui.click("clear-filters");
    assert_eq!(ui.query(), "");
    assert_eq!(ui.label("count"), "40 items");
    assert_eq!(ui.toast().unwrap(), "Search and filters cleared.");
    ui.wait(Duration::from_secs(4));
    assert_eq!(ui.toast(), None);
}
