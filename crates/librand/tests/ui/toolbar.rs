//! What the toolbar shows at each width of the window.

use gpui_kit::TestAppContext;

use crate::support::Home;

#[gpui_kit::test]
fn everything_on_the_bar_stays_in_sight(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");
    for width in [1180.0, 900.0, 899.0, 700.0, 560.0] {
        ui.resize(width, 700.0);
        let mut end = 0.0;
        for id in [
            "search",
            "filter-video",
            "filter-audio",
            "cards",
            "roll",
            "previous-roll",
            "next-roll",
            "past-rolls",
            "settings",
        ] {
            let bounds = ui.find(id).bounds();
            assert!(f32::from(bounds.left()) >= end, "{id} at {width}");
            end = bounds.right().into();
        }
        assert!(end <= width, "{width}");
        let toolbar = ui.find("toolbar").bounds();
        assert_eq!(f32::from(toolbar.size.height), 48.0, "{width}");
    }
}

#[gpui_kit::test]
fn an_empty_library_cannot_be_rolled(cx: &mut TestAppContext) {
    let home = Home::new();
    let mut ui = home.open(cx);
    assert_eq!(ui.find("roll").disabled(), Some(true));
    assert!(ui.has("empty-state"));
    ui.press("ctrl-r");
    assert!(ui.cards().is_empty());
    ui.click("empty-action");
    assert!(ui.cx.did_prompt_for_paths());
}
