//! Theme, layouts and cards.

use gpui_kit::{Context, IntoElement, div, prelude::*, px};

use super::{Choice, SettingsDialog, help, option, section_title, select};
use crate::theme::ThemeChoice;

const SYSTEM_THEME: &str = if cfg!(windows) {
    "System follows the Windows light or dark setting."
} else {
    "System follows the light or dark setting of your desktop."
};

pub(super) fn details() -> Vec<Choice> {
    vec![
        Choice::new("Show on hover", "hover"),
        Choice::new("Always show", "always"),
        Choice::new("Hide", "never"),
    ]
}

impl SettingsDialog {
    pub(super) fn appearance_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let themes = ThemeChoice::ALL
            .map(|theme| self.radio(theme.key(), theme.label(), ("theme", theme.key()), cx));
        let sticky = ("layout_memory", "sticky");
        let fixed = ("layout_memory", "creation");
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_title("Theme"))
            .children(themes)
            .child(help(SYSTEM_THEME, cx))
            .child(section_title("Layout per roll").mt(px(16.0)))
            .child(option(
                self.radio("layout-sticky", "Sticky", sticky, cx),
                "Changing the layout also updates the roll you're viewing.",
                cx,
            ))
            .child(
                option(
                    self.radio("layout-fixed", "Fixed", fixed, cx),
                    "Each roll keeps the layout it was created with; changes apply to new rolls.",
                    cx,
                )
                .mt(px(4.0)),
            )
            .child(section_title("Cards").mt(px(16.0)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child("File type and size")
                    .child(select(
                        "card-details",
                        "File type and size",
                        &self.details,
                        200.0,
                    )),
            )
    }
}
