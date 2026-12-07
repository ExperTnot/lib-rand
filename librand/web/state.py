"""Server-side state: settings, library index, roll history, scanner and thumbnails."""

import logging
import os
import threading
import time
from pathlib import Path

import anyio
import anyio.to_thread

from ..core import media
from ..core.scan import run_scan
from ..core.store import History, SettingsStore, atomic_write_bytes
from ..database import Library

logger = logging.getLogger(__name__)

THUMB_WORKERS = 2
THUMB_RETRY_S = 600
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

    def __init__(self, library, roots_getter):
        self._library = library
        self._roots_getter = roots_getter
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


class Thumbnails:
    """Disk-cached JPEG thumbnails made with ffmpeg (cover art for audio).

    Generation runs on worker threads behind a 2-slot limiter; waiting requests
    hold no server thread, so slow files never block the rest of the API.
    """

    def __init__(self, cache_dir, settings):
        self._dir = Path(cache_dir) / "thumbs"
        self._dir.mkdir(parents=True, exist_ok=True)
        self._settings = settings
        self._limiter = None
        self._failed = {}
        self._key_locks = {}
        self._key_locks_guard = threading.Lock()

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
        logger.info("Thumbnail cache cleared (%d files)", removed)
        return removed

    def clear_failures(self):
        self._failed.clear()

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
        return {"count": count, "bytes": size}

    def _lock_for(self, key):
        with self._key_locks_guard:
            lock = self._key_locks.get(key)
            if lock is None:
                lock = self._key_locks[key] = threading.Lock()
            return lock

    def _recently_failed(self, key):
        failed_at = self._failed.get(key)
        if failed_at is None:
            return False
        if time.time() - failed_at < THUMB_RETRY_S:
            return True
        self._failed.pop(key, None)
        return False

    async def get(self, item):
        """Path of a cached thumbnail for item, generating it if needed; None on failure."""
        width = self.width()
        key = media.cache_key(item.path, item.size, item.mtime, width)
        dst = self._dir / f"{key}.jpg"
        if dst.is_file():
            return dst
        if self._recently_failed(key):
            return None
        if self._limiter is None:
            self._limiter = anyio.CapacityLimiter(THUMB_WORKERS)
        ok = await anyio.to_thread.run_sync(self._produce, item, key, dst, width,
                                            limiter=self._limiter)
        return dst if ok else None

    def _produce(self, item, key, dst, width):
        with self._lock_for(key):
            try:
                if dst.is_file():
                    return True
                ok = self._generate(item, str(dst), width)
                if not ok:
                    self._failed[key] = time.time()
                return ok
            finally:
                with self._key_locks_guard:
                    self._key_locks.pop(key, None)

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
        self.scanner = Scanner(self.library, self.roots)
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

    def shutdown(self):
        self._rescan_stop.set()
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
