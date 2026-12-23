//! What all requests share: settings, library index, roll history, scanner, thumbnails.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use librand_core::{
    History, Library, Preparer, ScanEvent, Scanner, SettingsStore, ThumbOptions, Thumbnails,
    unix_now,
};
use parking_lot::Mutex;
use tokio::sync::Semaphore;

use crate::auth::Signer;
use crate::config::Config;
use crate::feeds::Feeds;
use crate::paths::MediaRoot;

const CHECK_EVERY: Duration = Duration::from_secs(15);
/// The library's items and shuffles leave the memory when nobody asked for this long.
const KEEP_IDLE: Duration = Duration::from_secs(10 * 60);
/// Login attempts examined at the same time. A wrong one takes a second, so this is also
/// how many passwords can be tried per second.
const LOGIN_SLOTS: usize = 40;

pub struct App {
    pub signer: Signer,
    pub auth_required: bool,
    pub login_slots: Semaphore,
    pub root: MediaRoot,
    pub settings: Arc<SettingsStore>,
    pub library: Arc<Library>,
    pub history: Mutex<History>,
    pub thumbs: Arc<Thumbnails>,
    pub preparer: Arc<Preparer>,
    pub scanner: Scanner,
    pub feeds: Feeds,
    started: f64,
}

impl App {
    /// Opens the files in the config folder; [`App::start`] sets things in motion.
    pub fn open(config: &Config, thumbs: ThumbOptions) -> anyhow::Result<Self> {
        let folder = &config.config_dir;
        let settings = Arc::new(SettingsStore::open(folder.join("settings.json")));
        let library = Arc::new(Library::open(folder.join("library.db"))?);
        let thumbs = Arc::new(Thumbnails::new(
            config.cache_dir(),
            Arc::clone(&settings),
            thumbs,
        )?);
        let preparer = Preparer::new(
            Arc::clone(&thumbs),
            Arc::clone(&library),
            Arc::clone(&settings),
        );
        let preparer = preparer.context("could not start the thumbnail preparation")?;
        let preparer = Arc::new(preparer);
        let scanner = {
            let (settings, preparer) = (Arc::clone(&settings), Arc::clone(&preparer));
            Scanner::new(
                Arc::clone(&library),
                move || settings.texts("paths"),
                move |event| {
                    if matches!(event, ScanEvent::Finished(_)) {
                        preparer.poke();
                    }
                },
            )
        };
        let feeds = Feeds::new(Arc::clone(&library));
        Ok(Self {
            signer: Signer::new(&config.secret, &config.password)?,
            auth_required: !config.password.is_empty(),
            login_slots: Semaphore::new(LOGIN_SLOTS),
            root: MediaRoot::new(&config.media_root),
            settings,
            library,
            history: Mutex::new(History::open(folder.join("history.json"))),
            thumbs,
            preparer,
            scanner,
            feeds,
            started: unix_now(),
        })
    }

    /// The indexed folders.
    #[must_use]
    pub fn folders(&self) -> Vec<String> {
        self.settings.texts("paths")
    }

    pub fn start(&self) -> anyhow::Result<()> {
        let root = self.root.path();
        tracing::info!(root = %root.display(), exists = root.is_dir(), "media root");
        let (items, rolls) = (
            self.library.total_count()?,
            self.history.lock().batches().len(),
        );
        tracing::info!(items, rolls, "library");
        if self.settings.flag("rescan_on_start") && !self.folders().is_empty() {
            self.scanner.start();
        }
        self.preparer.poke();
        Ok(())
    }

    /// Starts a scan whenever the chosen interval has passed, and gives memory back while
    /// nobody uses the page. Never returns.
    pub async fn look_after(self: Arc<Self>) {
        loop {
            tokio::time::sleep(CHECK_EVERY).await;
            if self.library.forget_if_idle(KEEP_IDLE) {
                self.feeds.forget();
                // The allocator only hands freed memory back while it is being used.
                mimalloc::collect(true);
            }
            self.rescan_if_due(unix_now());
        }
    }

    /// Whether a scan was started.
    pub fn rescan_if_due(&self, now: f64) -> bool {
        let interval = self.settings.int_or("rescan_interval_sec", 0);
        if interval <= 0 || self.folders().is_empty() || self.scanner.running() {
            return false;
        }
        let last = self.scanner.status().last_finished.unwrap_or(self.started);
        if now - last < interval as f64 {
            return false;
        }
        tracing::info!(interval, "automatic rescan");
        self.scanner.start()
    }

    /// Ends background work. Requests that wait for a thumbnail are answered at once; a
    /// scan and thumbnails being made get until `deadline` to finish.
    pub fn stop(&self, deadline: Instant) {
        self.preparer.stop();
        self.thumbs.stop();
        self.scanner.stop();
        while Instant::now() < deadline && self.thumbs.queued() > 0 {
            thread::sleep(Duration::from_millis(50));
        }
    }
}
