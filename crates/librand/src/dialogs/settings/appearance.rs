//! Theme and cards.

use gpui_kit::{
    Context, IntoElement,
    component::{h_flex, v_flex},
    prelude::*,
    px,
};

use super::{Choice, SettingsDialog, section_title, select};
use crate::theme::ThemeChoice;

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
        v_flex()
            .gap(px(8.0))
            .child(section_title("Theme"))
            .children(themes)
            .child(section_title("Cards").mt(px(16.0)))
            .child(
                h_flex()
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
