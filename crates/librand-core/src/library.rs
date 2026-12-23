//! The media index (`library.db`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OpenFlags, Params, Row, ToSql, params};
use serde::Serialize;
use serde_json::{Value, json};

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

/// What [`MediaItem::from_row`] reads. `json_each` has an `id` and a `path` as well.
const COLUMNS: &str = "media.id, media.path, title, kind, size, mtime, last_picked, pick_count";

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

/// Runs `delete` once per database: older versions also noted failures that say nothing
/// about the file, such as those of a drive that was not there.
pub(crate) fn forget_old_failures(conn: &Connection, delete: &str) -> rusqlite::Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == 0 {
        conn.execute(delete, [])?;
        conn.pragma_update(None, "user_version", 1)?;
    }
    Ok(())
}

/// The index of media files with their pick statistics. Shared between threads; reads do
/// not wait for writes.
#[derive(Debug)]
pub struct Library {
    writer: Mutex<Connection>,
    reader: Mutex<Connection>,
    /// All items, so that searches and rolls do not read a big library each time.
    cache: Mutex<Option<Cache>>,
    version: AtomicU64,
}

#[derive(Debug)]
struct Cache {
    version: u64,
    items: Arc<[MediaItem]>,
    last_used: Instant,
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
            cache: Mutex::default(),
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

    /// Every item with its current pick statistics, in the order of their ids. They stay
    /// in memory until [`Library::forget_if_idle`].
    pub fn items(&self) -> Result<Arc<[MediaItem]>> {
        // Held while reading, so that several threads read only once.
        let mut cache = self.cache.lock();
        // Asked before reading: a change meanwhile only means reading again next time.
        let version = self.version();
        if let Some(cache) = cache.as_mut().filter(|cache| cache.version == version) {
            cache.last_used = Instant::now();
            return Ok(Arc::clone(&cache.items));
        }
        *cache = None;
        let items: Arc<[MediaItem]> = self.read_items()?.into();
        *cache = Some(Cache {
            version,
            items: Arc::clone(&items),
            last_used: Instant::now(),
        });
        Ok(items)
    }

    /// Frees the memory of [`Library::items`] when nobody asked for them for `idle`.
    /// Returns whether there was anything to free.
    pub fn forget_if_idle(&self, idle: Duration) -> bool {
        let mut cache = self.cache.lock();
        cache
            .take_if(|cache| cache.last_used.elapsed() > idle)
            .is_some()
    }

    /// Every item, straight from the database.
    pub(crate) fn read_items(&self) -> Result<Vec<MediaItem>> {
        let started = Instant::now();
        let sql = format!("SELECT {COLUMNS} FROM media ORDER BY id");
        let items = select(&self.reader.lock(), &sql, [])?;
        tracing::debug!(count = items.len(), elapsed = ?started.elapsed(), "read all items");
        Ok(items)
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
        for file in files {
            changed += tx.prepare_cached(UPSERT)?.execute(params![
                file.path, file.kind, file.title, file.size, file.mtime
            ])?;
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
        // Held throughout: items read in between would count these picks twice.
        let mut cache = self.cache.lock();
        let mut conn = self.writer.lock();
        let tx = conn.transaction()?;
        for id in ids {
            tx.prepare_cached(
                "UPDATE media SET last_picked = ?, pick_count = pick_count + 1 WHERE id = ?",
            )?
            .execute(params![now, id])?;
        }
        tx.commit()?;
        if let Some(cache) = &mut *cache {
            let items = Arc::make_mut(&mut cache.items);
            for id in ids {
                if let Ok(at) = items.binary_search_by_key(id, |item| item.id) {
                    items[at].last_picked = now;
                    items[at].pick_count += 1;
                }
            }
        }
        tracing::debug!(count = ids.len(), "recorded picks");
        Ok(())
    }

    /// Removes files from the index (not from disk).
    pub fn remove_paths(&self, paths: &[impl AsRef<str>]) -> Result<()> {
        let mut conn = self.writer.lock();
        let tx = conn.transaction()?;
        for path in paths {
            tx.prepare_cached("DELETE FROM media WHERE path = ?")?
                .execute([path.as_ref()])?;
        }
        tx.commit()?;
        self.bump();
        tracing::info!(count = paths.len(), "removed paths from the library");
        Ok(())
    }

    /// Forgets all pick statistics.
    pub fn reset_karma(&self) -> Result<()> {
        let mut cache = self.cache.lock();
        self.writer
            .lock()
            .execute("UPDATE media SET last_picked = 0, pick_count = 0", [])?;
        *cache = None;
        tracing::info!("karma reset");
        Ok(())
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

    /// The items stored for `paths`, in that order; unknown paths are left out.
    pub fn items_for_paths(&self, paths: &[impl AsRef<str>]) -> Result<Vec<MediaItem>> {
        let paths: Vec<&str> = paths.iter().map(AsRef::as_ref).collect();
        self.look_up("path", &json!(paths))
    }

    /// The items with `ids`, in that order; unknown ids are left out.
    pub fn items_by_ids(&self, ids: &[i64]) -> Result<Vec<MediaItem>> {
        self.look_up("id", &json!(ids))
    }

    /// The items whose `column` is in the JSON list `wanted`, in the order of the list.
    fn look_up(&self, column: &str, wanted: &Value) -> Result<Vec<MediaItem>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM json_each(?) AS wanted
             CROSS JOIN media ON media.{column} = wanted.value ORDER BY wanted.key"
        );
        Ok(select(&self.reader.lock(), &sql, [wanted.to_string()])?)
    }
}

fn count(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    row.get(column).map(i64::unsigned_abs)
}

fn select(conn: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<Vec<MediaItem>> {
    conn.prepare_cached(sql)?
        .query_map(params, MediaItem::from_row)?
        .collect()
}
