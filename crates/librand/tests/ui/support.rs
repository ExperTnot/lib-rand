//! A made-up library, and a window to look at it.

use std::{fs, path::Path, sync::Arc, time::Duration};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, Role, TestAppContext, Window,
    base::Root,
    px, size,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use librand::{
    actions,
    app::MainWindow,
    args::{Args, Paths},
    backend::Backend,
};
use librand_core::library::FoundFile;
use librand_core::{Kind, Library, MediaItem, SettingsStore, ThumbOptions};
use serde_json::{Value, json};
use tempfile::TempDir;

pub const VIDEOS: usize = 30;
pub const SONGS: usize = 10;
pub const TOTAL: u64 = (VIDEOS + SONGS) as u64;

const FOLDER: &str = if cfg!(windows) {
    r"Q:\media"
} else {
    "/srv/media"
};

fn found(kind: Kind, index: usize) -> FoundFile {
    let (name, folder, extension) = match kind {
        Kind::Video => ("Clip", "clips", "mp4"),
        Kind::Audio => ("Song", "songs", "mp3"),
    };
    let title = format!("{name} {index:02}");
    let path = Path::new(FOLDER)
        .join(folder)
        .join(format!("{title}.{extension}"));
    FoundFile {
        path: path.to_string_lossy().into_owned(),
        kind,
        title,
        size: 1_000_000,
        mtime: 1.0,
    }
}

/// The data folder of an app that ran before.
pub struct Home {
    dir: TempDir,
}

impl Home {
    /// No folders, no library.
    pub fn new() -> Self {
        let home = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        home.set(json!({ "rescan_on_start": false }));
        home
    }

    pub fn with_library() -> Self {
        let home = Self::new();
        home.set(json!({ "paths": [FOLDER], "grid_rows": 3, "grid_cols": 3 }));
        let videos = (0..VIDEOS).map(|index| found(Kind::Video, index));
        let songs = (0..SONGS).map(|index| found(Kind::Audio, index));
        let files: Vec<_> = videos.chain(songs).collect();
        home.library().upsert_many(&files).unwrap();
        home
    }

    pub fn paths(&self) -> Paths {
        let args = Args {
            data_dir: Some(self.dir.path().join("data")),
            cache_dir: Some(self.dir.path().join("cache")),
        };
        Paths::resolve(&args).unwrap()
    }

    /// Changes settings while the app is not running.
    pub fn set(&self, new: Value) {
        let store = SettingsStore::open(self.paths().settings());
        for (name, value) in new.as_object().unwrap() {
            store.set(name, value.clone());
        }
    }

    /// A setting as it is in the file.
    pub fn setting(&self, name: &str) -> Value {
        SettingsStore::open(self.paths().settings())
            .get(name)
            .unwrap_or_default()
    }

    pub fn json(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    pub fn library(&self) -> Library {
        Library::open(self.paths().library()).unwrap()
    }

    pub fn open<'a>(&self, cx: &'a mut TestAppContext) -> Ui<'a> {
        self.open_with(|_, _, _| false, cx)
    }

    /// Opens the app with a way of its own to make thumbnails.
    pub fn open_with<'a>(
        &self,
        maker: impl Fn(&MediaItem, &Path, u32) -> bool + Send + Sync + 'static,
        cx: &'a mut TestAppContext,
    ) -> Ui<'a> {
        cx.executor().allow_parking();
        let settings = Arc::new(SettingsStore::open(self.paths().settings()));
        let options = ThumbOptions {
            workers: 1,
            maker: Some(Arc::new(maker)),
            ..ThumbOptions::default()
        };
        let data = Backend::open_with(self.paths(), settings, options).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            actions::bind_keys(cx);
        });
        let mut shown = None;
        let window = cx.open_window(size(px(1180.0), px(760.0)), |window, cx| {
            let view = cx.new(|cx| MainWindow::new(data, window, cx));
            shown = Some(view.clone());
            Root::new(view, window, cx)
        });
        let mut ui = Ui {
            cx,
            window: window.into(),
            view: shown.unwrap(),
        };
        ui.update(|window, _| window.activate_window());
        ui.settle();
        ui
    }
}

/// The main window, driven like a user would.
pub struct Ui<'a> {
    pub cx: &'a mut TestAppContext,
    pub window: AnyWindowHandle,
    pub view: Entity<MainWindow>,
}

impl Ui<'_> {
    pub fn update<R>(&mut self, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx
            .update_window(self.window, |_, window, cx| act(window, cx))
            .unwrap()
    }

    /// Lets everything finish that does not wait for a timer.
    pub fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.update(|window, cx| window.render_frame(cx));
        }
    }

    pub fn wait(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.settle();
    }

    pub fn press(&mut self, keys: &str) {
        self.update(|window, cx| {
            for key in keys.split(' ') {
                window.press(key, cx);
            }
        });
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        self.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    pub fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    /// Presses and releases the left button; a frame is drawn in between, as in the real app.
    /// `count` is 2 for the second click of a double click.
    pub fn click_at(&mut self, position: Point<Pixels>, count: usize) {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let moved = PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        });
        let down = PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: count,
            first_mouse: false,
        });
        let up = PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: count,
        });
        for event in [moved, down, up] {
            self.update(|window, cx| window.dispatch_event(event, cx));
            self.settle();
        }
    }

    pub fn double_click_at(&mut self, position: Point<Pixels>) {
        self.click_at(position, 1);
        self.click_at(position, 2);
    }

    pub fn center(&mut self, id: impl Into<gpui_kit::ElementId>) -> Point<Pixels> {
        self.find(id).bounds().center()
    }

    pub fn click_label(&mut self, label: &str) {
        self.update(|window, cx| {
            let center = window.find_by_label(label).bounds().center();
            let zero = gpui_kit::point(px(0.0), px(0.0));
            window.drag(center, center + zero, cx);
        });
        self.settle();
    }

    pub fn find(&mut self, id: impl Into<gpui_kit::ElementId>) -> ElementSnapshot {
        self.update(|window, _| window.find(id))
    }

    pub fn has(&mut self, id: impl Into<gpui_kit::ElementId>) -> bool {
        self.update(|window, _| window.try_find(id)).is_some()
    }

    pub fn has_label(&mut self, label: &str) -> bool {
        self.update(|window, _| !window.find_all_by_label(label).is_empty())
    }

    /// What the control is called now.
    pub fn label(&mut self, id: impl Into<gpui_kit::ElementId>) -> String {
        self.find(id).label().unwrap_or_default().to_owned()
    }

    /// The titles of the cards that are built, row by row.
    pub fn cards(&mut self) -> Vec<String> {
        self.update(|window, _| {
            window
                .find_all_by_role(Role::ListBoxOption)
                .iter()
                .filter_map(|card| card.label().map(ToOwned::to_owned))
                .collect()
        })
    }

    /// The title of the selected card.
    pub fn selected(&mut self) -> Option<String> {
        self.update(|window, _| {
            window
                .find_all_by_role(Role::ListBoxOption)
                .iter()
                .find(|card| card.selected() == Some(true))
                .and_then(|card| card.label().map(ToOwned::to_owned))
        })
    }

    /// The text of the message at the bottom.
    pub fn toast(&mut self) -> Option<String> {
        self.update(|window, _| window.try_find("toast"))
            .and_then(|toast| toast.label().map(ToOwned::to_owned))
    }

    pub fn query(&mut self) -> String {
        self.find("search").value().unwrap_or_default().to_owned()
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        let size = size(px(width), px(height));
        self.cx.simulate_window_resize(self.window, size);
        self.settle();
    }

    /// Ends the app like closing the window does.
    pub fn close(mut self) {
        let view = self.view.clone();
        self.update(|window, cx| {
            view.update(cx, |view, cx| view.shut_down(window, cx));
            window.remove_window();
        });
        self.cx.run_until_parked();
    }
}
