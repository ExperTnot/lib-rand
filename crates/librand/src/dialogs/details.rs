//! How a roll was made.

use std::rc::Rc;

use gpui_kit::{
    App, SharedString, Window,
    component::{WindowExt as _, button::Button},
    div,
    prelude::*,
    px,
};
use librand_core::{Filters, compat::is_truthy};
use serde_json::{Map, Value};

use super::{buttons, close_button, close_on_click, help, muted, page_title, shape};
use crate::ui::{self, Usable};

const NOTHING: &str = "No details recorded for this roll. Rolls created by an older version of \
                       lib·rand don't store them.";

fn flag(info: &Map<String, Value>, key: &str) -> bool {
    info.get(key).is_none_or(is_truthy)
}

fn text(info: &Map<String, Value>, key: &str) -> String {
    let text = match info.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(other) => other.to_string(),
    };
    if text.is_empty() {
        "Not recorded".to_owned()
    } else {
        text
    }
}

fn query(info: &Map<String, Value>) -> &str {
    info.get("query")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The rows of the dialog.
fn rows(info: &Map<String, Value>, per_page: u32) -> [(&'static str, String); 7] {
    let kinds: Vec<_> = [("video", "Video"), ("audio", "Audio")]
        .into_iter()
        .filter(|(key, _)| info.get(*key).is_some_and(is_truthy))
        .map(|(_, name)| name)
        .collect();
    let or = |text: String, other: &str| {
        if text.is_empty() {
            other.to_owned()
        } else {
            text
        }
    };
    let case = if flag(info, "ignore_case") {
        "No"
    } else {
        "Yes"
    };
    [
        ("Rolled", text(info, "rolled")),
        ("Search", or(query(info).trim().to_owned(), "—")),
        ("Match case", case.to_owned()),
        ("Types", or(kinds.join(" + "), "None")),
        ("Strategy", text(info, "randomness")),
        ("Per page", per_page.to_string()),
        ("Pool size", text(info, "pool_size")),
    ]
}

/// Shows the details of a roll with `per_page` cards on a page; `apply` gets the filters of the roll when the user wants them back.
pub fn open(
    title: SharedString,
    info: &Map<String, Value>,
    per_page: u32,
    apply: impl Fn(Filters, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let rows = (!info.is_empty()).then(|| rows(info, per_page));
    let filters = Filters {
        query: query(info).to_owned(),
        ignore_case: flag(info, "ignore_case"),
        audio: flag(info, "audio"),
        video: flag(info, "video"),
    };
    let apply = Rc::new(move |window: &mut Window, cx: &mut App| {
        window.close_dialog(cx);
        apply(filters.clone(), window, cx);
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(page_title(title.clone()));
        let (body, row): (_, Vec<Button>) = match &rows {
            None => (body.child(help(NOTHING, cx)), vec![close_button(cx)]),
            Some(rows) => {
                let rows = rows.iter().map(|(name, value)| {
                    div()
                        .flex()
                        .gap(px(16.0))
                        .child(muted(*name, cx).w(px(76.0)).flex_shrink_0())
                        .child(div().flex_1().min_w_0().child(value.clone()))
                });
                let apply = Rc::clone(&apply);
                let close = ui::push("close", "Close", Usable::Yes, cx);
                let use_them = ui::primary("use-filters", "Use these filters", Usable::Yes, cx)
                    .tooltip("Set the search and type filters to the ones used for this roll")
                    .on_click(move |_, window, cx| apply(window, cx));
                let rows = div()
                    .mt(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(rows);
                (body.child(rows), vec![close_on_click(close), use_them])
            }
        };
        let (enter, has_filters) = (Rc::clone(&apply), rows.is_some());
        shape(dialog, px(520.0), cx)
            .pt(px(24.0))
            .pb(px(16.0))
            .pl(px(24.0))
            .pr(px(24.0))
            .child(body.child(buttons(row).mt(px(16.0))))
            .on_ok(move |_, window, cx| {
                if has_filters {
                    enter(window, cx);
                    return false; // closed already
                }
                true
            })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rows_read_like_the_python_app() {
        let info = json!({
            "rolled": "2024-05-01 12:00", "query": " cats ", "ignore_case": false,
            "audio": false, "video": true, "randomness": null, "pool_size": 12,
        });
        let rows = rows(info.as_object().unwrap(), 6);
        assert_eq!(rows[0].1, "2024-05-01 12:00");
        assert_eq!(rows[1].1, "cats");
        assert_eq!(rows[2].1, "Yes");
        assert_eq!(rows[3].1, "Video");
        assert_eq!(rows[4].1, "Not recorded");
        assert_eq!(rows[6].1, "12");
    }
}
