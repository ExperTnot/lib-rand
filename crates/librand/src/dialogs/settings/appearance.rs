//! Theme, layouts and cards.

use gpui_kit::{App, Context, IntoElement, Window, div, prelude::*, px};

use super::{
    Choices, LayoutMemory, SettingsDialog, choices, chosen, help, option, radio, section_title,
    select,
};
use crate::{
    prefs::{self, Values},
    theme::ThemeChoice,
};

const DETAILS: [(&str, &str); 3] = [
    ("hover", "Show on hover"),
    ("always", "Always show"),
    ("never", "Hide"),
];

const SYSTEM_THEME: &str = if cfg!(windows) {
    "System follows the Windows light or dark setting."
} else {
    "System follows the light or dark setting of your desktop."
};

pub(super) fn details_choice(
    values: &Values,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Choices {
    let stored = prefs::text(values, "card_details");
    let at = DETAILS.iter().position(|(key, _)| *key == stored);
    choices(DETAILS.map(|(_, name)| name), at.unwrap_or(0), window, cx)
}

impl SettingsDialog {
    pub(super) fn chosen_details(&self, cx: &App) -> &'static str {
        DETAILS[chosen(&self.details, cx)].0
    }

    pub(super) fn appearance_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let themes = ThemeChoice::ALL.map(|choice| {
            let checked = self.theme == choice;
            radio(
                choice.key(),
                choice.label(),
                move |this| this.theme = choice,
                cx,
            )
            .checked(checked)
        });
        let fixed = self.layout_memory == LayoutMemory::Fixed;
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_title("Theme"))
            .children(themes)
            .child(help(SYSTEM_THEME, cx))
            .child(section_title("Layout per roll").mt(px(16.0)))
            .child(option(
                radio(
                    "layout-sticky",
                    "Sticky",
                    |this| this.layout_memory = LayoutMemory::Sticky,
                    cx,
                )
                .checked(!fixed),
                "Changing the layout also updates the roll you're viewing.",
                cx,
            ))
            .child(
                option(
                    radio(
                        "layout-fixed",
                        "Fixed",
                        |this| this.layout_memory = LayoutMemory::Fixed,
                        cx,
                    )
                    .checked(fixed),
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
