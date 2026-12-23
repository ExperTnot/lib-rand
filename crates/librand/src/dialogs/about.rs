//! Name, version and the folders of the app.

use std::{path::Path, rc::Rc};

use gpui_kit::{App, SharedString, Window, div, prelude::*, px};

use super::{muted, page_title, show};
use crate::{
    app::TITLE,
    args::Paths,
    icons::{APP_ICON, Icon},
    ui::{self, Usable},
};

fn folder_row<F: Fn(&Path, &mut App) + 'static>(
    id: &'static str,
    name: &'static str,
    tip: &'static str,
    folder: &Path,
    open: &Rc<F>,
    cx: &App,
) -> impl IntoElement + use<F> {
    let shown = SharedString::from(folder.display().to_string());
    let (folder, open) = (folder.to_owned(), Rc::clone(open));
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(muted(name, cx).w(px(68.0)).flex_shrink_0())
        .child(
            div()
                .id((id, 0_usize))
                .flex_1()
                .min_w_0()
                .truncate()
                .child(shown.clone())
                .tooltip(ui::tooltip_text(shown)),
        )
        .child(
            ui::tool(id, Icon::External, tip, Usable::Yes, cx)
                .size(px(28.0))
                .on_click(move |_, _, cx| open(&folder, cx)),
        )
}

/// Shows the dialog; `open_folder` opens a folder in the file manager.
pub fn open(
    paths: &Paths,
    open_folder: impl Fn(&Path, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let open_folder = Rc::new(open_folder);
    let (data, logs) = (paths.data.clone(), paths.logs());
    let content = move |_: &mut Window, cx: &mut App| {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .gap(px(16.0))
                    .child(gpui_kit::img(APP_ICON).size(px(64.0)).flex_shrink_0())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(page_title(TITLE))
                            .child(muted(concat!("Version ", env!("CARGO_PKG_VERSION")), cx))
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .child("Roll the dice on your media library."),
                            ),
                    ),
            )
            .child(
                div()
                    .mt(px(24.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(folder_row(
                        "open-data",
                        "Data folder",
                        "Open data folder",
                        &data,
                        &open_folder,
                        cx,
                    ))
                    .child(folder_row(
                        "open-logs",
                        "Log folder",
                        "Open log folder",
                        &logs,
                        &open_folder,
                        cx,
                    )),
            )
            .into_any_element()
    };
    show(px(540.0), "About lib·rand", content, window, cx);
}
