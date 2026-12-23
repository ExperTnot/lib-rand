//! Background scans.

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
const FAILED: &str = "Scan failed — see the log.";

/// What a [`Scanner`] tells its owner, from the scan thread.
#[derive(Clone, Debug)]
pub enum ScanEvent<'a> {
    Progress(&'a str),
    /// No more scans are queued. Holds the last pass's result with the changes of all
    /// passes, `None` if it failed.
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
    status: ScanStatus,
    /// Another scan was asked for while one is running.
    again: bool,
}

/// Runs one scan at a time on a background thread and reports progress.
pub struct Scanner {
    shared: Arc<Shared>,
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
        if state.status.running {
            state.again = true;
            tracing::info!("scan requested while running; queued another pass");
            return false;
        }
        self.shared.stop.store(false, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        let spawned = thread::Builder::new()
            .name("scan".to_owned())
            .spawn(move || shared.run());
        state.status.running = spawned.is_ok();
        let message = match spawned {
            Ok(_) => "Starting scan…",
            Err(error) => {
                tracing::error!(%error, "could not start the scan thread");
                FAILED
            }
        };
        message.clone_into(&mut state.status.message);
        state.status.running
    }

    /// Asks a running scan to stop and waits for it, 10 seconds at most.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let mut state = self.shared.state.lock();
        self.shared
            .ended
            .wait_while_for(&mut state, |state| state.status.running, STOP_WAIT);
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.shared.state.lock().status.running
    }

    #[must_use]
    pub fn status(&self) -> ScanStatus {
        self.shared.state.lock().status.clone()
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
            let (changed, removed) = outcome
                .as_ref()
                .map_or((0, 0), |done| (done.changed, done.removed));
            outcome = self.scan_once().map(|last| ScanOutcome {
                changed: changed + last.changed,
                removed: removed + last.removed,
                ..last
            });
        }
        (self.on_event)(ScanEvent::Finished(outcome));
    }

    /// Whether another scan was queued; if not, the scanner counts as idle from here on.
    fn next_pass(&self) -> bool {
        let mut state = self.state.lock();
        state.status.last_finished = Some(unix_now());
        let again = std::mem::take(&mut state.again) && !self.stop.load(Ordering::Relaxed);
        state.status.running = again;
        self.ended.notify_all();
        again
    }

    fn scan_once(&self) -> Option<ScanOutcome> {
        let progress = |text: &str| {
            text.clone_into(&mut self.state.lock().status.message);
            (self.on_event)(ScanEvent::Progress(text));
        };
        let should_stop = || self.stop.load(Ordering::Relaxed);
        let scan = || run_scan(&self.library, &(self.roots)(), &progress, &should_stop);
        let error = match catch_unwind(AssertUnwindSafe(scan)) {
            Ok(Ok(outcome)) => {
                let status = &mut self.state.lock().status;
                status.processed = Some(outcome.processed);
                status.changed = Some(outcome.changed);
                status.removed = Some(outcome.removed);
                status.total = outcome.total;
                return Some(outcome);
            }
            Ok(Err(error)) => format!("{error:?}"),
            Err(_) => "panicked".to_owned(),
        };
        tracing::error!(error, "scan failed");
        FAILED.clone_into(&mut self.state.lock().status.message);
        None
    }
}
