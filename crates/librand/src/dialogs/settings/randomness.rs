//! How the dice remember past rolls.

use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Window,
    base::{input::InputState, slider::SliderState},
    component::{Disableable as _, input::NumberInput, slider::Slider},
    div,
    prelude::*,
    px,
};

use super::{Karma, SettingsDialog, chosen, option, radio, select};
use crate::{
    prefs::{self, Values},
    theme::{TEXT, palette},
    ui::CONTROL,
};

const HALF_LIVES: [f64; 10] = [0.25, 0.5, 1.0, 3.0, 6.0, 12.0, 24.0, 48.0, 72.0, 168.0];
const WINDOW_MAX: i64 = 100_000;
const WINDOW_DEFAULT: i64 = 20;

fn hours(hours: f64) -> String {
    if hours < 1.0 {
        format!("{} min", hours * 60.0)
    } else if hours < 24.0 {
        format!("{hours} h")
    } else {
        format!("{} days", hours / 24.0)
    }
}

pub(super) fn half_life_slider(values: &Values) -> SliderState {
    let stored = prefs::float(values, "half_life_hours").unwrap_or(1.0);
    let distance = |hours: f64| (hours - stored).abs();
    let nearest = HALF_LIVES
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| distance(**a).total_cmp(&distance(**b)))
        .map_or(0, |(index, _)| index);
    SliderState::new()
        .min(0.0)
        .max((HALF_LIVES.len() - 1) as f32)
        .step(1.0)
        .default_value(nearest as f32)
}

pub(super) fn window_value(
    values: &Values,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Entity<InputState> {
    let stored = match prefs::int(values, "pool_window_value") {
        0 => WINDOW_DEFAULT,
        value => value.clamp(1, WINDOW_MAX),
    };
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(stored.to_string())
            .min(1.0)
            .max(WINDOW_MAX as f64)
            .step(1.0)
    })
}

impl SettingsDialog {
    /// Value and unit of the pool window.
    pub(super) fn pool_window(&self, cx: &App) -> (i64, &'static str) {
        let value = self.window_value.read(cx).value();
        let digits: String = value.chars().filter(char::is_ascii_digit).collect();
        let value = digits.parse().unwrap_or(WINDOW_DEFAULT);
        let unit = ["percent", "count"][chosen(&self.window_unit, cx)];
        (value.clamp(1, WINDOW_MAX), unit)
    }

    pub(super) fn half_life_hours(&self, cx: &App) -> f64 {
        let at = self.half_life.read(cx).value().start().round() as usize;
        HALF_LIVES[at.min(HALF_LIVES.len() - 1)]
    }

    pub(super) fn randomness_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let faint = palette(cx).faint;
        let pool = self.karma == Karma::Pool;
        let recovery = format!(
            "Items regain half their chance after ≈ {}",
            hours(self.half_life_hours(cx))
        );
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(option(
                radio(
                    "karma-pool",
                    "Pool window (recommended)",
                    |this| this.karma = Karma::Pool,
                    cx,
                )
                .checked(pool),
                "The most recently rolled items get almost no chance. Their chance ramps back up \
                 to 100% at the edge of the window; items outside it are fully back in the pool.",
                cx,
            ))
            .child(
                div()
                    .pl(px(24.0))
                    .pt(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(!pool, |row| row.text_color(faint))
                    .child("Remember the last")
                    .child(
                        div().w(px(100.0)).child(
                            NumberInput::new(&self.window_value)
                                .accessibility_label("Size of the pool window")
                                .h(px(CONTROL))
                                .text_size(px(TEXT))
                                .disabled(!pool),
                        ),
                    )
                    .child(select(
                        "window-unit",
                        "Unit of the pool window",
                        &self.window_unit,
                        120.0,
                    )),
            )
            .child(
                option(
                    radio(
                        "karma-time",
                        "Time-based cooldown",
                        |this| this.karma = Karma::Time,
                        cx,
                    )
                    .checked(!pool),
                    "Each item's chance recovers smoothly over time after it is rolled.",
                    cx,
                )
                .mt(px(16.0)),
            )
            .child(
                div()
                    .pl(px(24.0))
                    .pt(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .when(pool, |row| row.text_color(faint))
                    .child(
                        div()
                            .w(px(180.0))
                            .when(pool, |slider| slider.opacity(0.4))
                            .child(
                                Slider::new(&self.half_life)
                                    .accessibility_label("Time until half the chance is back")
                                    .disabled(pool),
                            ),
                    )
                    .child(recovery),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_naturally() {
        let shown: Vec<_> = HALF_LIVES.into_iter().map(hours).collect();
        assert_eq!(shown[..4], ["15 min", "30 min", "1 h", "3 h"]);
        assert_eq!(shown[7..], ["2 days", "3 days", "7 days"]);
    }
}
