import logging
import os
import queue
import threading
import time
import zlib
from collections import OrderedDict

from PySide6.QtCore import (
    QObject,
    QRectF,
    QRunnable,
    Qt,
    QThread,
    QThreadPool,
    QTimer,
    QUrl,
    Signal,
)
from PySide6.QtGui import QColor, QImage, QLinearGradient, QPainter

from . import icons
from .core.media import (
    cache_key,
    cover_art_bytes,
    extract_video_frame_ffmpeg,
    resolve_tool,
)
from .settings import cache_dir

logger = logging.getLogger(__name__)

MEM_CACHE_CAP = 256
JPEG_QUALITY = 88

GRABBER_POLL_MS = 100
GRABBER_TIMEOUT_S = 9.0

SHUTDOWN_WAIT_MS = 3000

STOP_SENTINEL = "__quit__"


def extract_cover_art(src):
    data = cover_art_bytes(src)
    if not data:
        return None
    img = QImage.fromData(data)
    return None if img.isNull() else img


class NativeGrabber(QThread):
    """Grabs video frames via Qt Multimedia when ffmpeg is unavailable.

    Lives on its own thread with an event loop; jobs arrive through a plain
    queue polled by a timer. Emits (token, (path, width, dst, image_or_None)).
    """
    produced = Signal(str, object)

    def __init__(self, parent=None):
        super().__init__(parent)
        self._queue = queue.Queue()

    def submit(self, token, path, width, dst):
        self._queue.put((token, path, int(width), dst))

    def stop(self):
        self._queue.put((STOP_SENTINEL, "", 0, ""))

    def cancel_pending(self):
        """Drop queued (not yet started) jobs."""
        stop = False
        while True:
            try:
                job = self._queue.get_nowait()
            except queue.Empty:
                break
            if job[0] == STOP_SENTINEL:
                stop = True
        if stop:
            self.stop()

    def run(self):
        try:
            from PySide6.QtMultimedia import QMediaPlayer, QVideoSink
        except ImportError:
            logger.warning("QtMultimedia unavailable, native thumbnails disabled")
            self._reject_all_jobs()
            return

        player = QMediaPlayer()
        sink = QVideoSink()
        player.setVideoSink(sink)

        state = {
            "token": None, "path": None, "width": 0, "dst": None,
            "deadline": 0.0, "target_ms": 1500,
            "first_frame": None, "seeked_frame": None, "ended": False,
        }

        def finish():
            token = state["token"]
            if token is None:
                return
            image = state["seeked_frame"] or state["first_frame"]
            logger.debug("native grab done: %s image=%s", state["path"], image is not None)
            player.stop()
            player.setSource(QUrl())
            self.produced.emit(token, (state["path"], state["width"], state["dst"], image))
            state["token"] = None

        def on_frame(frame):
            if state["token"] is None or not frame.isValid():
                return
            img = frame.toImage()
            if img.isNull():
                return
            if state["first_frame"] is None:
                state["first_frame"] = img
            pos = player.position()
            if pos >= state["target_ms"] * 0.75 or state["ended"]:
                state["seeked_frame"] = img

        def on_status(status):
            if state["token"] is None:
                return
            if status == QMediaPlayer.MediaStatus.LoadedMedia:
                duration = player.duration()
                if duration > 0:
                    state["target_ms"] = int(max(400, min(duration * 0.12, 240_000)))
                player.pause()
                player.setPosition(state["target_ms"])
            elif status in (QMediaPlayer.MediaStatus.EndOfMedia,
                            QMediaPlayer.MediaStatus.InvalidMedia):
                state["ended"] = True

        sink.videoFrameChanged.connect(on_frame)
        player.mediaStatusChanged.connect(on_status)

        timer = QTimer()
        timer.setInterval(GRABBER_POLL_MS)

        def poll():
            if state["token"] is not None:
                if time.monotonic() - state["deadline"] > GRABBER_TIMEOUT_S:
                    finish()
                return
            try:
                token, path, width, dst = self._queue.get_nowait()
            except queue.Empty:
                return
            if token == STOP_SENTINEL:
                timer.stop()
                self.quit()
                return
            state.update(
                token=token, path=path, width=width, dst=dst,
                deadline=time.monotonic(), target_ms=1500,
                first_frame=None, seeked_frame=None, ended=False,
            )
            logger.debug("native grab start: %s", path)
            player.setSource(QUrl.fromLocalFile(path))
            player.play()

        timer.timeout.connect(poll)
        timer.start()
        self.exec()

        timer.stop()
        timer.timeout.disconnect(poll)
        sink.videoFrameChanged.disconnect(on_frame)
        player.mediaStatusChanged.disconnect(on_status)
        player.stop()
        player.setSource(QUrl())
        player.setVideoSink(None)

    def _reject_all_jobs(self):
        while True:
            try:
                token, path, width, dst = self._queue.get(timeout=1.5)
            except queue.Empty:
                return
            if token != STOP_SENTINEL:
                self.produced.emit(token, (path, width, dst, None))


def _fit_width(image, width):
    if image.width() > width:
        return image.scaledToWidth(width, Qt.TransformationMode.SmoothTransformation)
    return image


def _save_jpeg(image, dst):
    try:
        if not image.save(dst, "JPG", JPEG_QUALITY):
            logger.warning("Could not write thumbnail %s", dst)
    except OSError:
        logger.warning("Could not write thumbnail %s", dst, exc_info=True)


def _emit(manager, signal_name, *args):
    """Deliver a worker result; the manager may already be gone during shutdown."""
    try:
        getattr(manager, signal_name).emit(*args)
    except RuntimeError:
        logger.debug("thumb result dropped (%s): manager deleted", signal_name)


class ThumbJob(QRunnable):
    """Runs on a pool thread; results go back through the manager's queued signals."""

    def __init__(self, manager, token, item, key, dst, width):
        super().__init__()
        self._manager = manager
        self._token = token
        self._item = item
        self._key = key
        self._dst = dst
        self._width = int(width)

    def run(self):
        try:
            self._run()
        except Exception:
            logger.exception("thumb job crashed: %s", self._item.path)
            _emit(self._manager, "job_done", self._token, self._key, None)

    def _from_ffmpeg(self):
        ffmpeg, ffprobe = self._manager.tool_paths()
        if not ffmpeg:
            logger.debug("ffmpeg not found, video thumb falls back to native")
            return None, False
        if not extract_video_frame_ffmpeg(ffmpeg, ffprobe, self._item.path, self._dst, self._width):
            return None, False
        loaded = QImage(self._dst)
        if loaded.isNull():
            return None, False
        if loaded.width() > self._width:
            return _fit_width(loaded, self._width), True
        return loaded, False

    def _run(self):
        started = time.perf_counter()
        logger.debug("thumb job start: %s (%s)", self._item.path, self._item.kind)
        image = None
        backend = "none"
        needs_save = False
        if os.path.isfile(self._dst):
            loaded = QImage(self._dst)
            if not loaded.isNull():
                image = loaded
                backend = "cache-disk"
        if image is None:
            if self._item.kind == "video":
                image, needs_save = self._from_ffmpeg()
                backend = "ffmpeg"
            else:
                image = extract_cover_art(self._item.path)
                if image is not None:
                    image = _fit_width(image, self._width)
                    needs_save = True
                backend = "cover"
        elapsed = (time.perf_counter() - started) * 1000
        if image is None and self._item.kind == "video" and self._manager.native_fallback_enabled:
            logger.debug("thumb job: handing %s to native grabber after %.1f ms",
                         self._item.path, elapsed)
            _emit(self._manager, "job_native", self._token, self._item.path, self._width, self._dst)
            return
        if image is None:
            logger.warning("thumb job failed (no image): %s after %.1f ms",
                           self._item.path, elapsed)
        else:
            if needs_save:
                _save_jpeg(image, self._dst)
            logger.debug("thumb job done: %s backend=%s in %.1f ms",
                         self._item.path, backend, elapsed)
        _emit(self._manager, "job_done", self._token, self._key, image)


class FinishJob(QRunnable):
    """Scales and stores a natively grabbed frame off the GUI thread."""

    def __init__(self, manager, token, target, image, width):
        super().__init__()
        self._manager = manager
        self._token = token
        self._key, self._dst = target
        self._image = image
        self._width = int(width)

    def run(self):
        try:
            image = _fit_width(self._image, self._width)
            _save_jpeg(image, self._dst)
        except Exception:
            logger.exception("thumb finish crashed: %s", self._dst)
            image = None
        _emit(self._manager, "job_done", self._token, self._key, image)


class ThumbManager(QObject):
    ready = Signal(str, object)
    failed = Signal(str)  # no thumbnail can be made for this request's file
    # Emitted from pool threads; delivered queued on the GUI thread.
    job_done = Signal(str, str, object)
    job_native = Signal(str, str, int, str)

    def __init__(self, settings, parent=None):
        super().__init__(parent)
        self._settings = settings
        self._cache_root = os.path.join(cache_dir(), "thumbs")
        os.makedirs(self._cache_root, exist_ok=True)
        self._mem = OrderedDict()
        self._inflight = set()
        self._native_pending = set()
        self._failed_keys = set()  # this session: files known to give no thumbnail
        self._jobs = {}            # token -> queued or running ThumbJob
        self._tools = None
        self._tools_lock = threading.Lock()
        self._pool = QThreadPool(self)
        self._pool.setMaxThreadCount(2)
        self.job_done.connect(self._on_job_done, Qt.ConnectionType.QueuedConnection)
        self.job_native.connect(self._on_job_native, Qt.ConnectionType.QueuedConnection)
        settings.changed.connect(self._on_setting_changed)
        self.native = NativeGrabber(self)
        self.native.produced.connect(self._on_native_done)
        self.native.start()

    @property
    def thumb_width_cfg(self):
        return int(self._settings.get("thumb_width") or 512)

    @property
    def ffmpeg_path_cfg(self):
        return self._settings.get("ffmpeg_path") or ""

    @property
    def ffprobe_path_cfg(self):
        return self._settings.get("ffprobe_path") or ""

    @property
    def native_fallback_enabled(self):
        return bool(self._settings.get("native_video_thumbs"))

    def tool_paths(self):
        with self._tools_lock:
            if self._tools is None:
                self._tools = (resolve_tool(self.ffmpeg_path_cfg, "ffmpeg"),
                               resolve_tool(self.ffprobe_path_cfg, "ffprobe"))
                logger.debug("resolved tools: ffmpeg=%s ffprobe=%s", *self._tools)
            return self._tools

    def _on_setting_changed(self, key):
        if key in ("ffmpeg_path", "ffprobe_path"):
            with self._tools_lock:
                self._tools = None
        if key in ("ffmpeg_path", "ffprobe_path", "native_video_thumbs"):
            self._failed_keys.clear()

    def make_key(self, item, width):
        return cache_key(item.path, item.size, item.mtime, width)

    def _cache_path(self, key):
        return os.path.join(self._cache_root, key + ".jpg")

    def lookup_sync(self, key):
        """In-memory lookup only; disk-cache reads happen in the worker job."""
        img = self._mem.pop(key, None)
        if img is not None:
            self._mem[key] = img
            logger.debug("thumb cache-mem hit %s", key[:8])
        return img

    def request(self, token, item, width):
        key = self.make_key(item, int(width))
        cached = self.lookup_sync(key)
        if cached is not None:
            self.ready.emit(token, cached)
            return
        if key in self._failed_keys:
            self.failed.emit(token)
            return
        if token in self._inflight or token in self._native_pending:
            return
        self._inflight.add(token)
        logger.debug("thumb queued: %s width=%s", item.path, width)
        job = ThumbJob(self, token, item, key, self._cache_path(key), int(width))
        job.setAutoDelete(False)  # kept in _jobs so a queued job can be taken back
        self._jobs[token] = job
        self._pool.start(job)

    def cancel(self, token):
        """Forget one request; a job still waiting in the queue is dropped unrun."""
        self._inflight.discard(token)
        self._take_back(token)

    def _take_back(self, token):
        # A running job must stay referenced until it reports back (job_done pops it).
        job = self._jobs.get(token)
        if job is not None and self._pool.tryTake(job):
            del self._jobs[token]

    def cancel_pending(self):
        """Drop queued jobs and forget all tokens; late results are ignored."""
        for token in list(self._jobs):
            self._take_back(token)
        self.native.cancel_pending()
        if self._inflight or self._native_pending:
            logger.debug("thumb cancel: %d inflight, %d native pending",
                         len(self._inflight), len(self._native_pending))
        self._inflight.clear()
        self._native_pending.clear()

    def _on_job_native(self, token, path, width, dst):
        self._jobs.pop(token, None)
        if token not in self._inflight:
            logger.debug("ignoring native hand-off for stale token %s", token[:8])
            return
        self._inflight.discard(token)
        self._native_pending.add(token)
        self.native.submit(token, path, width, dst)

    def _on_job_done(self, token, key, image):
        self._jobs.pop(token, None)
        known = token in self._inflight
        self._inflight.discard(token)
        if image is None:
            self._failed_keys.add(key)
            if known:
                self.failed.emit(token)
            return
        self._remember(key, image)
        if known:
            self.ready.emit(token, image)

    def _on_native_done(self, token, payload):
        if token == STOP_SENTINEL:
            return
        path, width, dst, image = payload
        if token not in self._native_pending:
            logger.debug("ignoring native result for stale token %s", token[:8])
            return
        self._native_pending.discard(token)
        key = os.path.splitext(os.path.basename(dst))[0] if dst else ""
        if image is None or not dst:
            logger.warning("native thumbnail failed: %s", path)
            if key:
                self._failed_keys.add(key)
            self.failed.emit(token)
            return
        logger.debug("native thumbnail ok: %s", path)
        self._inflight.add(token)
        self._pool.start(FinishJob(self, token, (key, dst), image, width))

    def _remember(self, key, image):
        self._mem[key] = image
        while len(self._mem) > MEM_CACHE_CAP:
            self._mem.popitem(last=False)

    def shutdown(self):
        logger.debug("Thumb manager shutting down")
        self._pool.clear()
        self._pool.waitForDone(SHUTDOWN_WAIT_MS)
        self.native.stop()
        self.native.wait(2000)


_placeholder_cache = OrderedDict()
PLACEHOLDER_CACHE_CAP = 128


def placeholder_image(kind, seed_text, size):
    """Subtle diagonal gradient (hue seeded by path) with a translucent kind glyph."""
    w, h = max(16, size.width()), max(16, size.height())
    key = (kind, seed_text, w, h)
    cached = _placeholder_cache.get(key)
    if cached is not None:
        _placeholder_cache.move_to_end(key)
        return cached
    hue = zlib.crc32(seed_text.encode("utf-8", "surrogateescape")) % 360
    img = QImage(w, h, QImage.Format.Format_ARGB32_Premultiplied)
    painter = QPainter(img)
    painter.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
    grad = QLinearGradient(0, 0, w, h)
    grad.setColorAt(0.0, QColor.fromHsl(hue, 52, 40))
    grad.setColorAt(1.0, QColor.fromHsl((hue + 28) % 360, 58, 30))
    painter.fillRect(0, 0, w, h, grad)
    glyph = int(min(max(24, min(w, h) * 0.3), 96))
    pix = icons.pixmap("video" if kind == "video" else "audio", "#ffffff", glyph, 2.0)
    painter.setOpacity(0.42)
    painter.drawPixmap(QRectF((w - glyph) / 2, (h - glyph) / 2, glyph, glyph), pix,
                       QRectF(pix.rect()))
    painter.end()
    _placeholder_cache[key] = img
    while len(_placeholder_cache) > PLACEHOLDER_CACHE_CAP:
        _placeholder_cache.popitem(last=False)
    return img
