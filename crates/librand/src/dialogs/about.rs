//! Name, version and the folders of the app.

use gpui_kit::{
    App, Window,
    component::{h_flex, v_flex},
    prelude::*,
    px,
};

use super::{muted, show};
use crate::{args::Paths, icons::APP_ICON};

pub fn open(paths: &Paths, window: &mut Window, cx: &mut App) {
    let folders = [("Data folder", &paths.data), ("Log folder", &paths.logs())]
        .map(|(name, folder)| (name, folder.display().to_string()));
    let content = move |cx: &mut App| {
        let folders = folders
            .clone()
            .map(|(name, folder)| v_flex().child(name).child(muted(folder, cx)));
        let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
        let icon = gpui_kit::img(APP_ICON).size(px(48.0)).flex_shrink_0();
        let app = h_flex().gap(px(16.0)).child(icon);
        v_flex()
            .gap(px(16.0))
            .child(app.child(version))
            .children(folders)
            .into_any_element()
    };
    show("About lib-rand", px(480.0), content, window, cx);
}
