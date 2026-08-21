import base64
import hashlib
import os
import queue
import shutil
import subprocess
import sys
import time
from collections import OrderedDict

from PySide6.QtCore import QObject, Qt, QRunnable, QThreadPool, QThread, QTimer, Signal
from PySide6.QtGui import QColor, QFont, QImage, QLinearGradient, QPainter

from .settings import cache_dir


def _creation_flags():
    if sys.platform == "win32":
        return getattr(subprocess, "CREATE_NO_WINDOW", 0)
    return 0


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
        cand = os.path.join(base, exe)
        if os.path.isfile(cand):
            return cand
    return shutil.which(name)


def cache_key(path, size, mtime, width):
    raw = f"{os.path.normcase(path)}|{size}|{mtime}|{width}"
    return hashlib.sha1(raw.encode("utf-8", "surrogateescape")).hexdigest()


def probe_duration(ffprobe, src):
    if not ffprobe:
        return None
    try:
        out = subprocess.run(
            [ffprobe, "-v", "error", "-show_entries", "format=duration",
             "-of", "csv=p=0", src],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            creationflags=_creation_flags(), timeout=20,
        )
        val = float(out.stdout.decode("ascii", "ignore").strip())
        if val > 0:
            return val
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return None


def extract_video_frame_ffmpeg(ffmpeg, ffprobe, src, dst, width):
    if not ffmpeg:
        return False
    dur = probe_duration(ffprobe, src)
    seeks = []
    if dur:
        seeks.append(max(0.3, min(dur * 0.12, 240.0)))
    seeks.extend([5.0, 0.0])
    vf = f"scale='min(iw,{int(width)})':-2"
    for t in seeks:
        try:
            if os.path.exists(dst):
                os.unlink(dst)
            subprocess.run(
                [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
                 "-ss", f"{t:.3f}", "-i", src, "-frames:v", "1",
                 "-vf", vf, "-q:v", "4", dst],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                creationflags=_creation_flags(), timeout=30,
            )
            if os.path.isfile(dst) and os.path.getsize(dst) > 512:
                return True
        except (OSError, subprocess.SubprocessError):
            continue
    return False


def extract_cover_art(src):
    try:
        import mutagen
        from mutagen.flac import Picture
    except ImportError:
        return None
    try:
        audio = mutagen.File(src)
    except Exception:
        return None
    if audio is None or getattr(audio, "tags", None) is None:
        return None
    tags = audio.tags
    data = None
    try:
        pics = getattr(tags, "pictures", None)
        if pics:
            data = pics[0].data
        elif hasattr(tags, "getall"):
            apics = tags.getall("APIC")
            if apics:
                data = sorted(apics, key=lambda p: getattr(p, "type", 0))[0].data
            else:
                blk = tags.get("metadata_block_picture")
                if blk:
                    pic = Picture(base64.b64decode(blk[0]))
                    data = pic.data
        elif "covr" in tags:
            data = bytes(tags["covr"][0])
    except Exception:
        data = None
    if not data:
        return None
    img = QImage.fromData(data)
    return None if img.isNull() else img


class NativeGrabber(QThread):
    produced = Signal(str, object)

    TIMEOUT_MS = 9000
    POLL_MS = 100

    def __init__(self, parent=None):
        super().__init__(parent)
        self._queue = queue.Queue()
        self._busy_job = None

    def submit(self, token, path, width, dst):
        self._queue.put((token, path, int(width), dst))

    def stop_grabber(self):
        self._queue.put(("__quit__", "", 0, ""))

    def _drain_unavailable(self):
        while True:
            try:
                token, path, width, dst = self._queue.get(timeout=1.5)
            except queue.Empty:
                return
            if token in ("__quit__", "__shutdown__"):
                return
            self.produced.emit(token, (path, width, dst, None))

    def run(self):
        try:
            from PySide6.QtCore import QUrl
            from PySide6.QtMultimedia import QMediaPlayer
            from PySide6.QtMultimediaWidgets import QVideoSink
        except ImportError:
            self._drain_unavailable()
            return

        player = QMediaPlayer(self)
        sink = QVideoSink(self)
        player.setVideoSink(sink)

        state = {
            "token": None, "path": None, "width": 0, "dst": None,
            "started": 0.0, "target_ms": 1500,
            "first": None, "seeked": None, "ended": False,
        }

        def reset_state(token, path, width, dst):
            state.update(token=token, path=path, width=width, dst=dst,
                         started=time.monotonic(),
                         target_ms=1500, first=None, seeked=None, ended=False)

        def finish():
            job = state["token"]
            if job is None:
                return
            img = state["seeked"] or state["first"]
            player.stop()
            player.setSource(QUrl())
            self.produced.emit(job, (state["path"], state["width"], state["dst"], img))
            state["token"] = None
            self._busy_job = None

        def on_frame(frame):
            if state["token"] is None or not frame.isValid():
                return
            img = frame.toImage()
            if img.isNull():
                return
            if state["first"] is None:
                state["first"] = img
            pos = player.position()
            if pos >= state["target_ms"] * 0.75 or state["ended"]:
                state["seeked"] = img

        def on_status(status):
            from PySide6.QtMultimedia import QMediaPlayer as QMP
            if state["token"] is None:
                return
            if status == QMP.MediaStatus.LoadedMedia:
                dur_ms = player.duration()
                if dur_ms > 0:
                    state["target_ms"] = int(max(400, min(dur_ms * 0.12, 240000)))
                player.pause()
                player.setPosition(state["target_ms"])
            elif status in (QMP.MediaStatus.EndOfMedia, QMP.MediaStatus.InvalidMedia):
                state["ended"] = True

        sink.videoFrameChanged.connect(on_frame)
        player.mediaStatusChanged.connect(on_status)

        timer = QTimer()
        timer.setInterval(self.POLL_MS)

        def poll():
            if state["token"] is not None:
                if time.monotonic() - state["started"] > self.TIMEOUT_MS / 1000.0:
                    finish()
                return
            try:
                token, path, width, _dst = self._queue.get_nowait()
            except queue.Empty:
                return
            if token == "__quit__":
                timer.stop()
                self.quit()
                return
            reset_state(token, path, width, _dst)
            player.setSource(QUrl.fromLocalFile(path))
            player.play()

        timer.timeout.connect(poll)
        timer.start()
        self.exec()


class ThumbJob(QRunnable):
    def __init__(self, manager, token, item, key, dst, width):
        super().__init__()
        self.manager = manager
        self.token = token
        self.item = item
        self.key = key
        self.dst = dst
        self.width = int(width)

    def run(self):
        img = None
        if self.item.kind == "video":
            ffmpeg = resolve_tool(self.manager.ffmpeg_cfg, "ffmpeg")
            ffprobe = resolve_tool(self.manager.ffprobe_cfg, "ffprobe")
            if ffmpeg and extract_video_frame_ffmpeg(ffmpeg, ffprobe, self.item.path, self.dst, self.width):
                loaded = QImage(self.dst)
                if not loaded.isNull():
                    img = loaded
        else:
            img = extract_cover_art(self.item.path)
        if img is None and self.item.kind == "video" and self.manager.native_enabled:
            self.manager.enqueue_native(self.token, self.item.path, self.width, self.dst)
            return
        self.manager.job_finished(self.token, self.key, self.dst, img)


class ThumbManager(QObject):
    ready = Signal(str, object)

    MEM_CAP = 256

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
    def ffmpeg_cfg(self):
        return self._settings.get("ffmpeg_path") or ""

    @property
    def ffprobe_cfg(self):
        return self._settings.get("ffprobe_path") or ""

    @property
    def native_enabled(self):
        return bool(self._settings.get("native_video_thumbs"))

    def shutdown(self):
        self._pool.clear()
        self.native.stop_grabber()
        self.native.wait(2000)

    def make_key(self, item, width):
        return cache_key(item.path, item.size, item.mtime, width)

    def _cache_path(self, key):
        return os.path.join(self._cache_root, key + ".jpg")

    def _mem_get(self, key):
        img = self._mem.pop(key, None)
        if img is not None:
            self._mem[key] = img
        return img

    def _mem_put(self, key, img):
        self._mem[key] = img
        while len(self._mem) > self.MEM_CAP:
            self._mem.popitem(last=False)

    def lookup_sync(self, key):
        img = self._mem_get(key)
        if img is not None:
            return img
        path = self._cache_path(key)
        if os.path.isfile(path):
            img = QImage(path)
            if not img.isNull():
                self._mem_put(key, img)
                return img
        return None

    def request(self, token, item, width):
        width = int(width)
        key = self.make_key(item, width)
        img = self.lookup_sync(key)
        if img is not None:
            self.ready.emit(token, img)
            return True
        if token in self._inflight or token in self._native_pending:
            return False
        self._inflight.add(token)
        self._pool.start(ThumbJob(self, token, item, key, self._cache_path(key), width))
        return False

    def enqueue_native(self, token, path, width, dst):
        self._inflight.discard(token)
        self._native_pending.add(token)
        self.native.submit(token, path, width, dst)

    def job_finished(self, token, key, dst, img):
        self._inflight.discard(token)
        if img is not None:
            if img.width() > self.thumb_width_cfg:
                img = img.scaledToWidth(self.thumb_width_cfg, Qt.TransformationMode.SmoothTransformation)
            try:
                img.save(dst, "JPG", 88)
            except OSError:
                pass
            self._mem_put(key, img)
            self.ready.emit(token, img)

    def _on_native_done(self, token, payload):
        if token == "__quit__":
            return
        path, width, dst, img = payload
        self._native_pending.discard(token)
        if img is None or not dst:
            return
        key = os.path.splitext(os.path.basename(dst))[0]
        if img.width() > self.thumb_width_cfg:
            img = img.scaledToWidth(self.thumb_width_cfg, Qt.TransformationMode.SmoothTransformation)
        try:
            img.save(dst, "JPG", 88)
        except OSError:
            pass
        self._mem_put(key, img)
        self.ready.emit(token, img)


def placeholder_image(kind, seed_text, size):
    w, h = max(16, size.width()), max(16, size.height())
    hue = sum(seed_text.encode("utf-8", "surrogateescape")) % 360
    img = QImage(w, h, QImage.Format.Format_ARGB32_Premultiplied)
    img.fill(Qt.GlobalColor.transparent)
    painter = QPainter(img)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing)
    grad = QLinearGradient(0, 0, w, h)
    c1 = QColor.fromHsl(hue, 110, 34)
    c2 = QColor.fromHsl((hue + 24) % 360, 140, 58)
    grad.setColorAt(0.0, c1)
    grad.setColorAt(1.0, c2)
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
