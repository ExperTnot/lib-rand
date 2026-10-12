import logging
import os
import time

from PySide6.QtCore import QThread, Signal

from .constants import AUDIO_EXTS, VIDEO_EXTS

logger = logging.getLogger(__name__)

WRITE_CHUNK = 400
SEEN_CHUNK = 2000
PROGRESS_EVERY = 400


class ScanWorker(QThread):
    progressed = Signal(str)
    finished_scan = Signal(int, int, int, int)

    def __init__(self, library, roots, parent=None):
        super().__init__(parent)
        self._library = library
        self._roots = [str(r) for r in roots]
        self._stop = False

    def stop(self):
        self._stop = True

    def _walk(self, root):
        """Yield (name, full_path, kind, stat_or_None) for media files below root."""
        stack = [root]
        while stack and not self._stop:
            dirpath = stack.pop()
            try:
                it = os.scandir(dirpath)
            except OSError as exc:
                logger.warning("Cannot read directory %s: %r", dirpath, exc)
                continue
            with it:
                while not self._stop:
                    try:
                        entry = next(it)
                    except StopIteration:
                        break
                    except OSError as exc:
                        logger.warning("Error while listing %s: %r", dirpath, exc)
                        break
                    try:
                        is_dir = entry.is_dir()
                        is_link = entry.is_symlink()
                    except OSError:
                        is_dir = is_link = False
                    name = entry.name
                    if is_dir:
                        if not is_link and not name.startswith("."):
                            stack.append(entry.path)
                        continue
                    ext = os.path.splitext(name)[1].lower()
                    if ext in VIDEO_EXTS:
                        kind = "video"
                    elif ext in AUDIO_EXTS:
                        kind = "audio"
                    else:
                        continue
                    full = os.path.normpath(entry.path)
                    try:
                        st = entry.stat()
                    except OSError:
                        logger.warning("Cannot stat %s", full, exc_info=True)
                        st = None
                    yield name, full, kind, st

    def run(self):
        started = time.time()
        logger.info("Scan started, roots: %s", self._roots)
        self._library.scan_begin()
        seen_chunk = []
        write_chunk = []
        processed = 0
        changed = 0

        def flush_seen():
            if seen_chunk:
                self._library.scan_mark(seen_chunk)
                seen_chunk.clear()

        def flush_write():
            nonlocal changed
            if write_chunk:
                changed += self._library.upsert_many(write_chunk)
                write_chunk.clear()

        for root in self._roots:
            if self._stop:
                break
            root = os.path.normpath(root)
            if not os.path.isdir(root):
                logger.warning("Scan root is not a directory, skipping: %s", root)
                continue
            logger.debug("Scanning root %s", root)
            self.progressed.emit(f"Scanning {root}")
            for fname, full, kind, st in self._walk(root):
                seen_chunk.append(full)
                if st is None:
                    continue
                title = os.path.splitext(fname)[0]
                write_chunk.append((full, kind, title, st.st_size, st.st_mtime))
                processed += 1
                if len(write_chunk) >= WRITE_CHUNK:
                    flush_write()
                if len(seen_chunk) >= SEEN_CHUNK:
                    flush_seen()
                if processed % PROGRESS_EVERY == 0:
                    self.progressed.emit(f"Indexed {processed} files…")

        flush_seen()
        flush_write()
        removed = 0
        total = -1
        if not self._stop:
            self.progressed.emit("Removing stale entries…")
            removed = self._library.scan_finish()
            total = self._library.total_count()

        elapsed = time.time() - started
        logger.info(
            "Scan %s in %.2fs: %d files, %d updated, %d removed, library total %d",
            "stopped" if self._stop else "finished", elapsed, processed, changed, removed, total,
        )
        self.progressed.emit(
            f"Scan finished in {elapsed:.1f}s — {processed} files found, "
            f"{changed} updated, {removed} removed"
        )
        self.finished_scan.emit(processed, changed, removed, total)
