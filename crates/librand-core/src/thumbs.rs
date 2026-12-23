//! Disk-cached JPEG thumbnails: a priority queue in front of ffmpeg.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rusqlite::{Connection, params, params_from_iter};
use serde::Serialize;

use crate::compat::round4;
use crate::library::{Kind, MediaItem, open_database};
use crate::media::{
    PartFile, cache_key, cover_art_bytes, extract_cover, extract_video_frame, jpeg_size, ratio_key,
    resolve_tool,
};
use crate::store::{SettingsStore, atomic_write};
use crate::unix_now;

pub const THUMB_WORKERS: usize = 2;
/// How long a file without a thumbnail is left alone before another attempt.
pub const THUMB_RETRY: Duration = Duration::from_secs(600);
/// Most thumbnails queued ahead of the feed.
pub const AHEAD_MAX: usize = 90;

const DEFAULT_WIDTH: i64 = 512;
const QUERY_CHUNK: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum ThumbError {
    #[error("thumbnail cache folder {}", path.display())]
    Folder { path: PathBuf, source: io::Error },
    #[error("thumbnail database error")]
    Database(#[from] rusqlite::Error),
    #[error("could not start a thumbnail worker")]
    Worker(#[source] io::Error),
}

type Result<T> = std::result::Result<T, ThumbError>;

/// Each thumbnail's shape (width / height), kept next to the cache so the feed can size a
/// card before its image loads. Keyed by [`ratio_key`]; 0 means that no thumbnail could
/// be made.
#[derive(Debug)]
pub struct RatioStore {
    conn: Mutex<Connection>,
}

impl RatioStore {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = open_database(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ratios\
             (key TEXT PRIMARY KEY, ar REAL NOT NULL, at REAL NOT NULL)",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// The known shapes among `keys`.
    pub fn get_many(&self, keys: &[String]) -> Result<HashMap<String, f64>> {
        let conn = self.conn.lock();
        let mut known = HashMap::new();
        for chunk in keys.chunks(QUERY_CHUNK) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = conn.prepare(&format!(
                "SELECT key, ar FROM ratios WHERE key IN ({marks})"
            ))?;
            for row in stmt.query_map(params_from_iter(chunk), |r| Ok((r.get(0)?, r.get(1)?)))? {
                let (key, ratio) = row?;
                known.insert(key, ratio);
            }
        }
        Ok(known)
    }

    pub fn put_many(&self, shapes: &[(String, f64)]) -> Result<()> {
        if shapes.is_empty() {
            return Ok(());
        }
        let now = unix_now();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (key, ratio) in shapes {
            tx.execute(
                "INSERT OR REPLACE INTO ratios VALUES (?, ?, ?)",
                params![key, ratio, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets which files gave no thumbnail.
    pub fn forget_failures(&self) -> Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM ratios WHERE ar <= 0", [])?;
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        self.conn.lock().execute("DELETE FROM ratios", [])?;
        Ok(())
    }
}

/// Order in which thumbnails are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    /// Wanted on a screen.
    Now,
    /// What the feed will show next.
    Ahead,
    /// Background preparation.
    Idle,
}

/// The answer to a thumbnail request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThumbOutcome {
    /// The JPEG file.
    Ready(PathBuf),
    /// No thumbnail can be made for this file.
    Failed,
    /// The engine was stopped first.
    Cancelled,
}

/// Makes the thumbnail of an item: writes a JPEG at most the given number of pixels wide
/// to the path and returns whether that worked. Runs on a worker thread.
pub type ThumbMaker = dyn Fn(&MediaItem, &Path, u32) -> bool + Send + Sync;

/// How a [`Thumbnails`] engine works.
#[derive(Clone)]
pub struct ThumbOptions {
    /// Number of thumbnails made at the same time.
    pub workers: usize,
    /// Tried when ffmpeg and embedded cover art gave nothing, for every kind of file.
    pub last_resort: Option<Arc<ThumbMaker>>,
    /// Replaces ffmpeg, cover art and `last_resort` altogether (for tests).
    pub maker: Option<Arc<ThumbMaker>>,
}

impl Default for ThumbOptions {
    fn default() -> Self {
        Self {
            workers: THUMB_WORKERS,
            last_resort: None,
            maker: None,
        }
    }
}

impl fmt::Debug for ThumbOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThumbOptions")
            .field("workers", &self.workers)
            .field("last_resort", &self.last_resort.is_some())
            .field("maker", &self.maker.is_some())
            .finish()
    }
}

/// Size of the thumbnail cache and length of the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ThumbStats {
    pub count: u64,
    pub bytes: u64,
    /// Thumbnails waiting or being made.
    pub queued: usize,
}

type Callback = Box<dyn FnOnce(ThumbOutcome) + Send>;

struct Waiter {
    id: u64,
    priority: Priority,
    on_done: Callback,
}

struct Job {
    item: MediaItem,
    dst: PathBuf,
    width: u32,
    waiters: Vec<Waiter>,
    /// Part of the feed's look-ahead.
    ahead: bool,
    running: bool,
    /// Place in the queue; heap entries with another number are outdated.
    priority: Priority,
    seq: u64,
}

impl Job {
    /// The most urgent interest left in this job.
    fn wanted(&self) -> Option<Priority> {
        let ahead = self.ahead.then_some(Priority::Ahead);
        self.waiters
            .iter()
            .map(|waiter| waiter.priority)
            .chain(ahead)
            .min()
    }
}

#[derive(Default)]
struct Queue {
    jobs: HashMap<Arc<str>, Job>,
    order: BinaryHeap<Reverse<(Priority, u64, Arc<str>)>>,
    failed: HashMap<Arc<str>, Instant>,
    last_number: u64,
    stopped: bool,
}

impl Queue {
    fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    fn recently_failed(&mut self, key: &str) -> bool {
        match self.failed.get(key) {
            Some(at) if at.elapsed() < THUMB_RETRY => true,
            Some(_) => {
                self.failed.remove(key);
                false
            }
            None => false,
        }
    }

    /// Finds or creates the job for `key`.
    fn job(&mut self, key: &Arc<str>, item: &MediaItem, dst: &Path, width: u32) -> &mut Job {
        self.jobs.entry(Arc::clone(key)).or_insert_with(|| Job {
            item: item.clone(),
            dst: dst.to_owned(),
            width,
            waiters: Vec::new(),
            ahead: false,
            running: false,
            priority: Priority::Idle,
            seq: 0,
        })
    }

    /// Puts a waiting job where its remaining interest belongs, or drops it when nobody
    /// wants it any more.
    fn settle(&mut self, key: &Arc<str>) {
        let seq = self.next_number();
        let Some(job) = self.jobs.get_mut(key).filter(|job| !job.running) else {
            return;
        };
        let Some(priority) = job.wanted() else {
            self.jobs.remove(key);
            return;
        };
        if job.seq == 0 || priority != job.priority {
            job.priority = priority;
            job.seq = seq;
            self.order.push(Reverse((priority, seq, Arc::clone(key))));
        }
    }
}

struct Task {
    key: Arc<str>,
    item: MediaItem,
    dst: PathBuf,
    width: u32,
}

struct Shared {
    dir: PathBuf,
    settings: Arc<SettingsStore>,
    ratios: RatioStore,
    options: ThumbOptions,
    queue: Mutex<Queue>,
    wake: Condvar,
}

/// Makes and caches thumbnails: a video frame, or the cover art of an audio file.
///
/// There is one queue and at most one job per file, however many requests wait for it.
/// Jobs run by [`Priority`]; a more urgent request for a queued file moves it up.
/// Dropping the engine stops it.
pub struct Thumbnails {
    shared: Arc<Shared>,
}

impl fmt::Debug for Thumbnails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Thumbnails")
            .field("dir", &self.shared.dir)
            .field("options", &self.shared.options)
            .finish_non_exhaustive()
    }
}

/// Handle to one request. Dropping it changes nothing.
#[derive(Debug)]
pub struct Ticket {
    shared: Weak<Shared>,
    key: Arc<str>,
    id: u64,
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shared")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl Ticket {
    /// Takes the request back. Its callback will not run, unless it is running already. A
    /// job that waits in the queue only for this request is dropped.
    pub fn cancel(self) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        // Dropped after the lock is released: it may own anything.
        let mut _taken = None;
        let mut queue = shared.queue.lock();
        let Some(job) = queue.jobs.get_mut(&self.key) else {
            return;
        };
        let Some(at) = job.waiters.iter().position(|waiter| waiter.id == self.id) else {
            return;
        };
        _taken = Some(job.waiters.remove(at));
        queue.settle(&self.key);
        drop(queue);
    }
}

impl Thumbnails {
    /// Opens the cache in `cache_dir` (`thumbs/` and `thumbs.db`) and starts the workers.
    /// The settings `thumb_width`, `ffmpeg_path` and `ffprobe_path` are read per job.
    pub fn new(
        cache_dir: impl AsRef<Path>,
        settings: Arc<SettingsStore>,
        options: ThumbOptions,
    ) -> Result<Self> {
        let cache_dir = cache_dir.as_ref();
        let dir = cache_dir.join("thumbs");
        fs::create_dir_all(&dir).map_err(|source| ThumbError::Folder {
            path: dir.clone(),
            source,
        })?;
        let ratios = RatioStore::open(&cache_dir.join("thumbs.db"))?;
        let workers = options.workers.max(1);
        let engine = Self {
            shared: Arc::new(Shared {
                dir,
                settings,
                ratios,
                options,
                queue: Mutex::default(),
                wake: Condvar::new(),
            }),
        };
        for _ in 0..workers {
            let shared = Arc::clone(&engine.shared);
            thread::Builder::new()
                .name("thumbs".to_owned())
                .spawn(move || shared.work())
                .map_err(ThumbError::Worker)?;
        }
        Ok(engine)
    }

    /// The ffmpeg and ffprobe programs in use.
    #[must_use]
    pub fn tools(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        self.shared.tools()
    }

    /// Width of new thumbnails in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.shared.width()
    }

    /// Where the item's thumbnail is or will be stored at the current width.
    #[must_use]
    pub fn path_for(&self, item: &MediaItem) -> PathBuf {
        self.shared.place(item, self.width()).1
    }

    /// Asks for the item's thumbnail at the current width.
    ///
    /// `on_done` runs once, on a worker thread; or right here, before this returns, when
    /// the answer is already known (cached, failed recently, or stopped).
    pub fn request(
        &self,
        item: &MediaItem,
        priority: Priority,
        on_done: impl FnOnce(ThumbOutcome) + Send + 'static,
    ) -> Ticket {
        let width = self.width();
        let (key, dst) = self.shared.place(item, width);
        let mut answer = dst.is_file().then(|| ThumbOutcome::Ready(dst.clone()));
        let mut queue = self.shared.queue.lock();
        if answer.is_none() && queue.stopped {
            answer = Some(ThumbOutcome::Cancelled);
        }
        if answer.is_none() && queue.recently_failed(&key) {
            answer = Some(ThumbOutcome::Failed);
        }
        if let Some(answer) = answer {
            drop(queue);
            on_done(answer);
            return Ticket {
                shared: Weak::new(),
                key,
                id: 0,
            };
        }
        let id = queue.next_number();
        let waiter = Waiter {
            id,
            priority,
            on_done: Box::new(on_done),
        };
        queue.job(&key, item, &dst, width).waiters.push(waiter);
        queue.settle(&key);
        drop(queue);
        self.shared.wake.notify_one();
        Ticket {
            shared: Arc::downgrade(&self.shared),
            key,
            id,
        }
    }

    /// Like [`Thumbnails::request`], but waits for the answer.
    #[must_use]
    pub fn wait_for(&self, item: &MediaItem, priority: Priority) -> ThumbOutcome {
        let (sender, receiver) = mpsc::channel();
        self.request(item, priority, move |outcome| {
            // The receiver outlives the request.
            let _ = sender.send(outcome);
        });
        receiver.recv().unwrap_or(ThumbOutcome::Cancelled)
    }

    /// Queues what the feed shows next, replacing the previous look-ahead. `items` are
    /// ones without a thumbnail yet; at most [`AHEAD_MAX`] are taken.
    pub fn prefetch(&self, items: &[MediaItem]) {
        let width = self.width();
        let next: Vec<_> = items
            .iter()
            .take(AHEAD_MAX)
            .map(|item| (item, self.shared.place(item, width)))
            .collect();
        let wanted: HashSet<&Arc<str>> = next.iter().map(|(_, (key, _))| key).collect();
        let mut queue = self.shared.queue.lock();
        if queue.stopped {
            return;
        }
        let mut dropped = Vec::new();
        for (key, job) in &mut queue.jobs {
            if job.ahead && !wanted.contains(key) {
                job.ahead = false;
                dropped.push(Arc::clone(key));
            }
        }
        for key in &dropped {
            queue.settle(key);
        }
        for (item, (key, dst)) in &next {
            if !queue.recently_failed(key) {
                queue.job(key, item, dst, width).ahead = true;
                queue.settle(key);
            }
        }
        drop(queue);
        self.shared.wake.notify_all();
    }

    /// The shape (width / height) of each item's thumbnail by item id: 0 when none can be
    /// made, absent when it is not made yet. Also reads the shapes of thumbnails that
    /// were made before shapes were recorded.
    pub fn ratios_for(&self, items: &[MediaItem]) -> Result<HashMap<i64, f64>> {
        let width = self.width();
        let keys: Vec<String> = items
            .iter()
            .map(|item| ratio_key(&item.path, item.size, item.mtime))
            .collect();
        let known = self.shared.ratios.get_many(&keys)?;
        let mut shapes = HashMap::with_capacity(items.len());
        let mut learned = Vec::new();
        for (item, ratio_key) in items.iter().zip(keys) {
            let ratio = known.get(&ratio_key).copied().or_else(|| {
                let (key, dst) = self.shared.place(item, width);
                if let Some(ratio) = jpeg_ratio(&dst) {
                    learned.push((ratio_key, ratio));
                    return Some(ratio);
                }
                self.shared
                    .queue
                    .lock()
                    .recently_failed(&key)
                    .then_some(0.0)
            });
            if let Some(ratio) = ratio {
                shapes.insert(item.id, round4(ratio));
            }
        }
        self.shared.ratios.put_many(&learned)?;
        Ok(shapes)
    }

    /// True while anything more urgent than [`Priority::Idle`] is waiting or being made.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.shared
            .queue
            .lock()
            .jobs
            .values()
            .any(|job| job.priority < Priority::Idle)
    }

    pub fn stats(&self) -> Result<ThumbStats> {
        let mut stats = ThumbStats {
            count: 0,
            bytes: 0,
            queued: 0,
        };
        for (_, entry) in self.shared.cached_files()? {
            stats.count += 1;
            stats.bytes += entry.metadata().map_or(0, |meta| meta.len());
        }
        stats.queued = self.shared.queue.lock().jobs.len();
        Ok(stats)
    }

    /// Deletes every cached thumbnail and forgets shapes and failures. Returns how many
    /// files were deleted.
    pub fn clear(&self) -> Result<u64> {
        let mut removed = 0;
        for (path, _) in self.shared.cached_files()? {
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(error) => {
                    tracing::debug!(path = %path.display(), %error, "could not delete");
                }
            }
        }
        self.shared.queue.lock().failed.clear();
        self.shared.ratios.clear()?;
        tracing::info!(removed, "thumbnail cache cleared");
        Ok(removed)
    }

    /// Gives files without a thumbnail another chance, after the tools changed.
    pub fn clear_failures(&self) -> Result<()> {
        self.shared.queue.lock().failed.clear();
        self.shared.ratios.forget_failures()
    }

    /// Cancels everything that is waiting. Thumbnails being made are finished.
    pub fn stop(&self) {
        let mut cancelled = Vec::new();
        {
            let mut queue = self.shared.queue.lock();
            queue.stopped = true;
            queue.order.clear();
            queue.jobs.retain(|_, job| {
                if !job.running {
                    cancelled.append(&mut job.waiters);
                }
                job.running
            });
        }
        self.shared.wake.notify_all();
        answer(cancelled, &ThumbOutcome::Cancelled);
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        self.stop();
    }
}

fn jpeg_ratio(path: &Path) -> Option<f64> {
    jpeg_size(path).map(|(width, height)| f64::from(width) / f64::from(height))
}

fn answer(waiters: Vec<Waiter>, outcome: &ThumbOutcome) {
    for waiter in waiters {
        let outcome = outcome.clone();
        if catch_unwind(AssertUnwindSafe(|| (waiter.on_done)(outcome))).is_err() {
            tracing::error!("a thumbnail callback panicked");
        }
    }
}

impl Shared {
    fn tools(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        (
            resolve_tool(&self.settings.text_or("ffmpeg_path", ""), "ffmpeg"),
            resolve_tool(&self.settings.text_or("ffprobe_path", ""), "ffprobe"),
        )
    }

    fn width(&self) -> u32 {
        let width = self
            .settings
            .int_or("thumb_width", DEFAULT_WIDTH)
            .clamp(256, 768);
        u32::try_from(width).unwrap_or(256)
    }

    fn place(&self, item: &MediaItem, width: u32) -> (Arc<str>, PathBuf) {
        let key = cache_key(&item.path, item.size, item.mtime, width);
        let dst = self.dir.join(format!("{key}.jpg"));
        (key.into(), dst)
    }

    fn cached_files(&self) -> Result<Vec<(PathBuf, fs::DirEntry)>> {
        let list = || -> io::Result<Vec<_>> {
            let mut files = Vec::new();
            for entry in fs::read_dir(&self.dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "jpg") {
                    files.push((path, entry));
                }
            }
            Ok(files)
        };
        list().map_err(|source| ThumbError::Folder {
            path: self.dir.clone(),
            source,
        })
    }

    fn work(&self) {
        while let Some(task) = self.next_task() {
            let made =
                catch_unwind(AssertUnwindSafe(|| self.produce(&task))).unwrap_or_else(|_| {
                    tracing::error!(path = &*task.item.path, "thumbnail job panicked");
                    false
                });
            let waiters = {
                let mut queue = self.queue.lock();
                if !made {
                    queue.failed.insert(Arc::clone(&task.key), Instant::now());
                }
                queue
                    .jobs
                    .remove(&task.key)
                    .map(|job| job.waiters)
                    .unwrap_or_default()
            };
            let outcome = if made {
                ThumbOutcome::Ready(task.dst)
            } else {
                ThumbOutcome::Failed
            };
            answer(waiters, &outcome);
        }
    }

    /// Waits for the most urgent job; `None` once stopped.
    fn next_task(&self) -> Option<Task> {
        let mut queue = self.queue.lock();
        while !queue.stopped {
            while let Some(Reverse((_, seq, key))) = queue.order.pop() {
                let Some(job) = queue.jobs.get_mut(&key) else {
                    continue;
                };
                if job.running || job.seq != seq {
                    continue;
                }
                job.running = true;
                let (item, dst, width) = (job.item.clone(), job.dst.clone(), job.width);
                return Some(Task {
                    key,
                    item,
                    dst,
                    width,
                });
            }
            self.wake.wait(&mut queue);
        }
        None
    }

    fn produce(&self, task: &Task) -> bool {
        let made = task.dst.is_file() || self.make(&task.item, &task.dst, task.width);
        let ratio = if made {
            jpeg_ratio(&task.dst)
        } else {
            Some(0.0)
        };
        if let Some(ratio) = ratio {
            let key = ratio_key(&task.item.path, task.item.size, task.item.mtime);
            if let Err(error) = self.ratios.put_many(&[(key, ratio)]) {
                tracing::warn!(?error, "could not record a thumbnail's shape");
            }
        }
        made
    }

    fn make(&self, item: &MediaItem, dst: &Path, width: u32) -> bool {
        let started = Instant::now();
        let made = match &self.options.maker {
            Some(maker) => maker(item, dst, width),
            None => {
                self.make_with_ffmpeg(item, dst, width)
                    || (item.kind == Kind::Audio && write_cover_art(item, dst))
                    || self.make_with_last_resort(item, dst, width)
            }
        };
        tracing::debug!(path = &*item.path, made, elapsed = ?started.elapsed(), "thumbnail");
        made
    }

    fn make_with_ffmpeg(&self, item: &MediaItem, dst: &Path, width: u32) -> bool {
        let (ffmpeg, ffprobe) = self.tools();
        let Some(ffmpeg) = ffmpeg else { return false };
        match item.kind {
            Kind::Video => extract_video_frame(&ffmpeg, ffprobe.as_deref(), &item.path, dst, width),
            Kind::Audio => extract_cover(&ffmpeg, &item.path, dst, width),
        }
    }

    fn make_with_last_resort(&self, item: &MediaItem, dst: &Path, width: u32) -> bool {
        let Some(maker) = &self.options.last_resort else {
            return false;
        };
        let part = PartFile::beside(dst);
        maker(item, part.path(), width)
            && part.keep(dst).unwrap_or_else(|error| {
                tracing::warn!(path = %dst.display(), %error, "could not store a thumbnail");
                false
            })
    }
}

fn write_cover_art(item: &MediaItem, dst: &Path) -> bool {
    let Some(data) = cover_art_bytes(Path::new(&*item.path)) else {
        return false;
    };
    match atomic_write(dst, &data) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(path = %dst.display(), %error, "could not write a cover");
            false
        }
    }
}
