import os
import time

from PySide6.QtCore import QThread, Signal

from .constants import AUDIO_EXTS, VIDEO_EXTS


class ScanWorker(QThread):
    progressed = Signal(str)
    finished_scan = Signal(int, int, int, int)

    WRITE_CHUNK = 400
    SEEN_CHUNK = 2000
    PROGRESS_EVERY = 400

    def __init__(self, library, roots, parent=None):
        super().__init__(parent)
        self._library = library
        self._roots = [str(r) for r in roots]
        self._stop = False

    def stop(self):
        self._stop = True

    def run(self):
        started = time.time()
        conn = self._library.raw_conn()
        seen_rows = []
        write_rows = []
        processed = 0
        changed = 0

        def flush_seen():
            nonlocal seen_rows
            if seen_rows:
                with self._library.write_lock():
                    conn.execute("CREATE TEMP TABLE IF NOT EXISTS _scan_seen(p TEXT PRIMARY KEY)")
                    conn.executemany("INSERT OR IGNORE INTO _scan_seen(p) VALUES (?)", seen_rows)
                seen_rows = []

        def flush_write():
            nonlocal write_rows, changed
            if write_rows:
                changed += self._library.upsert_many(write_rows)
                write_rows = []

        with self._library.write_lock():
            conn.execute("DROP TABLE IF EXISTS _scan_seen")
            conn.execute("CREATE TEMP TABLE _scan_seen(p TEXT PRIMARY KEY)")
            conn.commit()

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
                    seen_rows.append((full,))
                    try:
                        st = os.stat(full)
                    except OSError:
                        continue
                    title = os.path.splitext(fname)[0]
                    write_rows.append((full, kind, title, st.st_size, st.st_mtime))
                    processed += 1
                    if len(write_rows) >= self.WRITE_CHUNK:
                        flush_write()
                    if len(seen_rows) >= self.SEEN_CHUNK:
                        flush_seen()
                    if processed % self.PROGRESS_EVERY == 0:
                        self.progressed.emit(f"Indexed {processed} files…")
        flush_seen()
        flush_write()

        removed = 0
        total = -1
        if not self._stop:
            self.progressed.emit("Removing stale entries…")
            with self._library.write_lock():
                cur = conn.execute("DELETE FROM media WHERE path NOT IN (SELECT p FROM _scan_seen)")
                removed = cur.rowcount or 0
                conn.execute("DROP TABLE IF EXISTS _scan_seen")
                conn.commit()
            total = self._library.total_count()

        elapsed = time.time() - started
        self.progressed.emit(
            f"Scan finished in {elapsed:.1f}s — {processed} files found, "
            f"{changed} updated, {removed} removed"
        )
        self.finished_scan.emit(processed, changed, removed, total)
