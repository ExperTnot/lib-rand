import os
import sqlite3
import threading
from collections import namedtuple

MediaItem = namedtuple("MediaItem", ["id", "path", "title", "kind", "size", "mtime", "last_picked", "pick_count"])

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


class Library:
    def __init__(self, db_path):
        self._db_path = str(db_path)
        self._local = threading.local()
        self._write_lock = threading.Lock()

    def _conn(self):
        conn = getattr(self._local, "conn", None)
        if conn is None:
            os.makedirs(os.path.dirname(self._db_path), exist_ok=True)
            conn = sqlite3.connect(self._db_path, timeout=30.0)
            conn.execute("PRAGMA journal_mode=WAL")
            conn.execute("PRAGMA synchronous=NORMAL")
            conn.executescript(_SCHEMA)
            self._local.conn = conn
        return conn

    def raw_conn(self):
        return self._conn()

    def write_lock(self):
        return self._write_lock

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
        with self._write_lock:
            conn = self._conn()
            before = conn.total_changes
            conn.executemany(sql, rows)
            conn.commit()
            return conn.total_changes - before

    def reconcile(self, seen_paths):
        conn = self._conn()
        removed = 0
        with self._write_lock:
            conn.execute("CREATE TEMP TABLE IF NOT EXISTS seen(p TEXT PRIMARY KEY)")
            conn.execute("DELETE FROM seen")
            conn.executemany("INSERT OR IGNORE INTO seen(p) VALUES (?)", ((p,) for p in seen_paths))
            cur = conn.execute("DELETE FROM media WHERE path NOT IN (SELECT p FROM seen)")
            removed = cur.rowcount or 0
            conn.commit()
        return removed

    def total_count(self):
        cur = self._conn().execute("SELECT COUNT(*) FROM media")
        row = cur.fetchone()
        return row[0] if row else 0

    def kind_counts(self):
        cur = self._conn().execute("SELECT kind, COUNT(*) FROM media GROUP BY kind")
        return {kind: count for kind, count in cur.fetchall()}

    def pool(self, kinds):
        if not kinds:
            return []
        placeholders = ",".join("?" for _ in kinds)
        sql = f"SELECT id, path, title, kind, size, mtime, last_picked, pick_count FROM media WHERE kind IN ({placeholders})"
        cur = self._conn().execute(sql, tuple(kinds))
        return [MediaItem(*row) for row in cur.fetchall()]

    def existing_paths(self, paths):
        out = set()
        chunk = 400
        items = list(paths)
        for i in range(0, len(items), chunk):
            part = items[i:i + chunk]
            placeholders = ",".join("?" for _ in part)
            cur = self._conn().execute(
                f"SELECT path FROM media WHERE path IN ({placeholders})", tuple(part)
            )
            out.update(row[0] for row in cur.fetchall())
        return out

    def items_for_paths(self, paths):
        items = list(paths)
        if not items:
            return []
        found = {}
        for i in range(0, len(items), 400):
            part = items[i:i + 400]
            placeholders = ",".join("?" for _ in part)
            cur = self._conn().execute(
                f"SELECT id, path, title, kind, size, mtime, last_picked, pick_count FROM media "
                f"WHERE path IN ({placeholders})",
                tuple(part),
            )
            for row in cur.fetchall():
                found[row[1]] = MediaItem(*row)
        return [found[p] for p in items if p in found]

    def record_picks(self, ids, ts):
        if not ids:
            return
        with self._write_lock:
            conn = self._conn()
            conn.executemany(
                "UPDATE media SET last_picked = ?, pick_count = pick_count + 1 WHERE id = ?",
                [(ts, i) for i in ids],
            )
            conn.commit()

    def recent_pick_ranks(self, limit):
        cur = self._conn().execute(
            "SELECT id FROM media WHERE last_picked > 0 ORDER BY last_picked DESC LIMIT ?",
            (int(limit),),
        )
        return {row[0]: i for i, row in enumerate(cur.fetchall())}

    def remove_paths(self, paths):
        if not paths:
            return
        with self._write_lock:
            conn = self._conn()
            conn.executemany("DELETE FROM media WHERE path = ?", [(p,) for p in paths])
            conn.commit()


def parse_query(text):
    groups = []
    for raw_group in (text or "").split("|"):
        terms = raw_group.split()
        if terms:
            groups.append(terms)
    return groups


def _haystack(item_title, item_path, ignore_case):
    hay = f"{item_title} {item_path}"
    return hay.lower() if ignore_case else hay


def text_matches(item_title, item_path, query_groups, ignore_case):
    if not query_groups:
        return True
    for group in query_groups:
        hay = None
        for term in group:
            needle = term.lower() if ignore_case else term
            if hay is None:
                hay = _haystack(item_title, item_path, ignore_case)
            if needle not in hay:
                break
        else:
            return True
    return False
