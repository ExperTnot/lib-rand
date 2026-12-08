"""ffmpeg/ffprobe helpers and embedded cover-art extraction (no Qt)."""

import base64
import hashlib
import logging
import os
import re
import shutil
import subprocess
import sys
import threading

logger = logging.getLogger(__name__)

FFMPEG_TIMEOUT_S = 15     # one frame; a file that takes longer is broken or unreachable
PROBE_TIMEOUT_S = 20
MIN_JPEG_BYTES = 512

PACKAGE_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def creation_flags():
    return subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0


def _search_bases():
    bases = []
    if getattr(sys, "frozen", False):
        bases.append(os.path.dirname(os.path.abspath(sys.executable)))
    bases.append(PACKAGE_DIR)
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


THUMB_VERSION = 2  # bump when thumbnails change (2: square pixels for anamorphic video)


def cache_key(path, size, mtime, width):
    raw = f"{os.path.normcase(path)}|{size}|{mtime}|{width}|v{THUMB_VERSION}"
    return hashlib.sha1(raw.encode("utf-8", "surrogateescape")).hexdigest()


def ratio_key(path, size, mtime):
    """Like cache_key without the width: a thumbnail's shape does not depend on it."""
    raw = f"{os.path.normcase(path)}|{size}|{mtime}|v{THUMB_VERSION}"
    return hashlib.sha1(raw.encode("utf-8", "surrogateescape")).hexdigest()


_MARK = 0xFF
_SOI = bytes((_MARK, 0xD8))
_SOS = 0xDA
_SOF_MARKERS = frozenset((0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7,
                          0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF))
_BARE_MARKERS = frozenset((0x01, *range(0xD0, 0xD8)))  # markers without a length


def _jpeg_frame_size(data):
    i = 2
    while i + 9 <= len(data) and data[i] == _MARK:
        marker = data[i + 1]
        if marker == _MARK:  # fill byte
            i += 1
        elif marker in _BARE_MARKERS:
            i += 2
        elif marker in _SOF_MARKERS:
            height = int.from_bytes(data[i + 5:i + 7], "big")
            width = int.from_bytes(data[i + 7:i + 9], "big")
            return (width, height) if width and height else None
        elif marker == _SOS:  # image data before any frame header
            break
        else:
            i += 2 + max(2, int.from_bytes(data[i + 2:i + 4], "big"))
    return None


def jpeg_size(path, limit=65536):
    """(width, height) from a JPEG's frame header without decoding it; None if unreadable."""
    try:
        with open(path, "rb") as fh:
            data = fh.read(limit)
    except OSError:
        return None
    return _jpeg_frame_size(data) if data[:2] == _SOI else None


def probe_duration(ffprobe, src):
    try:
        out = subprocess.run(
            [ffprobe, "-v", "error", "-show_entries", "format=duration",
             "-of", "csv=p=0", src],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False,
            creationflags=creation_flags(), timeout=PROBE_TIMEOUT_S,
        )
        value = float(out.stdout.decode("ascii", "ignore").strip())
        logger.debug("ffprobe rc=%s duration=%s for %s", out.returncode, value, src)
        return value if value > 0 else None
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        logger.debug("ffprobe failed for %s: %r", src, exc)
        return None


_DURATION_RE = re.compile(rb"Duration:\s*(\d+):(\d+):(\d+(?:\.\d+)?)")


def probe_duration_ffmpeg(ffmpeg, src):
    """Duration in seconds read from ffmpeg's own banner (used when ffprobe is absent)."""
    try:
        out = subprocess.run(
            [ffmpeg, "-nostdin", "-hide_banner", "-i", src],
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=False,
            creationflags=creation_flags(), timeout=PROBE_TIMEOUT_S,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        logger.debug("ffmpeg probe failed for %s: %r", src, exc)
        return None
    match = _DURATION_RE.search(out.stderr or b"")
    if not match:
        return None
    hours, minutes, seconds = match.groups()
    value = int(hours) * 3600 + int(minutes) * 60 + float(seconds)
    return value if value > 0 else None


_NICE = shutil.which("nice") if sys.platform != "win32" else None


def _run_ffmpeg(args, dst, label):
    """Run ffmpeg writing to a temp file next to dst; move it into place only when valid.
    One thread and a lower CPU priority: thumbnails must not starve playback or the UI."""
    root, ext = os.path.splitext(dst)
    tmp = f"{root}.{os.getpid()}.{threading.get_ident()}.part{ext}"
    cmd = [args[0], "-threads", "1", *args[1:], tmp]
    if _NICE:
        cmd = [_NICE, "-n", "10", *cmd]
    try:
        proc = subprocess.run(
            cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False,
            creationflags=creation_flags(), timeout=FFMPEG_TIMEOUT_S,
        )
        ok = os.path.isfile(tmp) and os.path.getsize(tmp) > MIN_JPEG_BYTES
        logger.debug("ffmpeg rc=%s ok=%s (%s)", proc.returncode, ok, label)
        if ok:
            os.replace(tmp, dst)
        return ok
    except (OSError, subprocess.SubprocessError) as exc:
        logger.debug("ffmpeg failed (%s): %r", label, exc)
        return False
    finally:
        if os.path.exists(tmp):
            try:
                os.unlink(tmp)
            except OSError:
                pass


def scale_filter(width):
    """Square the pixels first (anamorphic video would come out squashed), then fit the
    width; both sides stay even for the JPEG encoder. An unset sample aspect counts as 1."""
    return f"scale=trunc(iw*sar/2)*2:ih,setsar=1,scale='min(iw,{int(width)})':-2"


def extract_video_frame_ffmpeg(ffmpeg, ffprobe, src, dst, width):
    duration = probe_duration(ffprobe, src) if ffprobe else probe_duration_ffmpeg(ffmpeg, src)
    seeks = []
    if duration:
        seeks.append(max(0.3, min(duration * 0.12, 240.0)))
    seeks += [5.0, 0.0]
    vf = scale_filter(width)
    for seek_s in seeks:
        args = [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
                "-ss", f"{seek_s:.3f}", "-i", src, "-frames:v", "1",
                "-vf", vf, "-q:v", "4"]
        if _run_ffmpeg(args, dst, f"seek={seek_s:.3f} {src}"):
            return True
    return False


def extract_cover_ffmpeg(ffmpeg, src, dst, width):
    """Write an audio file's embedded cover (scaled to width) as JPEG."""
    vf = scale_filter(width)
    args = [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
            "-i", src, "-an", "-frames:v", "1", "-vf", vf, "-q:v", "4"]
    return _run_ffmpeg(args, dst, f"cover {src}")


def _cover_bytes_from_tags(tags):
    pictures = getattr(tags, "pictures", None)
    if pictures:
        return pictures[0].data
    if hasattr(tags, "getall"):
        frames = tags.getall("APIC")
        if frames:
            return min(frames, key=lambda f: getattr(f, "type", 0)).data
        blocks = tags.get("metadata_block_picture")
        if blocks:
            from mutagen.flac import Picture
            return Picture(base64.b64decode(blocks[0])).data
        return None
    if hasattr(tags, "get"):
        covr = tags.get("covr")
        if covr:
            return bytes(covr[0])
    return None


def cover_art_bytes(src):
    """Raw embedded cover image bytes of an audio file, or None."""
    try:
        import mutagen
    except ImportError:
        return None
    try:
        audio = mutagen.File(src)
    except Exception:
        logger.debug("mutagen could not read %s", src, exc_info=True)
        return None
    if audio is None or getattr(audio, "tags", None) is None:
        return None
    try:
        return _cover_bytes_from_tags(audio.tags) or None
    except Exception:
        logger.debug("cover art unreadable in %s", src, exc_info=True)
        return None
