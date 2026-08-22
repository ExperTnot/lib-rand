import os
import time

from PySide6.QtCore import QThread, Signal

from .constants import AUDIO_EXTS, VIDEO_EXTS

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

    def run(self):
        started = time.time()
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
                continue
            self.progressed.emit(f"Scanning {root}")
            for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
                if self._stop:
                    break
                dirnames[:] = [d for d in dirnames if not d.startswith(".")]
                for fname in filenames:
                    if self._stop:
                        break
                    ext = os.path.splitext(fname)[1].lower()
                    if ext in VIDEO_EXTS:
                        kind = "video"
                    elif ext in AUDIO_EXTS:
                        kind = "audio"
                    else:
                        continue
                    full = os.path.normpath(os.path.join(dirpath, fname))
                    seen_chunk.append(full)
                    try:
                        st = os.stat(full)
                    except OSError:
                        continue
                    write_chunk.append(
                        (full, kind, os.path.splitext(fname)[0], st.st_size, st.st_mtime)
                    )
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
        self.progressed.emit(
            f"Scan finished in {elapsed:.1f}s — {processed} files found, "
            f"{changed} updated, {removed} removed"
        )
        self.finished_scan.emit(processed, changed, removed, total)
