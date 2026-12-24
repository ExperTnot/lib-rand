//! The past rolls: a list that opens over the cards.

use gpui_kit::{
    App, Context, Entity, Window,
    component::{
        h_flex,
        menu::{PopupMenu, PopupMenuItem},
    },
    div,
    prelude::*,
    px,
};
use jiff::{
    ZonedDateTime,
    civil::{Date, DateTime},
};
use librand_core::{Batch, Filters, compat::is_truthy};
use serde_json::Value;

use super::{MainWindow, View, menus::entry};
use crate::{
    format::{count, items},
    theme::palette,
};

/// The search and filters a roll was made with. Old rolls do not have all of them.
fn filters(batch: &Batch) -> Filters {
    let flag = |key: &str| batch.info.get(key).is_none_or(is_truthy);
    let query = batch.info.get("query").and_then(Value::as_str);
    Filters {
        query: query.unwrap_or_default().to_owned(),
        ignore_case: flag("ignore_case"),
        audio: flag("audio"),
        video: flag("video"),
    }
}

/// `beach, Video only, Match case`.
fn describe(filters: &Filters) -> String {
    let parts = [
        filters.query.trim(),
        if filters.audio { "" } else { "Video only" },
        if filters.video { "" } else { "Audio only" },
        if filters.ignore_case {
            ""
        } else {
            "Match case"
        },
    ];
    let parts = parts.into_iter().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(", ")
}

/// `Today 16:05` for the stored `2026-12-23 16:05:12`.
fn time(batch: &Batch, today: Date) -> String {
    let rolled = batch.info.get("rolled").and_then(Value::as_str);
    let Some(rolled) = rolled.and_then(|text| text.parse::<DateTime>().ok()) else {
        return "Unknown time".to_owned();
    };
    let day = match rolled.date() {
        date if date == today => "Today".to_owned(),
        date if Some(date) == today.yesterday().ok() => "Yesterday".to_owned(),
        date if date.year() == today.year() => date.strftime("%-d %b").to_string(),
        date => date.strftime("%-d %b %Y").to_string(),
    };
    format!("{day} {}", rolled.strftime("%H:%M"))
}

impl MainWindow {
    pub(super) fn past_menu(
        &self,
        menu: PopupMenu,
        this: &Entity<Self>,
        window: &Window,
        cx: &App,
    ) -> PopupMenu {
        let today = ZonedDateTime::now().date();
        let current = self.filters(cx);
        let view = window.viewport_size();
        let mut menu = menu
            .min_w(px(420.0))
            .max_w(px(420.0))
            .max_h((view.height - px(100.0)).min(px(560.0)));
        for (index, batch) in self.batches.iter().enumerate().rev() {
            let filters = filters(batch);
            let shown = self.view == View::Grid && index == self.batch;
            menu = menu.item(row(batch, &filters, today, cx).checked(shown).on_click({
                let this = this.clone();
                move |_, window, cx| {
                    this.update(cx, |this, cx| this.show_roll(index, window, cx));
                }
            }));
            if !shown {
                continue;
            }
            let pool = batch.info.get("pool_size").and_then(Value::as_u64);
            let missing = batch.paths.len().saturating_sub(self.deck.read(cx).count());
            let facts = [
                pool.map(|pool| format!("Picked from {}.", items(pool))),
                (missing > 0 && self.tasks.show.is_none())
                    .then(|| format!("{} no longer in the library.", items(missing as u64))),
            ];
            let facts: Vec<_> = facts.into_iter().flatten().collect();
            if !facts.is_empty() {
                menu = menu.label(facts.join(" "));
            }
            if filters != current {
                menu = menu.item(entry(
                    "Use its search and filters",
                    this,
                    move |this, window, cx| this.use_filters(&filters, window, cx),
                ));
            }
        }
        menu
    }

    fn show_roll(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!(roll = index + 1, "Showing a past roll");
        self.batch = index;
        if self.view == View::Feed {
            self.set_view(View::Grid, window, cx);
        } else {
            self.render_roll(cx);
        }
    }
}

fn row(batch: &Batch, filters: &Filters, today: Date, cx: &App) -> PopupMenuItem {
    let muted = palette(cx).muted;
    let (time, what) = (time(batch, today), describe(filters));
    let cards = count(batch.paths.len() as u64, "card");
    let label = [&*time, &what, &cards].join(", ");
    PopupMenuItem::element(move |_, _| {
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(12.0))
            .child(div().w(px(120.0)).flex_shrink_0().child(time.clone()))
            .child(div().flex_1().min_w_0().truncate().child(what.clone()))
            .child(div().text_color(muted).child(cards.clone()))
    })
    .accessibility_label(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use serde_json::json;

    fn batch(info: Value) -> Batch {
        let Value::Object(info) = info else {
            panic!("not an object: {info}");
        };
        Batch {
            paths: Vec::new(),
            rows: 1,
            cols: 1,
            info,
        }
    }

    #[test]
    fn times_are_short() {
        let today = date(2026, 3, 1);
        for (rolled, shown) in [
            ("2026-03-01 16:05:12", "Today 16:05"),
            ("2026-02-28 09:00:00", "Yesterday 09:00"),
            ("2026-01-16 18:33:59", "16 Jan 18:33"),
            ("2025-10-05 00:01:00", "5 Oct 2025 00:01"),
            ("", "Unknown time"),
        ] {
            assert_eq!(time(&batch(json!({ "rolled": rolled })), today), shown);
        }
        assert_eq!(time(&batch(json!({})), today), "Unknown time");
    }

    #[test]
    fn a_roll_tells_what_it_was_made_from() {
        let old = filters(&batch(json!({})));
        assert_eq!(old, Filters::default());
        assert_eq!(describe(&old), "");
        let info = json!({ "query": " beach ", "audio": false, "ignore_case": false });
        let shown = describe(&filters(&batch(info)));
        assert_eq!(shown, "beach, Video only, Match case");
    }
}
