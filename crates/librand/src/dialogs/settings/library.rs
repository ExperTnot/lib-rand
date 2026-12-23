//! Folders and scanning.

use gpui_kit::{Context, IntoElement, Modifiers, Role, SharedString, Window, div, prelude::*, px};

use super::{Event, Row, SettingsDialog, help, list, section_title, select};
use crate::{
    dialogs::{Pick, muted, pick_path},
    format::thousands,
    ui::{self, Usable},
};

impl SettingsDialog {
    pub(super) fn library_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let marked = !self.marked_folders.is_empty();
        let indexed = match self.indexed {
            Some(count) => format!("{} items indexed", thousands(count)),
            None => String::new(),
        };
        let add = ui::push("add-folder", "Add folder…", Usable::Yes, cx)
            .on_click(cx.listener(|this, _, window, cx| this.add_folder(window, cx)));
        let remove = ui::push("remove-folder", "Remove", marked.into(), cx)
            .on_click(cx.listener(|this, _, _, cx| this.remove_folders(cx)));
        let rescan = ui::push("rescan-now", "Rescan now", Usable::Yes, cx)
            .tooltip("Rescan the folders that are currently saved")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Rescan)));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_title("Folders"))
            .child(self.folder_list(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(add)
                    .child(remove)
                    .child(div().flex_1())
                    .child(muted(indexed, cx)),
            )
            .child(section_title("Scanning").mt(px(12.0)))
            .child(self.checkbox(
                "scan-on-start",
                "Scan when lib·rand starts",
                "rescan_on_start",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child("Rescan automatically")
                    .child(select(
                        "rescan-interval",
                        "Rescan automatically",
                        &self.interval,
                        150.0,
                    ))
                    .child(div().flex_1())
                    .child(rescan),
            )
    }

    fn folder_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows: Vec<_> = self
            .folders
            .iter()
            .enumerate()
            .map(|(index, folder)| {
                let folder = SharedString::from(folder.clone());
                let row = Row {
                    id: ("folder", index).into(),
                    role: Role::ListBoxOption,
                    name: folder.clone(),
                    selected: self.marked_folders.contains(&index),
                };
                row.show(cx)
                    .py(px(6.0))
                    .truncate()
                    .child(folder)
                    .on_click(
                        cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                            this.mark_folder(index, event.modifiers(), cx);
                        }),
                    )
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(help(
                    "No folders yet. Add a folder to build your library.",
                    cx,
                ))
        });
        list("folders", "Folders", cx)
            .tab_index(0)
            .min_h(px(100.0))
            .on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                if event.keystroke.key == "delete" {
                    this.remove_folders(cx);
                }
            }))
            .children(rows)
            .children(empty)
    }

    /// Ctrl adds a folder to the marked ones, Shift everything up to it.
    fn mark_folder(&mut self, index: usize, keys: Modifiers, cx: &mut Context<Self>) {
        if keys.shift {
            let from = self.marked_folders.first().copied().unwrap_or(index);
            self.marked_folders
                .extend(from.min(index)..=from.max(index));
        } else if keys.secondary(cx) {
            if !self.marked_folders.remove(&index) {
                self.marked_folders.insert(index);
            }
        } else {
            self.marked_folders = [index].into();
        }
        cx.notify();
    }

    fn remove_folders(&mut self, cx: &mut Context<Self>) {
        let marked = std::mem::take(&mut self.marked_folders);
        let mut index = 0;
        self.folders.retain(|_| {
            index += 1;
            !marked.contains(&(index - 1))
        });
        cx.notify();
    }

    fn add_folder(&self, window: &Window, cx: &mut Context<Self>) {
        let folder = pick_path(Pick::Folder, "Add media folder", cx);
        cx.spawn_in(window, async move |this, cx| {
            let folder = folder.await?;
            // Fails only when the dialog is gone.
            let _ = this.update(cx, |this, cx| {
                if !this.folders.contains(&folder) {
                    tracing::info!(folder, "Folder added in the settings");
                    this.folders.push(folder);
                    cx.notify();
                }
            });
            Some(())
        })
        .detach();
    }
}
