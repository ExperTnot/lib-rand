//! Background scans.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use serde::Serialize;

use crate::library::Library;
use crate::scan::{ScanOutcome, run_scan};
use crate::unix_now;

const STOP_WAIT: Duration = Duration::from_secs(10);

/// What a [`Scanner`] tells its owner, from the scan thread.
#[derive(Clone, Copy, Debug)]
pub enum ScanEvent<'a> {
    Progress(&'a str),
    /// No more scans are queued. Holds the last pass's result, `None` if it failed.
    Finished(Option<ScanOutcome>),
}

/// A snapshot of a [`Scanner`]. Counts are from the last finished scan.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ScanStatus {
    pub running: bool,
    pub message: String,
    /// Unix seconds.
    pub last_finished: Option<f64>,
    pub processed: Option<usize>,
    pub changed: Option<usize>,
    pub removed: Option<usize>,
    pub total: Option<u64>,
}

type OnEvent = dyn Fn(ScanEvent<'_>) + Send + Sync;
type Roots = dyn Fn() -> Vec<String> + Send + Sync;

struct Shared {
    library: Arc<Library>,
    roots: Box<Roots>,
    on_event: Box<OnEvent>,
    stop: AtomicBool,
    state: Mutex<State>,
    ended: Condvar,
}

#[derive(Default)]
struct State {
    /// A scan is running or about to.
    running: bool,
    again: bool,
    /// The scan thread has not returned yet.
    thread_alive: bool,
    message: String,
    last_outcome: Option<ScanOutcome>,
    last_finished: Option<f64>,
}

/// Runs one scan at a time on a background thread and reports progress.
pub struct Scanner {
    shared: Arc<Shared>,
}

impl fmt::Debug for Scanner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scanner")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

impl Scanner {
    /// `roots` is asked for the folders at the start of every scan.
    pub fn new(
        library: Arc<Library>,
        roots: impl Fn() -> Vec<String> + Send + Sync + 'static,
        on_event: impl Fn(ScanEvent<'_>) + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                library,
                roots: Box::new(roots),
                on_event: Box::new(on_event),
                stop: AtomicBool::new(false),
                state: Mutex::default(),
                ended: Condvar::new(),
            }),
        }
    }

    /// Starts a scan. If one is running, queues exactly one more after it and returns
    /// false.
    pub fn start(&self) -> bool {
        let mut state = self.shared.state.lock();
        if state.running {
            state.again = true;
            tracing::info!("scan requested while running; queued another pass");
            return false;
        }
        self.shared.stop.store(false, Ordering::Relaxed);
        state.again = false;
        let shared = Arc::clone(&self.shared);
        let spawned = thread::Builder::new()
            .name("scan".to_owned())
            .spawn(move || shared.run());
        match spawned {
            Ok(_) => {
                state.running = true;
                state.thread_alive = true;
                "Starting scan…".clone_into(&mut state.message);
            }
            Err(error) => {
                tracing::error!(%error, "could not start the scan thread");
                "Scan failed — see the log.".clone_into(&mut state.message);
            }
        }
        state.running
    }

    /// Asks a running scan to stop and waits for it, 10 seconds at most.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let mut state = self.shared.state.lock();
        self.shared
            .ended
            .wait_while_for(&mut state, |state| state.thread_alive, STOP_WAIT);
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.shared.state.lock().running
    }

    /// When the last scan finished, in Unix seconds.
    #[must_use]
    pub fn last_finished(&self) -> Option<f64> {
        self.shared.state.lock().last_finished
    }

    #[must_use]
    pub fn status(&self) -> ScanStatus {
        let state = self.shared.state.lock();
        let last = state.last_outcome;
        ScanStatus {
            running: state.running,
            message: state.message.clone(),
            last_finished: state.last_finished,
            processed: last.map(|outcome| outcome.processed),
            changed: last.map(|outcome| outcome.changed),
            removed: last.map(|outcome| outcome.removed),
            total: last.and_then(|outcome| outcome.total),
        }
    }
}

impl Drop for Scanner {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Shared {
    fn run(&self) {
        let mut outcome = self.scan_once();
        while self.next_pass() {
            outcome = self.scan_once();
        }
        if catch_unwind(AssertUnwindSafe(|| {
            (self.on_event)(ScanEvent::Finished(outcome))
        }))
        .is_err()
        {
            tracing::error!("scan listener panicked");
        }
        let mut state = self.state.lock();
        // A scan started from the listener has its own thread by now.
        state.thread_alive = state.running;
        self.ended.notify_all();
    }

    /// Whether another scan was queued; if not, the scanner counts as idle from here on.
    fn next_pass(&self) -> bool {
        let mut state = self.state.lock();
        state.last_finished = Some(unix_now());
        let again = state.again && !self.stop.load(Ordering::Relaxed);
        state.again = false;
        state.running = again;
        again
    }

    fn scan_once(&self) -> Option<ScanOutcome> {
        let progress = |text: &str| {
            text.clone_into(&mut self.state.lock().message);
            (self.on_event)(ScanEvent::Progress(text));
        };
        let should_stop = || self.stop.load(Ordering::Relaxed);
        let scan = || run_scan(&self.library, &(self.roots)(), &progress, &should_stop);
        let error = match catch_unwind(AssertUnwindSafe(scan)) {
            Ok(Ok(outcome)) => {
                self.state.lock().last_outcome = Some(outcome);
                return Some(outcome);
            }
            Ok(Err(error)) => format!("{error:?}"),
            Err(_) => "panicked".to_owned(),
        };
        tracing::error!(error, "scan failed");
        "Scan failed — see the log.".clone_into(&mut self.state.lock().message);
        None
    }
}
