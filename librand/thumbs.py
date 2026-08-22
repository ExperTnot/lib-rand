import base64
import hashlib
import os
import queue
import shutil
import subprocess
import sys
import time
from collections import OrderedDict

from PySide6.QtCore import QObject, Qt, QRunnable, QThreadPool, QThread, QTimer, QUrl, Signal
from PySide6.QtGui import QColor, QFont, QImage, QLinearGradient, QPainter

from .settings import cache_dir

FFMPEG_TIMEOUT_S = 30
PROBE_TIMEOUT_S = 20
MIN_JPEG_BYTES = 512
JPEG_QUALITY = 88
MEM_CACHE_CAP = 256

GRABBER_POLL_MS = 100
GRABBER_TIMEOUT_S = 9.0

STOP_SENTINEL = "__quit__"


def _creation_flags():
    return subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0


def _search_bases():
    bases = []
    if getattr(sys, "frozen", False):
        bases.append(os.path.dirname(os.path.abspath(sys.executable)))
    bases.append(os.path.dirname(os.path.abspath(__file__)))
    return bases


def resolve_tool(configured, name):
    exe = name + ".exe" if sys.platform == "win32" else name
    if configured and os.path.isfile(configured):
        return configured
    for base in _search_bases():
        candidate = os.path.join(base, exe)
        if os.path.isfile(candidate):
            return candidate
    return shutil.which(name)


def cache_key(path, size, mtime, width):
    raw = f"{os.path.normcase(path)}|{size}|{mtime}|{width}"
    return hashlib.sha1(raw.encode("utf-8", "surrogateescape")).hexdigest()


def probe_duration(ffprobe, src):
    try:
        out = subprocess.run(
            [ffprobe, "-v", "error", "-show_entries", "format=duration",
             "-of", "csv=p=0", src],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            creationflags=_creation_flags(), timeout=PROBE_TIMEOUT_S,
        )
        value = float(out.stdout.decode("ascii", "ignore").strip())
        return value if value > 0 else None
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


def extract_video_frame_ffmpeg(ffmpeg, ffprobe, src, dst, width):
    duration = probe_duration(ffprobe, src) if ffprobe else None
    seeks = []
    if duration:
        seeks.append(max(0.3, min(duration * 0.12, 240.0)))
    seeks += [5.0, 0.0]
    vf = f"scale='min(iw,{int(width)})':-2"
    for seek_s in seeks:
        try:
            subprocess.run(
                [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
                 "-ss", f"{seek_s:.3f}", "-i", src, "-frames:v", "1",
                 "-vf", vf, "-q:v", "4", dst],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                creationflags=_creation_flags(), timeout=FFMPEG_TIMEOUT_S,
            )
            if os.path.isfile(dst) and os.path.getsize(dst) > MIN_JPEG_BYTES:
                return True
            if os.path.exists(dst):
                os.unlink(dst)
        except (OSError, subprocess.SubprocessError):
            continue
    return False


def _cover_from_tags(tags):
    data = None
    pictures = getattr(tags, "pictures", None)
    if pictures:
        data = pictures[0].data
    elif hasattr(tags, "getall"):
        frames = tags.getall("APIC")
        if frames:
            data = sorted(frames, key=lambda f: getattr(f, "type", 0))[0].data
        else:
            blocks = tags.get("metadata_block_picture")
            if blocks:
                from mutagen.flac import Picture
                data = Picture(base64.b64decode(blocks[0])).data
    elif hasattr(tags, "get"):
        covr = tags.get("covr")
        if covr:
            data = bytes(covr[0])
    if not data:
        return None
    img = QImage.fromData(data)
    return None if img.isNull() else img


def extract_cover_art(src):
    try:
        import mutagen
    except ImportError:
        return None
    try:
        audio = mutagen.File(src)
    except Exception:
        return None
    if audio is None or getattr(audio, "tags", None) is None:
        return None
    return _cover_from_tags(audio.tags)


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

    def run(self):
        try:
            from PySide6.QtMultimedia import QMediaPlayer
            from PySide6.QtMultimediaWidgets import QVideoSink
        except ImportError:
            self._reject_all_jobs()
            return

        player = QMediaPlayer(self)
        sink = QVideoSink(self)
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
            from PySide6.QtMultimedia import QMediaPlayer as QMP
            if state["token"] is None:
                return
            if status == QMP.MediaStatus.LoadedMedia:
                duration = player.duration()
                if duration > 0:
                    state["target_ms"] = int(max(400, min(duration * 0.12, 240_000)))
                player.pause()
                player.setPosition(state["target_ms"])
            elif status in (QMP.MediaStatus.EndOfMedia, QMP.MediaStatus.InvalidMedia):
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
            player.setSource(QUrl.fromLocalFile(path))
            player.play()

        timer.timeout.connect(poll)
        timer.start()
        self.exec()

    def _reject_all_jobs(self):
        while True:
            try:
                token, path, width, dst = self._queue.get(timeout=1.5)
            except queue.Empty:
                return
            if token != STOP_SENTINEL:
                self.produced.emit(token, (path, width, dst, None))


class ThumbJob(QRunnable):
    def __init__(self, manager, token, item, key, dst, width):
        super().__init__()
        self._manager = manager
        self._token = token
        self._item = item
        self._key = key
        self._dst = dst
        self._width = int(width)

    def run(self):
        image = None
        if self._item.kind == "video":
            ffmpeg = resolve_tool(self._manager.ffmpeg_path_cfg, "ffmpeg")
            ffprobe = resolve_tool(self._manager.ffprobe_path_cfg, "ffprobe")
            if ffmpeg and extract_video_frame_ffmpeg(ffmpeg, ffprobe, self._item.path, self._dst, self._width):
                loaded = QImage(self._dst)
                if not loaded.isNull():
                    image = loaded
        else:
            image = extract_cover_art(self._item.path)
        if image is None and self._item.kind == "video" and self._manager.native_fallback_enabled:
            self._manager.enqueue_native(self._token, self._item.path, self._width, self._dst)
        else:
            self._manager.publish(self._token, self._key, self._dst, image)


class ThumbManager(QObject):
    ready = Signal(str, object)

    def __init__(self, settings, parent=None):
        super().__init__(parent)
        self._settings = settings
        self._cache_root = os.path.join(cache_dir(), "thumbs")
        os.makedirs(self._cache_root, exist_ok=True)
        self._mem = OrderedDict()
        self._inflight = set()
        self._native_pending = set()
        self._pool = QThreadPool(self)
        self._pool.setMaxThreadCount(2)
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

    def make_key(self, item, width):
        return cache_key(item.path, item.size, item.mtime, width)

    def _cache_path(self, key):
        return os.path.join(self._cache_root, key + ".jpg")

    def lookup_sync(self, key):
        img = self._mem.pop(key, None)
        if img is not None:
            self._mem[key] = img
            return img
        path = self._cache_path(key)
        if os.path.isfile(path):
            img = QImage(path)
            if not img.isNull():
                self._remember(key, img)
                return img
        return None

    def request(self, token, item, width):
        key = self.make_key(item, int(width))
        cached = self.lookup_sync(key)
        if cached is not None:
            self.ready.emit(token, cached)
            return True
        if token in self._inflight or token in self._native_pending:
            return False
        self._inflight.add(token)
        self._pool.start(ThumbJob(self, token, item, key, self._cache_path(key), int(width)))
        return False

    def enqueue_native(self, token, path, width, dst):
        self._inflight.discard(token)
        self._native_pending.add(token)
        self.native.submit(token, path, width, dst)

    def publish(self, token, key, dst, image):
        """Store a produced thumbnail and notify listeners. image may be None."""
        self._inflight.discard(token)
        if image is None:
            return
        if image.width() > self.thumb_width_cfg:
            image = image.scaledToWidth(self.thumb_width_cfg, Qt.TransformationMode.SmoothTransformation)
        try:
            image.save(dst, "JPG", JPEG_QUALITY)
        except OSError:
            pass
        self._remember(key, image)
        self.ready.emit(token, image)

    def _on_native_done(self, token, payload):
        if token == STOP_SENTINEL:
            return
        _path, _width, dst, image = payload
        self._native_pending.discard(token)
        if image is None or not dst:
            return
        key = os.path.splitext(os.path.basename(dst))[0]
        self.publish(token, key, dst, image)

    def _remember(self, key, image):
        self._mem[key] = image
        while len(self._mem) > MEM_CACHE_CAP:
            self._mem.popitem(last=False)

    def shutdown(self):
        self._pool.clear()
        self.native.stop()
        self.native.wait(2000)


def placeholder_image(kind, seed_text, size):
    w, h = max(16, size.width()), max(16, size.height())
    hue = sum(seed_text.encode("utf-8", "surrogateescape")) % 360
    img = QImage(w, h, QImage.Format.Format_ARGB32_Premultiplied)
    painter = QPainter(img)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing)
    grad = QLinearGradient(0, 0, w, h)
    grad.setColorAt(0.0, QColor.fromHsl(hue, 110, 34))
    grad.setColorAt(1.0, QColor.fromHsl((hue + 24) % 360, 140, 58))
    painter.fillRect(0, 0, w, h, grad)
    glyph = "\u25b6" if kind == "video" else "\u266a"
    font = QFont()
    font.setPixelSize(max(14, int(min(w, h) * 0.32)))
    painter.setFont(font)
    painter.setPen(QColor(255, 255, 255, 190))
    painter.drawText(img.rect(), Qt.AlignmentFlag.AlignCenter, glyph)
    small = QFont()
    small.setPixelSize(max(10, int(min(w, h) * 0.09)))
    painter.setFont(small)
    painter.setPen(QColor(255, 255, 255, 120))
    painter.drawText(img.rect().adjusted(8, 0, -8, -8),
                     Qt.AlignmentFlag.AlignBottom | Qt.AlignmentFlag.AlignLeft,
                     kind.upper())
    painter.end()
    return img
