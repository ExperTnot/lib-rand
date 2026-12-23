//! Asks before something is thrown away.

use std::rc::Rc;

use gpui_kit::{
    ClickEvent, Context, FontWeight, Window, component::WindowExt as _, div, prelude::*, px,
};

use super::{Question, buttons, close_on_click, help, shape};
use crate::{
    icons::Icon,
    theme::palette,
    ui::{self, Usable, icon},
};

/// Shows the question; `act` runs when the user goes ahead. Enter is the safe answer.
pub fn open<V: 'static>(
    question: Question,
    act: impl Fn(&mut V, &mut Context<V>) + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    tracing::info!(title = question.title, "Asking for confirmation");
    let act = Rc::new(cx.listener(move |view, _: &ClickEvent, window, cx| {
        tracing::info!(title = question.title, "Confirmed");
        window.close_dialog(cx);
        act(view, cx);
    }));
    let safe = cx.focus_handle();
    let first = safe.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let p = palette(cx);
        let act = Rc::clone(&act);
        let go = ui::push("confirm", question.confirm, Usable::Yes, cx)
            .on_click(move |event, window, cx| act(event, window, cx));
        let cancel = ui::push("cancel", "Cancel", Usable::Yes, cx)
            .border_color(p.accent)
            .track_focus(&safe);
        let cancel = close_on_click(cancel);
        shape(dialog, px(420.0), cx)
            .title(question.title)
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(icon(Icon::Warning, 24.0, p.warning))
                    .child(
                        div()
                            .flex_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(question.text))
                            .child(help(question.info, cx).mt(px(4.0))),
                    ),
            )
            .footer(buttons([go, cancel]))
    });
    first.focus(window, cx);
}
