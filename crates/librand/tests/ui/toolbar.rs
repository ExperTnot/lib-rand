//! What the toolbar shows at each width of the window.

use gpui_kit::TestAppContext;

use crate::support::Home;

#[gpui_kit::test]
fn the_toolbar_gives_way_in_steps(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("ctrl-r");

    let mut widths = Vec::new();
    for (width, wide, bottom) in [
        (1180.0, true, false),
        (1050.0, true, false),
        (900.0, false, false),
        (700.0, false, true),
        (560.0, false, true),
    ] {
        ui.resize(width, 700.0);
        assert_eq!(ui.has("brand"), wide, "{width}");
        assert_eq!(ui.has("count"), wide, "{width}");
        assert_eq!(ui.has("bottom-bar"), bottom, "{width}");
        assert!(ui.has("roll-number"), "{width}");
        for id in ["search", "filter-video", "layout", "roll", "settings"] {
            let bounds = ui.find(id).bounds();
            assert!(f32::from(bounds.right()) <= width, "{id} at {width}");
        }
        widths.push(f32::from(ui.find("filter-video").bounds().size.width));
    }
    // The type filters lose their labels first.
    assert!(widths[1] < widths[0]);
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
