//! Optional background pass that makes every missing thumbnail.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;

use crate::library::Library;
use crate::store::SettingsStore;
use crate::thumbs::{Priority, ThumbOutcome, Thumbnails};

const BATCH: usize = 200;
const PAUSE: Duration = Duration::from_secs(2);
const MIN_FREE: u64 = 2 << 30;

/// What a [`Preparer`] is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PrepareState {
    Off,
    Working,
    Done,
    /// Paused: too little space left for the thumbnails.
    #[serde(rename = "disk full")]
    DiskFull,
    Error,
}

/// Makes every missing thumbnail, one at a time and only while nothing else waits for
/// thumbnails. Runs while the setting `thumb_prepare` is on (off by default: on a big
/// library it takes long and keeps the disks busy).
pub struct Preparer {
    /// Each message asks for another look; without a sender the thread ends.
    wake: Mutex<Option<Sender<()>>>,
    state: Arc<Mutex<PrepareState>>,
}

struct Worker {
    thumbs: Arc<Thumbnails>,
    library: Arc<Library>,
    settings: Arc<SettingsStore>,
    wake: Receiver<()>,
    state: Arc<Mutex<PrepareState>>,
}

impl Preparer {
    /// Starts the background thread, which waits for the first [`Preparer::poke`].
    pub fn new(
        thumbs: Arc<Thumbnails>,
        library: Arc<Library>,
        settings: Arc<SettingsStore>,
    ) -> io::Result<Self> {
        let (sender, wake) = mpsc::channel();
        let state = Arc::new(Mutex::new(PrepareState::Off));
        let worker = Worker {
            thumbs,
            library,
            settings,
            wake,
            state: Arc::clone(&state),
        };
        thread::Builder::new()
            .name("thumb-prepare".to_owned())
            .spawn(move || worker.run())?;
        Ok(Self {
            wake: Mutex::new(Some(sender)),
            state,
        })
    }

    /// Looks for missing thumbnails: at the start, and after a scan, a setting change or a
    /// cleared cache.
    pub fn poke(&self) {
        if let Some(wake) = &*self.wake.lock() {
            // Fails only when the thread is gone.
            let _ = wake.send(());
        }
    }

    pub fn stop(&self) {
        *self.wake.lock() = None;
    }

    #[must_use]
    pub fn state(&self) -> PrepareState {
        *self.state.lock()
    }
}

/// `None` when the pass was broken off: asked to start over, switched off or stopped.
type PassResult = Result<Option<PrepareState>, Box<dyn std::error::Error>>;

impl Worker {
    fn run(&self) {
        let mut stopped = self.wake.recv().is_err();
        while !stopped {
            let state = self.pass().unwrap_or_else(|error| {
                tracing::error!(error, "thumbnail preparation failed");
                Some(PrepareState::Error)
            });
            stopped = match state {
                Some(state) => {
                    *self.state.lock() = state;
                    self.wake.recv().is_err()
                }
                None => self.wake.try_recv() == Err(TryRecvError::Disconnected),
            };
        }
    }

    fn enabled(&self) -> bool {
        self.settings.flag("thumb_prepare")
    }

    /// Waits until only background work is left. False when the pass is to be broken off.
    fn wait_for_turn(&self) -> bool {
        while self.thumbs.busy() {
            if self.wake.recv_timeout(PAUSE) != Err(RecvTimeoutError::Timeout) {
                return false;
            }
        }
        self.wake.try_recv() == Err(TryRecvError::Empty) && self.enabled()
    }

    fn pass(&self) -> PassResult {
        if !self.enabled() {
            return Ok(Some(PrepareState::Off));
        }
        *self.state.lock() = PrepareState::Working;
        let items = self.library.items()?;
        let mut made = 0;
        for batch in items.chunks(BATCH) {
            let shapes = self.thumbs.ratios_for(batch)?;
            for item in batch.iter().filter(|item| !shapes.contains_key(&item.id)) {
                if !self.wait_for_turn() {
                    return Ok(None);
                }
                if fs4::available_space(self.thumbs.dir())? < MIN_FREE {
                    tracing::warn!("thumbnail preparation paused: less than 2 GB free");
                    return Ok(Some(PrepareState::DiskFull));
                }
                match self.thumbs.wait_for(item, Priority::Idle) {
                    ThumbOutcome::Ready(_) => made += 1,
                    ThumbOutcome::Failed => {}
                    ThumbOutcome::Cancelled => return Ok(None),
                }
            }
        }
        tracing::info!(made, "thumbnail preparation done");
        Ok(Some(PrepareState::Done))
    }
}
