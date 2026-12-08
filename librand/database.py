import logging
import os
import sqlite3
import threading
import time
from collections import namedtuple

logger = logging.getLogger(__name__)

MediaItem = namedtuple(
    "MediaItem",
    ["id", "path", "title", "kind", "size", "mtime", "last_picked", "pick_count"],
)

_SCHEMA = """
CREATE TABLE IF NOT EXISTS media (
    id INTEGER PRIMARY KEY,
    path TEXT UNIQUE NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    size INTEGER DEFAULT 0,
    mtime REAL DEFAULT 0,
    last_picked REAL DEFAULT 0,
    pick_count INTEGER DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_media_kind ON media(kind);
"""

_QUERY_CHUNK = 400

_ITEM_COLUMNS = "id, path, title, kind, size, mtime, last_picked, pick_count"


def _select_in(conn, base_sql, values):
    """Run base_sql with an 'IN (...)' clause over values, chunked to dodge the
    SQLite variable limit. Yields rows."""
    for start in range(0, len(values), _QUERY_CHUNK):
        chunk = values[start:start + _QUERY_CHUNK]
        placeholders = ",".join("?" * len(chunk))
        cur = conn.execute(base_sql + f" path IN ({placeholders})", tuple(chunk))
        yield from cur.fetchall()


class Library:
    def __init__(self, db_path):
        self._db_path = str(db_path)
        self._local = threading.local()
        self._write_lock = threading.Lock()
        self.version = 0  # bumped by every change to the set of items (caches compare it)

    def _conn(self):
        conn = getattr(self._local, "conn", None)
        if conn is None:
            os.makedirs(os.path.dirname(self._db_path), exist_ok=True)
            conn = sqlite3.connect(self._db_path, timeout=30.0)
            conn.execute("PRAGMA journal_mode=WAL")
            conn.execute("PRAGMA synchronous=NORMAL")
            conn.executescript(_SCHEMA)
            self._local.conn = conn
            logger.debug("Opened SQLite connection to %s", self._db_path)
        return conn

    # ------------------------------------------------------------- writing

    def upsert_many(self, rows):
        if not rows:
            return 0
        sql = """
            INSERT INTO media (path, kind, title, size, mtime)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT(path) DO UPDATE SET
                kind = excluded.kind,
                title = excluded.title,
                size = excluded.size,
                mtime = excluded.mtime
            WHERE media.size IS NOT excluded.size
               OR media.mtime IS NOT excluded.mtime
               OR media.kind IS NOT excluded.kind
        """
        started = time.perf_counter()
        with self._write_lock:
            conn = self._conn()
            before = conn.total_changes
            conn.executemany(sql, rows)
            conn.commit()
            changed = conn.total_changes - before
            if changed:
                self.version += 1
        logger.debug("upsert_many: %d rows, %d changed in %.1f ms", len(rows), changed,
                     (time.perf_counter() - started) * 1000)
        return changed

    def record_picks(self, ids, ts):
        with self._write_lock:
            conn = self._conn()
            conn.executemany(
                "UPDATE media SET last_picked = ?, pick_count = pick_count + 1 WHERE id = ?",
                [(ts, i) for i in ids],
            )
            conn.commit()
        logger.debug("record_picks: %d ids", len(ids))

    def remove_paths(self, paths):
        with self._write_lock:
            conn = self._conn()
            conn.executemany("DELETE FROM media WHERE path = ?", [(p,) for p in paths])
            conn.commit()
            self.version += 1
        logger.info("Removed %d path(s) from library", len(paths))

    def reset_karma(self):
        with self._write_lock:
            conn = self._conn()
            conn.execute("UPDATE media SET last_picked = 0, pick_count = 0")
            conn.commit()
        logger.info("Karma reset")

    def scan_begin(self):
        with self._write_lock:
            conn = self._conn()
            conn.execute("DROP TABLE IF EXISTS _scan_seen")
            conn.execute("CREATE TEMP TABLE _scan_seen(p TEXT PRIMARY KEY)")
            conn.commit()

    def scan_mark(self, paths):
        with self._write_lock:
            conn = self._conn()
            conn.execute("CREATE TEMP TABLE IF NOT EXISTS _scan_seen(p TEXT PRIMARY KEY)")
            conn.executemany(
                "INSERT OR IGNORE INTO _scan_seen(p) VALUES (?)", ((p,) for p in paths)
            )
            conn.commit()

    def scan_finish(self):
        with self._write_lock:
            conn = self._conn()
            cur = conn.execute("DELETE FROM media WHERE path NOT IN (SELECT p FROM _scan_seen)")
            removed = cur.rowcount or 0
            conn.execute("DROP TABLE IF EXISTS _scan_seen")
            conn.commit()
            if removed:
                self.version += 1
        logger.debug("scan_finish removed %d stale rows", removed)
        return removed

    # -------------------------------------------------------------- reading

    def total_count(self):
        return self._conn().execute("SELECT COUNT(*) FROM media").fetchone()[0]

    def kind_counts(self):
        cur = self._conn().execute("SELECT kind, COUNT(*) FROM media GROUP BY kind")
        return dict(cur.fetchall())

    def pool(self, kinds):
        if not kinds:
            return []
        placeholders = ",".join("?" * len(kinds))
        sql = f"SELECT {_ITEM_COLUMNS} FROM media WHERE kind IN ({placeholders})"
        started = time.perf_counter()
        items = [MediaItem(*row) for row in self._conn().execute(sql, tuple(kinds)).fetchall()]
        logger.debug("pool(%s): %d items in %.1f ms", list(kinds), len(items),
                     (time.perf_counter() - started) * 1000)
        return items

    def items_for_paths(self, paths):
        items = list(paths)
        if not items:
            return []
        sql = f"SELECT {_ITEM_COLUMNS} FROM media WHERE"
        started = time.perf_counter()
        by_path = {
            row[1]: MediaItem(*row)
            for row in _select_in(self._conn(), sql, items)
        }
        found = [by_path[p] for p in items if p in by_path]
        logger.debug("items_for_paths: %d requested, %d found in %.1f ms", len(items),
                     len(found), (time.perf_counter() - started) * 1000)
        return found

    def items_by_ids(self, ids):
        ids = [int(i) for i in ids]
        if not ids:
            return []
        placeholders = ",".join("?" * len(ids))
        sql = f"SELECT {_ITEM_COLUMNS} FROM media WHERE id IN ({placeholders})"
        by_id = {row[0]: MediaItem(*row) for row in self._conn().execute(sql, ids).fetchall()}
        return [by_id[i] for i in ids if i in by_id]

    def recent_pick_ranks(self, limit):
        sql = (
            "SELECT id FROM media WHERE last_picked > 0 "
            "ORDER BY last_picked DESC LIMIT ?"
        )
        rows = self._conn().execute(sql, (int(limit),)).fetchall()
        return {row[0]: rank for rank, row in enumerate(rows)}
