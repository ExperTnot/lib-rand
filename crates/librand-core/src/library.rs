//! The media index (`library.db`).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, MutexGuard};
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OpenFlags, Row, ToSql, params, params_from_iter};
use serde::Serialize;

/// How long a statement waits for another process that holds the database.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(30);

const SCHEMA: &str = "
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
";

const UPSERT: &str = "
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
";

const SELECT_ITEMS: &str =
    "SELECT id, path, title, kind, size, mtime, last_picked, pick_count FROM media";

/// Values per `IN (...)` list, well below SQLite's variable limit.
const QUERY_CHUNK: usize = 400;

/// What a media file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Video,
    Audio,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Video, Self::Audio];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }
}

impl FromSql for Kind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "video" => Ok(Self::Video),
            "audio" => Ok(Self::Audio),
            other => Err(FromSqlError::Other(
                format!("unknown media kind {other:?}").into(),
            )),
        }
    }
}

impl ToSql for Kind {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        self.as_str().to_sql(target)
    }
}

/// One indexed file. Cheap to clone.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaItem {
    pub id: i64,
    pub path: Arc<str>,
    pub title: Arc<str>,
    pub kind: Kind,
    pub size: i64,
    /// Modification time in Unix seconds, see [`crate::media::timestamp`].
    pub mtime: f64,
    /// Unix seconds, 0 when never picked.
    pub last_picked: f64,
    pub pick_count: i64,
}

impl MediaItem {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            path: row.get(1)?,
            title: row.get(2)?,
            kind: row.get(3)?,
            size: row.get(4)?,
            mtime: row.get(5)?,
            last_picked: row.get(6)?,
            pick_count: row.get(7)?,
        })
    }
}

/// A file found on disk, as passed to [`Library::upsert_many`].
#[derive(Clone, Debug, PartialEq)]
pub struct FoundFile {
    pub path: String,
    pub kind: Kind,
    pub title: String,
    pub size: i64,
    pub mtime: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("could not create the folder {}", path.display())]
    Folder {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("library database error")]
    Database(#[from] rusqlite::Error),
}

type Result<T> = std::result::Result<T, LibraryError>;

/// Opens a database file the way every lib-rand database is opened.
pub(crate) fn open_database(path: &Path) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    // The container image has no writable folder for temporary files.
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(conn)
}

/// The index of media files with their pick statistics. Shared between threads; reads do
/// not wait for writes.
#[derive(Debug)]
pub struct Library {
    writer: Mutex<Connection>,
    reader: Mutex<Connection>,
    scanning: Mutex<()>,
    version: AtomicU64,
}

impl Library {
    /// Opens the database, creating it and its folder when missing.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|source| LibraryError::Folder {
                path: folder.to_owned(),
                source,
            })?;
        }
        let writer = open_database(path)?;
        writer.execute_batch(SCHEMA)?;
        let reader = open_database(path)?;
        tracing::debug!(path = %path.display(), "opened library");
        Ok(Self {
            writer: Mutex::new(writer),
            reader: Mutex::new(reader),
            scanning: Mutex::new(()),
            version: AtomicU64::new(0),
        })
    }

    /// Changes whenever the set of items does; caches compare it.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    fn bump(&self) {
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    /// Adds new files and updates those whose size, time or kind differ; pick statistics
    /// are kept. Returns the number of rows written.
    pub fn upsert_many(&self, files: &[FoundFile]) -> Result<usize> {
        if files.is_empty() {
            return Ok(0);
        }
        let started = Instant::now();
        let mut conn = self.writer.lock();
        let tx = conn.transaction()?;
        let mut changed = 0;
        {
            let mut stmt = tx.prepare_cached(UPSERT)?;
            for file in files {
                changed += stmt.execute(params![
                    file.path, file.kind, file.title, file.size, file.mtime
                ])?;
            }
        }
        tx.commit()?;
        if changed > 0 {
            self.bump();
        }
        tracing::debug!(rows = files.len(), changed, elapsed = ?started.elapsed(), "upsert");
        Ok(changed)
    }

    /// Marks `ids` as picked at `now` (Unix seconds).
    pub fn record_picks(&self, ids: &[i64], now: f64) -> Result<()> {
        let mut conn = self.writer.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "UPDATE media SET last_picked = ?, pick_count = pick_count + 1 WHERE id = ?",
            )?;
            for id in ids {
                stmt.execute(params![now, id])?;
            }
        }
        tx.commit()?;
        tracing::debug!(count = ids.len(), "recorded picks");
        Ok(())
    }

    /// Removes files from the index (not from disk).
    pub fn remove_paths(&self, paths: &[impl AsRef<str>]) -> Result<()> {
        let mut conn = self.writer.lock();
        let tx = conn.transaction()?;
        for path in paths {
            tx.execute("DELETE FROM media WHERE path = ?", [path.as_ref()])?;
        }
        tx.commit()?;
        self.bump();
        tracing::info!(count = paths.len(), "removed paths from the library");
        Ok(())
    }

    /// Forgets all pick statistics.
    pub fn reset_karma(&self) -> Result<()> {
        self.writer
            .lock()
            .execute("UPDATE media SET last_picked = 0, pick_count = 0", [])?;
        tracing::info!("karma reset");
        Ok(())
    }

    /// Starts collecting the paths seen by a scan. Waits while another scan is running.
    pub fn begin_scan(&self) -> Result<SeenPaths<'_>> {
        let guard = self.scanning.lock();
        self.writer.lock().execute_batch(
            "DROP TABLE IF EXISTS temp._scan_seen;
             CREATE TEMP TABLE _scan_seen(p TEXT PRIMARY KEY);",
        )?;
        Ok(SeenPaths {
            library: self,
            _guard: guard,
        })
    }

    pub fn total_count(&self) -> Result<u64> {
        let conn = self.reader.lock();
        Ok(conn.query_row("SELECT COUNT(*) FROM media", [], |row| count(row, 0))?)
    }

    /// Number of items of each kind; kinds without items are left out.
    pub fn kind_counts(&self) -> Result<BTreeMap<Kind, u64>> {
        let conn = self.reader.lock();
        let mut stmt = conn.prepare_cached("SELECT kind, COUNT(*) FROM media GROUP BY kind")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, count(row, 1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every item of the given kinds.
    pub fn pool(&self, kinds: &[Kind]) -> Result<Vec<MediaItem>> {
        if kinds.is_empty() {
            return Ok(Vec::new());
        }
        let started = Instant::now();
        let items = select_items(&self.reader.lock(), "kind", kinds)?;
        tracing::debug!(?kinds, count = items.len(), elapsed = ?started.elapsed(), "pool");
        Ok(items)
    }

    /// The items stored for `paths`, in that order; unknown paths are left out.
    pub fn items_for_paths(&self, paths: &[impl AsRef<str>]) -> Result<Vec<MediaItem>> {
        let paths: Vec<&str> = paths.iter().map(AsRef::as_ref).collect();
        let items = select_items(&self.reader.lock(), "path", &paths)?;
        let by_path: HashMap<&str, &MediaItem> =
            items.iter().map(|item| (&*item.path, item)).collect();
        Ok(paths
            .iter()
            .filter_map(|path| by_path.get(path).copied().cloned())
            .collect())
    }

    /// The items with `ids`, in that order; unknown ids are left out.
    pub fn items_by_ids(&self, ids: &[i64]) -> Result<Vec<MediaItem>> {
        let items = select_items(&self.reader.lock(), "id", ids)?;
        let by_id: HashMap<i64, &MediaItem> = items.iter().map(|item| (item.id, item)).collect();
        Ok(ids
            .iter()
            .filter_map(|id| by_id.get(id).copied().cloned())
            .collect())
    }

    /// Ids of the `limit` most recent picks with their rank, 0 being the latest.
    pub fn recent_pick_ranks(&self, limit: u32) -> Result<HashMap<i64, u32>> {
        let conn = self.reader.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM media WHERE last_picked > 0 ORDER BY last_picked DESC LIMIT ?",
        )?;
        let ids = stmt.query_map([limit], |row| row.get(0))?;
        ids.zip(0..).map(|(id, rank)| Ok((id?, rank))).collect()
    }
}

fn count(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    row.get(column).map(i64::unsigned_abs)
}

fn select_items(
    conn: &Connection,
    column: &str,
    values: &[impl ToSql],
) -> rusqlite::Result<Vec<MediaItem>> {
    let mut items = Vec::new();
    for chunk in values.chunks(QUERY_CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let mut stmt = conn.prepare(&format!("{SELECT_ITEMS} WHERE {column} IN ({marks})"))?;
        for item in stmt.query_map(params_from_iter(chunk), MediaItem::from_row)? {
            items.push(item?);
        }
    }
    Ok(items)
}

/// The paths a running scan has seen. Dropping it without [`SeenPaths::remove_unseen`]
/// leaves the index as it is.
#[derive(Debug)]
pub struct SeenPaths<'a> {
    library: &'a Library,
    _guard: MutexGuard<'a, ()>,
}

impl SeenPaths<'_> {
    pub fn mark(&self, paths: &[String]) -> Result<()> {
        let mut conn = self.library.writer.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare_cached("INSERT OR IGNORE INTO temp._scan_seen(p) VALUES (?)")?;
            for path in paths {
                stmt.execute([path])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Drops every indexed file that was not marked. Returns how many were removed.
    pub fn remove_unseen(self) -> Result<usize> {
        let removed = self.library.writer.lock().execute(
            "DELETE FROM media WHERE path NOT IN (SELECT p FROM temp._scan_seen)",
            [],
        )?;
        if removed > 0 {
            self.library.bump();
        }
        tracing::debug!(removed, "dropped stale entries");
        Ok(removed)
    }
}

impl Drop for SeenPaths<'_> {
    fn drop(&mut self) {
        let conn = self.library.writer.lock();
        if let Err(error) = conn.execute_batch("DROP TABLE IF EXISTS temp._scan_seen") {
            tracing::warn!(%error, "could not discard the scan's path list");
        }
    }
}
