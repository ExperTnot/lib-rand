"""Server-side state: settings, library index, roll history, scanner and thumbnails."""

import asyncio
import concurrent.futures
import heapq
import itertools
import logging
import os
import shutil
import sqlite3
import threading
import time
from concurrent.futures import Future
from pathlib import Path

from ..core import media
from ..core.scan import run_scan
from ..core.store import History, SettingsStore, atomic_write_bytes
from ..database import Library

logger = logging.getLogger(__name__)

THUMB_WORKERS = 2
THUMB_RETRY_S = 600
PRIO_NOW, PRIO_AHEAD, PRIO_IDLE = 0, 1, 2
AHEAD_MAX = 90                 # thumbnails queued ahead of the feed
PREPARE_BATCH = 200
PREPARE_PAUSE_S = 2.0
PREPARE_MIN_FREE = 2 * 1024 ** 3
RESCAN_CHECK_S = 15


class PathError(ValueError):
    pass


class MediaRoot:
    """Maps between absolute paths on disk and '/'-separated paths relative to the root."""

    def __init__(self, root):
        self.root = Path(os.path.realpath(root))

    def resolve(self, rel):
        rel = (rel or "").replace("\\", "/").strip("/")
        if "\x00" in rel:
            raise PathError("Invalid path")
        try:
            target = Path(os.path.realpath(self.root / rel)) if rel else self.root
        except (OSError, ValueError):
            raise PathError("Invalid path") from None
        if target != self.root and self.root not in target.parents:
            raise PathError("Path is outside the media folder")
        return target

    def relative(self, absolute):
        path = Path(absolute)
        try:
            rel = path.relative_to(self.root)
        except ValueError:
            return str(path)
        text = rel.as_posix()
        return "" if text == "." else text

    def contains(self, absolute):
        target = Path(os.path.realpath(absolute))
        return target == self.root or self.root in target.parents


class Scanner:
    """Runs one scan at a time on a background thread and reports progress."""

    def __init__(self, library, roots_getter, on_finished=None):
        self._library = library
        self._roots_getter = roots_getter
        self._on_finished = on_finished
        self._lock = threading.Lock()
        self._thread = None
        self._stop = False
        self._again = False
        self.message = ""
        self.last_result = None
        self.last_finished = 0.0

    @property
    def running(self):
        thread = self._thread
        return thread is not None and thread.is_alive()

    def start(self):
        """Start a scan; if one is running, queue exactly one more after it."""
        with self._lock:
            if self.running:
                self._again = True
                logger.info("Scan requested while running; queued another pass")
                return False
            self._stop = False
            self._again = False
            self.message = "Starting scan…"
            self._thread = threading.Thread(target=self._run, name="scan", daemon=True)
            self._thread.start()
            return True

    def stop(self):
        self._stop = True
        thread = self._thread
        if thread is not None:
            thread.join(timeout=10)

    def _progress(self, text):
        self.message = text

    def _run(self):
        while True:
            roots = self._roots_getter()
            try:
                self.last_result = run_scan(
                    self._library, roots, progress=self._progress,
                    should_stop=lambda: self._stop,
                )
            except Exception:
                logger.exception("Scan crashed")
                self.message = "Scan failed — see the container log."
            self.last_finished = time.time()
            with self._lock:
                if self._again and not self._stop:
                    self._again = False
                    continue
                self._thread = None
            if self._on_finished is not None:
                self._on_finished()
            return

    def status(self):
        processed = changed = removed = total = None
        if self.last_result:
            processed, changed, removed, total = self.last_result
        return {
            "running": self.running,
            "message": self.message,
            "last_finished": self.last_finished or None,
            "processed": processed,
            "changed": changed,
            "removed": removed,
            "total": total,
        }


class RatioStore:
    """Each thumbnail's shape (width / height), kept next to the cache so the feed can
    size a card before its image loads. Keyed by media.ratio_key (no width: the shape
    does not depend on it). 0 means "no thumbnail could be made"."""

    def __init__(self, path):
        self._path = str(path)
        self._lock = threading.Lock()
        self._conn = None

    def _db(self):
        if self._conn is None:
            conn = sqlite3.connect(self._path, timeout=30.0, check_same_thread=False)
            conn.execute("PRAGMA journal_mode=WAL")
            conn.execute("PRAGMA synchronous=NORMAL")
            conn.execute("CREATE TABLE IF NOT EXISTS ratios"
                         "(key TEXT PRIMARY KEY, ar REAL NOT NULL, at REAL NOT NULL)")
            self._conn = conn
        return self._conn

    def get_many(self, keys):
        keys = list(set(keys))
        out = {}
        with self._lock:
            db = self._db()
            for i in range(0, len(keys), 500):
                chunk = keys[i:i + 500]
                sql = f"SELECT key, ar FROM ratios WHERE key IN ({','.join('?' * len(chunk))})"
                out.update(db.execute(sql, chunk).fetchall())
        return out

    def put_many(self, pairs):
        if not pairs:
            return
        now = time.time()
        with self._lock:
            db = self._db()
            db.executemany("INSERT OR REPLACE INTO ratios VALUES (?, ?, ?)",
                           [(k, float(ar), now) for k, ar in pairs])
            db.commit()

    def forget_failures(self):
        with self._lock:
            db = self._db()
            db.execute("DELETE FROM ratios WHERE ar <= 0")
            db.commit()

    def clear(self):
        with self._lock:
            db = self._db()
            db.execute("DELETE FROM ratios")
            db.commit()


class _Job:
    __slots__ = ("dst", "future", "item", "key", "prio", "rkey", "width")

    def __init__(self, item, key, rkey, dst, width, prio):  # noqa: PLR0917
        self.item, self.key, self.rkey, self.dst, self.width = item, key, rkey, dst, width
        self.prio = prio
        self.future = Future()


class Thumbnails:
    """Disk-cached JPEG thumbnails made with ffmpeg (cover art for audio).

    One queue, THUMB_WORKERS worker threads, at most one job per file. Requests from a
    screen come first (PRIO_NOW), then what the feed will show next (PRIO_AHEAD), then
    background preparation (PRIO_IDLE); a later, more urgent request for a queued file
    moves it up. Waiting requests hold no thread, and no worker slot while queued.
    """

    def __init__(self, cache_dir, settings):
        self._dir = Path(cache_dir) / "thumbs"
        self._dir.mkdir(parents=True, exist_ok=True)
        self._settings = settings
        self._ratios = RatioStore(Path(cache_dir) / "thumbs.db")
        self._failed = {}
        self._cv = threading.Condition()
        self._jobs = {}        # cache key -> queued or running job
        self._heap = []        # (prio, seq, key); entries of moved or finished jobs are skipped
        self._seq = itertools.count()
        self._workers = []
        self._stop = False

    def tools(self):
        return (media.resolve_tool(self._settings.get("ffmpeg_path") or "", "ffmpeg"),
                media.resolve_tool(self._settings.get("ffprobe_path") or "", "ffprobe"))

    def width(self):
        try:
            value = int(self._settings.get("thumb_width") or 512)
        except (TypeError, ValueError):
            value = 512
        return min(768, max(256, value))

    def clear(self):
        removed = 0
        for path in self._dir.glob("*.jpg"):
            try:
                path.unlink()
                removed += 1
            except OSError:
                logger.debug("Could not delete %s", path, exc_info=True)
        self._failed.clear()
        self._ratios.clear()
        logger.info("Thumbnail cache cleared (%d files)", removed)
        return removed

    def clear_failures(self):
        self._failed.clear()
        self._ratios.forget_failures()

    def stats(self):
        count = size = 0
        with os.scandir(self._dir) as it:
            for entry in it:
                if entry.name.endswith(".jpg"):
                    count += 1
                    try:
                        size += entry.stat().st_size
                    except OSError:
                        pass
        with self._cv:
            queued = len(self._jobs)
        return {"count": count, "bytes": size, "queued": queued}

    def stop(self):
        with self._cv:
            self._stop = True
            for job in self._jobs.values():
                job.future.cancel()
            self._cv.notify_all()

    def _paths(self, item, width):
        key = media.cache_key(item.path, item.size, item.mtime, width)
        return key, self._dir / f"{key}.jpg"

    def _recently_failed(self, key):
        failed_at = self._failed.get(key)
        if failed_at is None:
            return False
        if time.time() - failed_at < THUMB_RETRY_S:
            return True
        self._failed.pop(key, None)
        return False

    # ----------------------------------------------------------------- shapes

    def ratios_for(self, items):
        """{item id: shape, 0 (no thumbnail) or None (not made yet)}; one query, plus one
        header read for thumbnails made before shapes were recorded."""
        width = self.width()
        rkeys = {it.id: media.ratio_key(it.path, it.size, it.mtime) for it in items}
        known = self._ratios.get_many(rkeys.values())
        out, learned = {}, []
        for it in items:
            rkey = rkeys[it.id]
            ar = known.get(rkey)
            if ar is None:
                key, dst = self._paths(it, width)
                size = media.jpeg_size(dst)
                if size:
                    ar = size[0] / size[1]
                    known[rkey] = ar
                    learned.append((rkey, ar))
                elif self._recently_failed(key):
                    ar = 0
            out[it.id] = None if ar is None else round(ar, 4)
        self._ratios.put_many(learned)
        return out

    # ------------------------------------------------------------------ queue

    def submit(self, item, prio):
        """Future -> bool for the item's thumbnail at the current width."""
        width = self.width()
        key, dst = self._paths(item, width)
        with self._cv:
            job = self._jobs.get(key)
            if job is not None:
                if prio < job.prio and not job.future.running():
                    job.prio = prio
                    heapq.heappush(self._heap, (prio, next(self._seq), key))
                    self._cv.notify()
                return job.future
            rkey = media.ratio_key(item.path, item.size, item.mtime)
            job = self._jobs[key] = _Job(item, key, rkey, dst, width, prio)
            heapq.heappush(self._heap, (prio, next(self._seq), key))
            while len(self._workers) < THUMB_WORKERS:
                worker = threading.Thread(target=self._work, name="thumbs", daemon=True)
                self._workers.append(worker)
                worker.start()
            self._cv.notify()
            return job.future

    def prefetch(self, items):
        """Queue what the feed shows next (PRIO_AHEAD), replacing the previous look-ahead;
        ``items`` are ones without a thumbnail yet."""
        width = self.width()
        wanted = {}
        for it in items[:AHEAD_MAX]:
            key, _ = self._paths(it, width)
            if not self._recently_failed(key):
                wanted[key] = it
        with self._cv:
            for key, job in list(self._jobs.items()):
                if job.prio == PRIO_AHEAD and key not in wanted and not job.future.running():
                    job.future.cancel()
                    del self._jobs[key]
        for it in wanted.values():
            self.submit(it, PRIO_AHEAD)

    def busy(self):
        """True while anything more urgent than background preparation is queued or running."""
        with self._cv:
            return any(job.prio < PRIO_IDLE for job in self._jobs.values())

    def _next_job(self):
        with self._cv:
            while not self._stop:
                while self._heap:
                    prio, _, key = heapq.heappop(self._heap)
                    job = self._jobs.get(key)
                    if job is None or job.prio != prio or job.future.done() or job.future.running():
                        continue  # moved up, cancelled or already taken
                    if job.future.set_running_or_notify_cancel():
                        return job
                    self._jobs.pop(key, None)
                self._cv.wait()
            return None

    def _work(self):
        while True:
            job = self._next_job()
            if job is None:
                return
            ok = False
            try:
                ok = self._produce(job)
            except Exception:
                logger.exception("Thumbnail job crashed for %s", job.item.path)
            finally:
                with self._cv:
                    self._jobs.pop(job.key, None)
                job.future.set_result(ok)

    async def get(self, item):
        """Path of a cached thumbnail for item, generating it if needed; None on failure."""
        key, dst = self._paths(item, self.width())
        if dst.is_file():
            return dst
        if self._recently_failed(key):
            return None
        future = self.submit(item, PRIO_NOW)
        try:
            # shield: a client giving up must not cancel a job others may be waiting for
            ok = await asyncio.shield(asyncio.wrap_future(future))
        except concurrent.futures.CancelledError:
            if not future.cancelled():
                raise
            return None
        return dst if ok else None

    def _produce(self, job):
        if not job.dst.is_file():
            if not self._generate(job.item, str(job.dst), job.width):
                self._failed[job.key] = time.time()
                self._ratios.put_many([(job.rkey, 0)])
                return False
        size = media.jpeg_size(job.dst)
        if size:
            self._ratios.put_many([(job.rkey, size[0] / size[1])])
        return True

    def _generate(self, item, dst, width):
        started = time.perf_counter()
        ffmpeg, ffprobe = self.tools()
        ok = False
        if ffmpeg:
            if item.kind == "video":
                ok = media.extract_video_frame_ffmpeg(ffmpeg, ffprobe, item.path, dst, width)
            else:
                ok = media.extract_cover_ffmpeg(ffmpeg, item.path, dst, width)
        if not ok and item.kind == "audio":
            data = media.cover_art_bytes(item.path)
            if data:
                try:
                    atomic_write_bytes(dst, data)
                    ok = True
                except OSError:
                    logger.warning("Could not write thumbnail %s", dst, exc_info=True)
        logger.debug("thumb %s for %s in %.0f ms", "ok" if ok else "failed", item.path,
                     (time.perf_counter() - started) * 1000)
        return ok


class Preparer:
    """Optional background pass that makes every missing thumbnail, one at a time, only
    while nothing else is waiting for thumbnails (setting "thumb_prepare", off by default:
    on a big library it runs for a long time and keeps the disks busy)."""

    def __init__(self, thumbs, library, settings, cache_dir):
        self._thumbs = thumbs
        self._library = library
        self._settings = settings
        self._cache_dir = str(cache_dir)
        self._wake = threading.Event()
        self._stop = threading.Event()
        self._thread = None
        self.state = "off"

    def start(self):
        self._thread = threading.Thread(target=self._run, name="thumb-prepare", daemon=True)
        self._thread.start()
        self.poke()

    def poke(self):
        """Look again (after a scan, a setting change or a cleared cache)."""
        self._wake.set()

    def stop(self):
        self._stop.set()
        self._wake.set()

    def _enabled(self):
        return bool(self._settings.get("thumb_prepare"))

    def _run(self):
        while not self._stop.is_set():
            self._wake.wait()
            self._wake.clear()
            if self._stop.is_set():
                return
            if not self._enabled():
                self.state = "off"
                continue
            try:
                self._pass()
            except Exception:
                logger.exception("Thumbnail preparation failed")
                self.state = "error"

    def _pass(self):
        items = self._library.pool(["video", "audio"])
        self.state = "working"
        made = 0
        for i in range(0, len(items), PREPARE_BATCH):
            batch = items[i:i + PREPARE_BATCH]
            shapes = self._thumbs.ratios_for(batch)
            for it in batch:
                if shapes[it.id] is not None:
                    continue
                while self._thumbs.busy() and not self._stop.is_set():
                    self._stop.wait(PREPARE_PAUSE_S)
                if self._stop.is_set() or self._wake.is_set() or not self._enabled():
                    return  # stopped, switched off, or asked to start over
                if shutil.disk_usage(self._cache_dir).free < PREPARE_MIN_FREE:
                    logger.warning("Thumbnail preparation paused: less than %d GB free",
                                   PREPARE_MIN_FREE // 1024 ** 3)
                    self.state = "disk full"
                    return
                try:
                    if self._thumbs.submit(it, PRIO_IDLE).result():
                        made += 1
                except concurrent.futures.CancelledError:
                    return
        logger.info("Thumbnail preparation done (%d made)", made)
        self.state = "done"


class AppState:
    def __init__(self, config):
        self.config = config
        self.root = MediaRoot(config.media_root)
        self.settings = SettingsStore(config.config_dir / "settings.json")
        self.library = Library(config.config_dir / "library.db")
        self.history = History(config.config_dir / "history.json")
        self.history_lock = threading.RLock()
        self.folders_lock = threading.Lock()
        self.thumbs = Thumbnails(config.cache_dir, self.settings)
        self.preparer = Preparer(self.thumbs, self.library, self.settings, config.cache_dir)
        self.scanner = Scanner(self.library, self.roots, on_finished=self.preparer.poke)
        self._rescan_stop = threading.Event()
        self._rescan_thread = None
        self._started = time.time()

    def roots(self):
        return [str(p) for p in (self.settings.get("paths") or [])]

    def start(self):
        self._started = time.time()
        logger.info("Media root: %s (exists: %s)", self.root.root, self.root.root.is_dir())
        logger.info("Library: %d items, %d rolls", self.library.total_count(),
                    self.history.count())
        if self.settings.get("rescan_on_start") and self.roots():
            self.scanner.start()
        self._rescan_thread = threading.Thread(target=self._rescan_loop, name="rescan",
                                               daemon=True)
        self._rescan_thread.start()
        self.preparer.start()

    def shutdown(self):
        self._rescan_stop.set()
        self.preparer.stop()
        self.thumbs.stop()
        self.scanner.stop()

    def _rescan_loop(self):
        while not self._rescan_stop.wait(RESCAN_CHECK_S):
            try:
                interval = int(self.settings.get("rescan_interval_sec") or 0)
            except (TypeError, ValueError):
                interval = 0
            if interval <= 0 or not self.roots() or self.scanner.running:
                continue
            last = self.scanner.last_finished or self._started
            if time.time() - last >= interval:
                logger.info("Automatic rescan (every %d s)", interval)
                self.scanner.start()
