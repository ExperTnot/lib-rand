//! Disk-cached JPEG thumbnails: a priority queue in front of ffmpeg.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rusqlite::{Connection, params};
use serde_json::json;

use crate::compat::round4;
use crate::lengths::{LengthStore, no_tool, read_length};
use crate::library::{Kind, MediaItem, forget_old_failures, open_database};
use crate::media::{
    Tool, Tools, cache_key, cover_art_bytes, extract_cover, extract_video_frame, jpeg_size,
    keep_part, part_beside, ratio_key,
};
use crate::store::{SettingsStore, atomic_write};
use crate::unix_now;

pub const THUMB_WORKERS: usize = 2;
/// How long a file without a thumbnail is left alone before another attempt.
pub const THUMB_RETRY: Duration = Duration::from_secs(600);
/// Most thumbnails queued ahead of the feed.
pub const AHEAD_MAX: usize = 90;

const DEFAULT_WIDTH: i64 = 512;
const FORGET_FAILURES: &str = "DELETE FROM ratios WHERE ar <= 0";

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
        forget_old_failures(&conn, FORGET_FAILURES)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// The shape for each of `keys`, as far as it is known.
    pub fn get_many(&self, keys: &[String]) -> Result<Vec<Option<f64>>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT ar FROM json_each(?) AS wanted
             LEFT JOIN ratios ON ratios.key = wanted.value ORDER BY wanted.key",
        )?;
        let shapes = stmt.query_map([json!(keys).to_string()], |row| row.get(0))?;
        Ok(shapes.collect::<rusqlite::Result<_>>()?)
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
        self.conn.lock().execute(FORGET_FAILURES, [])?;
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

/// Size of the thumbnail cache and length of the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// One thumbnail to be made.
#[derive(Clone)]
struct Task {
    /// The thumbnail's [`cache_key`].
    key: Arc<str>,
    item: MediaItem,
    dst: PathBuf,
    width: u32,
}

struct Job {
    task: Task,
    waiters: Vec<Waiter>,
    /// The number given to it as part of the feed's look-ahead.
    ahead: Option<u64>,
    running: bool,
}

impl Job {
    /// Place in the queue: that of the most urgent interest, the earliest of several.
    /// `None` when nobody is interested any more.
    fn place(&self) -> Option<(Priority, u64)> {
        let ahead = self.ahead.map(|number| (Priority::Ahead, number));
        let waiters = self
            .waiters
            .iter()
            .map(|waiter| (waiter.priority, waiter.id));
        waiters.chain(ahead).min()
    }
}

/// Jobs wait in no order: there are never more than a few hundred, and next to making a
/// thumbnail it takes no time to find the most urgent one.
#[derive(Default)]
struct Queue {
    jobs: HashMap<Arc<str>, Job>,
    /// When a thumbnail ([`cache_key`]) or a length ([`ratio_key`]) could not be had.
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

    /// Finds or creates the job for `task`.
    fn job(&mut self, task: Task) -> &mut Job {
        self.jobs.entry(Arc::clone(&task.key)).or_insert(Job {
            task,
            waiters: Vec::new(),
            ahead: None,
            running: false,
        })
    }

    /// Takes a request back, and its job when nobody else waits for it.
    fn withdraw(&mut self, key: &str, id: u64) -> Option<Waiter> {
        let job = self.jobs.get_mut(key)?;
        let at = job.waiters.iter().position(|waiter| waiter.id == id)?;
        let waiter = job.waiters.remove(at);
        if !job.running && job.place().is_none() {
            self.jobs.remove(key);
        }
        Some(waiter)
    }

    /// Marks the most urgent job as running.
    fn start_next(&mut self) -> Option<Task> {
        let waiting = self.jobs.values_mut().filter(|job| !job.running);
        let job = waiting.min_by_key(|job| job.place())?;
        job.running = true;
        Some(job.task.clone())
    }
}

struct Shared {
    dir: PathBuf,
    settings: Arc<SettingsStore>,
    ratios: RatioStore,
    lengths: LengthStore,
    options: ThumbOptions,
    ffmpeg: Tool,
    ffprobe: Tool,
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

/// Handle to one request. Dropping it changes nothing.
pub struct Ticket {
    shared: Weak<Shared>,
    key: Arc<str>,
    id: u64,
}

impl Ticket {
    /// Takes the request back. Its callback will not run, unless it is running already. A
    /// job that waits in the queue only for this request is dropped.
    pub fn cancel(self) {
        if let Some(shared) = self.shared.upgrade() {
            let waiter = shared.queue.lock().withdraw(&self.key, self.id);
            // Only now that the lock is released: it may own anything.
            drop(waiter);
        }
    }
}

impl Thumbnails {
    /// Opens the cache in `cache_dir` (`thumbs/`, `thumbs.db` and `lengths.db`) and starts
    /// the workers.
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
        let lengths = LengthStore::open(&cache_dir.join("lengths.db"))?;
        let workers = options.workers.max(1);
        let engine = Self {
            shared: Arc::new(Shared {
                dir,
                settings,
                ratios,
                lengths,
                options,
                ffmpeg: Tool::new("ffmpeg", "ffmpeg_path"),
                ffprobe: Tool::new("ffprobe", "ffprobe_path"),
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

    /// The folder of the thumbnails.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.shared.dir
    }

    /// The ffmpeg and ffprobe programs in use.
    #[must_use]
    pub fn tools(&self) -> Tools {
        self.shared.tools()
    }

    /// Like [`Thumbnails::tools`], but notices better ones that came later.
    #[must_use]
    pub fn find_tools(&self) -> Tools {
        let Shared {
            ffmpeg,
            ffprobe,
            settings,
            ..
        } = &*self.shared;
        (ffmpeg.find(settings), ffprobe.find(settings))
    }

    /// Where the item's thumbnail is or will be stored at the current width.
    #[must_use]
    pub fn path_for(&self, item: &MediaItem) -> PathBuf {
        self.shared.task(item).dst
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
        let task = self.shared.task(item);
        let key = Arc::clone(&task.key);
        let is_made = task.dst.is_file();
        let mut queue = self.shared.queue.lock();
        let answer = if is_made {
            Some(ThumbOutcome::Ready(task.dst.clone()))
        } else if queue.stopped {
            Some(ThumbOutcome::Cancelled)
        } else {
            queue.recently_failed(&key).then_some(ThumbOutcome::Failed)
        };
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
        queue.job(task).waiters.push(Waiter {
            id,
            priority,
            on_done: Box::new(on_done),
        });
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
        let items = items.iter().take(AHEAD_MAX);
        let next: Vec<Task> = items.map(|item| self.shared.task(item)).collect();
        let wanted: HashSet<Arc<str>> = next.iter().map(|task| Arc::clone(&task.key)).collect();
        let mut queue = self.shared.queue.lock();
        if queue.stopped {
            return;
        }
        queue.jobs.retain(|key, job| {
            job.ahead = job.ahead.filter(|_| wanted.contains(key));
            job.running || job.place().is_some()
        });
        for task in next {
            if !queue.recently_failed(&task.key) {
                let number = queue.next_number();
                queue.job(task).ahead.get_or_insert(number);
            }
        }
        drop(queue);
        self.shared.wake.notify_all();
    }

    /// The shape (width / height) of each item's thumbnail by item id: 0 when none can be
    /// made, absent when it is not made yet. Also reads the shapes of thumbnails that
    /// were made before shapes were recorded.
    pub fn ratios_for(&self, items: &[MediaItem]) -> Result<HashMap<i64, f64>> {
        let keys: Vec<String> = items
            .iter()
            .map(|item| ratio_key(&item.path, item.size, item.mtime))
            .collect();
        let known = self.shared.ratios.get_many(&keys)?;
        let mut shapes = HashMap::with_capacity(items.len());
        let mut learned = Vec::new();
        for ((item, ratio_key), known) in items.iter().zip(keys).zip(known) {
            let ratio = known.or_else(|| {
                let task = self.shared.task(item);
                if let Some(ratio) = jpeg_ratio(&task.dst) {
                    learned.push((ratio_key, ratio));
                    return Some(ratio);
                }
                let failed = self.shared.queue.lock().recently_failed(&task.key);
                failed.then_some(0.0)
            });
            if let Some(ratio) = ratio {
                shapes.insert(item.id, round4(ratio));
            }
        }
        self.shared.ratios.put_many(&learned)?;
        Ok(shapes)
    }

    /// How long the items play, in seconds by item id: 0 when a file does not tell, absent
    /// when it was not read yet.
    pub fn known_lengths(&self, items: &[MediaItem]) -> Result<HashMap<i64, f64>> {
        let keys: Vec<String> = items
            .iter()
            .map(|item| ratio_key(&item.path, item.size, item.mtime))
            .collect();
        let known = self.shared.lengths.get_many(&keys)?;
        let known = items.iter().zip(known);
        Ok(known
            .filter_map(|(item, length)| Some((item.id, length?)))
            .collect())
    }

    /// How long the item plays, in seconds. Reads the file when that is not known yet,
    /// which can take a while.
    #[must_use]
    pub fn length(&self, item: &MediaItem) -> Option<f64> {
        if self.shared.queue.lock().stopped {
            return None;
        }
        let length = self.shared.length(item);
        length
            .inspect_err(|error| tracing::debug!(path = &*item.path, %error, "no length"))
            .ok()?
    }

    /// True while anything more urgent than [`Priority::Idle`] is waiting or being made.
    #[must_use]
    pub fn busy(&self) -> bool {
        let queue = self.shared.queue.lock();
        // A job without a place is being made although nobody waits for it any more.
        let is_idle = |job: &Job| job.place().is_some_and(|(p, _)| p == Priority::Idle);
        !queue.jobs.values().all(is_idle)
    }

    /// How many thumbnails are waiting or being made.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.shared.queue.lock().jobs.len()
    }

    pub fn stats(&self) -> Result<ThumbStats> {
        let files = self.shared.cached_files()?;
        let size = |entry: &fs::DirEntry| entry.metadata().map_or(0, |meta| meta.len());
        Ok(ThumbStats {
            count: files.len() as u64,
            bytes: files.iter().map(size).sum(),
            queued: self.queued(),
        })
    }

    /// Deletes every cached thumbnail and forgets shapes and failures. Returns how many
    /// files were deleted.
    pub fn clear(&self) -> Result<u64> {
        let mut removed = 0;
        for entry in self.shared.cached_files()? {
            match fs::remove_file(entry.path()) {
                Ok(()) => removed += 1,
                Err(error) => tracing::debug!(?entry, %error, "could not delete"),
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
        self.shared.lengths.forget_failures()?;
        self.shared.ratios.forget_failures()
    }

    /// Cancels everything that is waiting. Thumbnails being made are finished.
    pub fn stop(&self) {
        let mut cancelled = Vec::new();
        {
            let mut queue = self.shared.queue.lock();
            queue.stopped = true;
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
    fn tools(&self) -> Tools {
        let settings = &self.settings;
        (self.ffmpeg.path(settings), self.ffprobe.path(settings))
    }

    /// See [`Thumbnails::length`]. An error says nothing about the file and is not final.
    fn length(&self, item: &MediaItem) -> io::Result<Option<f64>> {
        let key = ratio_key(&item.path, item.size, item.mtime);
        let known = self.lengths.get(&key).unwrap_or_else(|error| {
            tracing::warn!(?error, "could not look up a length");
            None
        });
        if let Some(seconds) = known {
            return Ok((seconds > 0.0).then_some(seconds));
        }
        check_source(item)?;
        if self.queue.lock().recently_failed(&key) {
            return Err(io::Error::other("failed a moment ago"));
        }
        let length = read_length(item, &self.tools()).inspect_err(|error| {
            // Not asked again at once: it may have taken long.
            if error.kind() != io::ErrorKind::NotFound {
                self.queue
                    .lock()
                    .failed
                    .insert(key.as_str().into(), Instant::now());
            }
        })?;
        if length.is_none() {
            check_source(item)?;
        }
        if let Err(error) = self.lengths.put(&key, length.unwrap_or(0.0)) {
            tracing::warn!(?error, "could not record a length");
        }
        Ok(length)
    }

    fn width(&self) -> u32 {
        let width = self
            .settings
            .int_or("thumb_width", DEFAULT_WIDTH)
            .clamp(256, 768);
        u32::try_from(width).unwrap_or(256)
    }

    /// The item's thumbnail at the current width.
    fn task(&self, item: &MediaItem) -> Task {
        let width = self.width();
        let key = cache_key(&item.path, item.size, item.mtime, width);
        Task {
            dst: self.dir.join(format!("{key}.jpg")),
            key: key.into(),
            item: item.clone(),
            width,
        }
    }

    fn cached_files(&self) -> Result<Vec<fs::DirEntry>> {
        let entries = fs::read_dir(&self.dir).and_then(Iterator::collect);
        let mut files: Vec<fs::DirEntry> = entries.map_err(|source| ThumbError::Folder {
            path: self.dir.clone(),
            source,
        })?;
        files.retain(|entry| entry.path().extension().is_some_and(|ext| ext == "jpg"));
        Ok(files)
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
            if let Some(task) = queue.start_next() {
                return Some(task);
            }
            self.wake.wait(&mut queue);
        }
        None
    }

    fn produce(&self, task: &Task) -> bool {
        let made = if task.dst.is_file() {
            Ok(true)
        } else {
            self.make(task)
        };
        let ratio = match &made {
            Ok(true) => jpeg_ratio(&task.dst),
            Ok(false) => Some(0.0),
            Err(error) => {
                tracing::debug!(path = &*task.item.path, %error, "no thumbnail for now");
                None
            }
        };
        if let Some(ratio) = ratio {
            let key = ratio_key(&task.item.path, task.item.size, task.item.mtime);
            if let Err(error) = self.ratios.put_many(&[(key, ratio)]) {
                tracing::warn!(?error, "could not record a thumbnail's shape");
            }
        }
        made.unwrap_or(false)
    }

    /// Whether the thumbnail was made. An error says nothing about the file.
    fn make(&self, task: &Task) -> io::Result<bool> {
        let started = Instant::now();
        let made = match &self.options.maker {
            Some(maker) => Ok(maker(&task.item, &task.dst, task.width)),
            None => self.make_from_source(task),
        };
        tracing::debug!(path = &*task.item.path, ?made, elapsed = ?started.elapsed(), "thumbnail");
        made
    }

    fn make_from_source(&self, task: &Task) -> io::Result<bool> {
        check_source(&task.item)?;
        let made = self.make_with_ffmpeg(task);
        if matches!(made, Ok(true))
            || (task.item.kind == Kind::Audio && write_cover_art(task))
            || self.make_with_last_resort(task)
        {
            return Ok(true);
        }
        // Its drive may have gone in the meantime.
        check_source(&task.item)?;
        made
    }

    fn make_with_ffmpeg(&self, task: &Task) -> io::Result<bool> {
        let Some(ffmpeg) = self.tools().0 else {
            // Covers can be read without it.
            return match task.item.kind {
                Kind::Video => Err(no_tool()),
                Kind::Audio => Ok(false),
            };
        };
        let (path, dst, width) = (&task.item.path, &task.dst, task.width);
        match task.item.kind {
            Kind::Video => extract_video_frame(&ffmpeg, self.length(&task.item), path, dst, width),
            Kind::Audio => extract_cover(&ffmpeg, path, dst, width),
        }
    }

    fn make_with_last_resort(&self, task: &Task) -> bool {
        let Some(maker) = &self.options.last_resort else {
            return false;
        };
        let dst = &task.dst;
        let made = part_beside(dst)
            .and_then(|part| Ok(maker(&task.item, &part, task.width) && keep_part(part, dst)?));
        made.unwrap_or_else(|error| {
            tracing::warn!(path = %dst.display(), %error, "could not store a thumbnail");
            false
        })
    }
}

/// Fails when the file cannot be reached.
fn check_source(item: &MediaItem) -> io::Result<()> {
    if Path::new(&*item.path).is_file() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the file is not there",
        ))
    }
}

fn write_cover_art(task: &Task) -> bool {
    let Some(data) = cover_art_bytes(Path::new(&*task.item.path)) else {
        return false;
    };
    match atomic_write(&task.dst, &data) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(path = %task.dst.display(), %error, "could not write a cover");
            false
        }
    }
}
