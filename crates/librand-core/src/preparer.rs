//! Optional background pass that makes every missing thumbnail.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use serde::Serialize;

use crate::library::{Kind, Library};
use crate::store::SettingsStore;
use crate::thumbs::{Priority, ThumbOutcome, Thumbnails};

const BATCH: usize = 200;
const PAUSE: Duration = Duration::from_secs(2);
const MIN_FREE: u64 = 2 << 30;

/// What a [`Preparer`] is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum PrepareState {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "working")]
    Working,
    #[serde(rename = "done")]
    Done,
    /// Paused: too little space left for the thumbnails.
    #[serde(rename = "disk full")]
    DiskFull,
    #[serde(rename = "error")]
    Error,
}

struct Shared {
    thumbs: Arc<Thumbnails>,
    library: Arc<Library>,
    settings: Arc<SettingsStore>,
    cache_dir: PathBuf,
    signals: Mutex<Signals>,
    changed: Condvar,
}

struct Signals {
    wake: bool,
    stop: bool,
    state: PrepareState,
}

/// Makes every missing thumbnail, one at a time and only while nothing else waits for
/// thumbnails. Runs while the setting `thumb_prepare` is on (off by default: on a big
/// library it takes long and keeps the disks busy).
pub struct Preparer {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Preparer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Preparer")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl Preparer {
    #[must_use]
    pub fn new(
        thumbs: Arc<Thumbnails>,
        library: Arc<Library>,
        settings: Arc<SettingsStore>,
        cache_dir: impl Into<PathBuf>,
    ) -> Self {
        let signals = Signals {
            wake: false,
            stop: false,
            state: PrepareState::Off,
        };
        Self {
            shared: Arc::new(Shared {
                thumbs,
                library,
                settings,
                cache_dir: cache_dir.into(),
                signals: Mutex::new(signals),
                changed: Condvar::new(),
            }),
        }
    }

    /// Starts the background thread and looks for missing thumbnails.
    pub fn start(&self) -> std::io::Result<()> {
        let shared = Arc::clone(&self.shared);
        thread::Builder::new()
            .name("thumb-prepare".to_owned())
            .spawn(move || shared.run())?;
        self.poke();
        Ok(())
    }

    /// Looks again, after a scan, a setting change or a cleared cache.
    pub fn poke(&self) {
        self.shared.signals.lock().wake = true;
        self.shared.changed.notify_all();
    }

    pub fn stop(&self) {
        self.shared.signals.lock().stop = true;
        self.shared.changed.notify_all();
    }

    #[must_use]
    pub fn state(&self) -> PrepareState {
        self.shared.signals.lock().state
    }
}

impl Drop for Preparer {
    fn drop(&mut self) {
        self.stop();
    }
}

type PassResult = Result<PrepareState, Box<dyn std::error::Error>>;

impl Shared {
    fn run(&self) {
        while self.wait_for_wake() {
            if !self.enabled() {
                self.set_state(PrepareState::Off);
                continue;
            }
            self.set_state(PrepareState::Working);
            let state = self.pass().unwrap_or_else(|error| {
                tracing::error!(error, "thumbnail preparation failed");
                PrepareState::Error
            });
            self.set_state(state);
        }
    }

    /// False when it is time to stop.
    fn wait_for_wake(&self) -> bool {
        let mut signals = self.signals.lock();
        self.changed
            .wait_while(&mut signals, |signals| !signals.wake && !signals.stop);
        signals.wake = false;
        !signals.stop
    }

    fn enabled(&self) -> bool {
        self.settings.flag("thumb_prepare")
    }

    fn set_state(&self, state: PrepareState) {
        self.signals.lock().state = state;
    }

    /// Waits until only background work is left. False when stopped, switched off or
    /// asked to start over.
    fn wait_for_turn(&self) -> bool {
        while self.thumbs.busy() {
            let mut signals = self.signals.lock();
            self.changed
                .wait_while_for(&mut signals, |signals| !signals.stop, PAUSE);
            if signals.stop {
                return false;
            }
        }
        let signals = self.signals.lock();
        !signals.stop && !signals.wake && self.enabled()
    }

    fn pass(&self) -> PassResult {
        let items = self.library.pool(&Kind::ALL)?;
        let mut made = 0;
        for batch in items.chunks(BATCH) {
            let shapes = self.thumbs.ratios_for(batch)?;
            for item in batch.iter().filter(|item| !shapes.contains_key(&item.id)) {
                if !self.wait_for_turn() {
                    return Ok(PrepareState::Working);
                }
                if fs4::available_space(&self.cache_dir)? < MIN_FREE {
                    tracing::warn!("thumbnail preparation paused: less than 2 GB free");
                    return Ok(PrepareState::DiskFull);
                }
                match self.thumbs.wait_for(item, Priority::Idle) {
                    ThumbOutcome::Ready(_) => made += 1,
                    ThumbOutcome::Failed => {}
                    ThumbOutcome::Cancelled => return Ok(PrepareState::Working),
                }
            }
        }
        tracing::info!(made, "thumbnail preparation done");
        Ok(PrepareState::Done)
    }
}
