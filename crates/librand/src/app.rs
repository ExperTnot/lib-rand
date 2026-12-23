//! The main window: it holds the state, and its parts are in the modules below.

mod cards;
mod empty;
mod feed_memory;
mod library;
mod menus;
mod rolls;
mod search;
mod settings;
mod toolbar;

use std::{fmt, sync::Arc, time::Duration};

use futures::future::select;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton,
    Render, SharedString, Subscription, Task, Window,
    base::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use librand_core::{Batch, MediaItem, Scanner, roll::valid_preset, unix_now};
use librand_shell::Player;

use crate::{
    actions::WINDOW,
    backend::{Backend, Counts},
    bounds,
    card::Details,
    deck::{Deck, DeckEvent},
    format::Roots,
    images::Images,
    jobs::Jobs,
    prefs::Prefs,
    theme::{self, TEXT, ThemeChoice, palette},
    toast::Toast,
};
use menus::OpenMenu;

pub const TITLE: &str = "lib·rand";
/// How long a running scan can hold back the end of the app.
const SCAN_PATIENCE: Duration = Duration::from_secs(2);

/// Which of the two views is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Grid,
    Feed,
}

impl View {
    fn key(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Feed => "feed",
        }
    }
}

pub struct MainWindow {
    prefs: Prefs,
    backend: Arc<Backend>,
    jobs: Jobs,

    /// The cards of the grid or the feed.
    deck: Entity<Deck>,
    images: Entity<Images>,
    search: Entity<InputState>,
    toast: Entity<Toast>,
    view: View,
    open_menu: Option<OpenMenu>,

    /// The rolls, oldest first, and the one that is shown.
    batches: Vec<Batch>,
    batch: usize,
    /// The items of that roll that are still in the library, shown in pages.
    items: Vec<MediaItem>,
    page: usize,
    /// Rows and columns of a page.
    preset: (u32, u32),

    /// `None` until the library was counted.
    counts: Option<Counts>,
    scanner: Arc<Scanner>,
    /// Progress of the running scan.
    scan: Option<SharedString>,
    detected: Vec<Player>,
    ffmpeg_missing: bool,

    /// The filters the shown feed was made for.
    feed_key: Option<String>,
    last_active: f64,

    tasks: Tasks,
    _subscriptions: Vec<Subscription>,
}

/// Work in progress; starting it again drops the previous run.
#[derive(Default)]
struct Tasks {
    debounce: Option<Task<()>>,
    count: Option<Task<()>>,
    show: Option<Task<()>>,
    roll: Option<Task<()>>,
    feed: Option<Task<()>>,
    save_feed: Option<Task<()>>,
    rescan: Option<Task<()>>,
    tools: Option<Task<()>>,
    players: Option<Task<()>>,
}

impl MainWindow {
    pub fn new(backend: Backend, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let backend = Arc::new(backend);
        let jobs = Jobs::new(cx.background_executor());
        let prefs = Prefs::new(Arc::clone(&backend.settings), jobs.clone());
        theme::apply(ThemeChoice::from_key(prefs.text("theme")), cx);
        let roots = Roots::new(&prefs.texts("paths"));
        let details = Details::from_key(prefs.text("card_details"));
        let images = cx.new(|cx| Images::new(Arc::clone(&backend.thumbs), cx));
        let deck = cx.new(|cx| Deck::new(&images, roots, details, cx));
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search titles and folders"));
        let batches = backend.batches();
        let view = if prefs.text("view") == View::Feed.key() {
            View::Feed
        } else {
            View::Grid
        };
        let subscriptions = vec![
            cx.subscribe_in(&deck, window, |this, _, event: &DeckEvent, window, cx| {
                this.on_deck(event, window, cx);
            }),
            cx.subscribe_in(
                &search,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.on_search_text(window, cx);
                    }
                },
            ),
            cx.observe_window_activation(window, Self::on_activation),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.theme_choice() == ThemeChoice::System {
                    theme::follow_window(window, cx);
                }
            }),
        ];
        let scanner = library::scanner(&backend, cx);
        let mut this = Self {
            backend,
            jobs,
            deck,
            images,
            search,
            toast: cx.new(|_| Toast::default()),
            view,
            open_menu: None,
            batch: batches.len().saturating_sub(1),
            batches,
            items: Vec::new(),
            page: 0,
            preset: valid_preset(prefs.get("grid_rows"), prefs.get("grid_cols")),
            counts: None,
            scanner,
            scan: None,
            detected: Vec::new(),
            ffmpeg_missing: false,
            feed_key: None,
            last_active: unix_now(),
            tasks: Tasks::default(),
            _subscriptions: subscriptions,
            prefs,
        };
        this.start(window, cx);
        this
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!(
            rolls = self.batches.len(),
            view = self.view.key(),
            "Main window ready"
        );
        self.recount(cx);
        match self.view {
            View::Grid => self.render_roll(cx),
            View::Feed => self.start_feed(feed_memory::Start::Boot, window, cx),
        }
        self.focus_view(window, cx);
        self.find_tools(cx);
        self.find_players(cx);
        self.schedule_rescans(cx);
        if self.prefs.flag("rescan_on_start") && !self.prefs.texts("paths").is_empty() {
            self.start_scan(cx);
        }
    }

    /// Runs `job` in the background after the ones before it, and hands its answer to
    /// `then`; `None` means there is nothing to do. Dropping the task forgets the answer.
    fn ask<R: Send + 'static>(
        &self,
        job: impl FnOnce(&Backend) -> Option<R> + Send + 'static,
        then: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Task<()> {
        let backend = Arc::clone(&self.backend);
        let answer = self.jobs.run(move || job(&backend));
        cx.spawn(async move |this, cx| {
            if let Some(answer) = answer.await.flatten() {
                // Fails only when the window is gone.
                let _ = this.update(cx, |this, cx| then(this, answer, cx));
            }
        })
    }

    /// Runs `job` in the background after the ones before it.
    fn post(&self, job: impl FnOnce(&Backend) + Send + 'static) {
        let backend = Arc::clone(&self.backend);
        self.jobs.post(move || job(&backend));
    }

    pub fn show_toast(&self, text: impl Into<SharedString>, ms: u64, cx: &mut Context<Self>) {
        self.toast.update(cx, |toast, cx| {
            toast.show(text, Duration::from_millis(ms), cx);
        });
    }

    /// The keyboard goes to the cards when nothing else wants it.
    fn focus_view(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.view_focus(cx);
        window.focus(&handle, cx);
    }

    fn view_focus(&self, cx: &App) -> FocusHandle {
        self.deck.read(cx).focus.clone()
    }

    fn on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Feed {
            return;
        }
        if !window.is_window_active() {
            self.save_feed(cx);
        } else if unix_now() - self.last_active > crate::feed_model::IDLE {
            tracing::info!("The feed was idle for hours: starting a fresh shuffle");
            self.start_feed(feed_memory::Start::Fresh, window, cx);
        }
    }

    /// Writes down what the next start needs, then ends the app. The window can be closed
    /// at once.
    pub fn shut_down(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.save_feed(cx);
        self.prefs
            .set("win_bounds", bounds::to_setting(window.window_bounds()));
        self.tasks = Tasks::default();
        let scanner = Arc::clone(&self.scanner);
        self.post(|backend| backend.thumbs.stop());
        let saved = self.jobs.run(|| ());
        let scanned = cx.background_spawn(async move { scanner.stop() });
        let patience = cx.background_executor().timer(SCAN_PATIENCE);
        (cx as &App)
            .spawn(async move |cx| {
                saved.await;
                select(scanned, patience).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
    }
}

/// The result, or a line in the log about what could not be done.
fn logged<T>(task: &str, result: Result<T, impl fmt::Display>) -> Option<T> {
    result
        .inspect_err(|error| tracing::error!(%error, "Could not {task}"))
        .ok()
}

impl Focusable for MainWindow {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view_focus(cx)
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let width = f32::from(window.viewport_size().width);
        let bars = toolbar::Bars::new(width, self);
        let toast_gap = if bars.bottom { 14.0 + 41.0 } else { 14.0 };
        let view = match self.empty_note(cx) {
            Some(note) => self.empty_view(note, cx).into_any_element(),
            None => self.deck.clone().into_any_element(),
        };
        let note_activity = cx.listener(|this, _: &gpui_kit::MouseDownEvent, _, _| {
            this.last_active = unix_now();
        });
        let root = div().id("main-window").key_context(WINDOW).size_full();
        self.on_actions(root, cx)
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .text_size(px(TEXT))
            .line_height(px(18.0))
            .capture_any_mouse_down(note_activity)
            .capture_key_down(cx.listener(|this, _, _, _| this.last_active = unix_now()))
            .on_scroll(cx.listener(|this, _, _, _| this.last_active = unix_now()))
            .on_mouse_down(MouseButton::Middle, |_, _, _| {})
            .child(self.menu_bar(cx))
            .child(self.top_bar(bars, window, cx))
            .children(self.scan_line(cx))
            .child(div().flex_1().min_h_0().w_full().child(view))
            .children(bars.bottom.then(|| self.bottom_bar(cx)))
            .child(
                div()
                    .absolute()
                    .left(px(14.0))
                    .right(px(14.0))
                    .bottom(px(toast_gap))
                    .flex()
                    .justify_center()
                    .child(self.toast.clone()),
            )
            .children(self.card_menu())
    }
}
