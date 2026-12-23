//! How long the media files play, kept so that each file is read only once.

use std::io;
use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use crate::library::{Kind, MediaItem, forget_old_failures, open_database};
use crate::media::{Tools, audio_duration, probe_duration, probe_duration_ffmpeg};

const FORGET_FAILURES: &str = "DELETE FROM lengths WHERE seconds <= 0";

/// Seconds by [`ratio_key`](crate::media::ratio_key); 0 for a file that does not tell.
#[derive(Debug)]
pub(crate) struct LengthStore {
    conn: Mutex<Connection>,
}

impl LengthStore {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = open_database(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS lengths (key TEXT PRIMARY KEY, seconds REAL NOT NULL)",
        )?;
        forget_old_failures(&conn, FORGET_FAILURES)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn get(&self, key: &str) -> rusqlite::Result<Option<f64>> {
        self.conn
            .lock()
            .prepare_cached("SELECT seconds FROM lengths WHERE key = ?")?
            .query_row([key], |row| row.get(0))
            .optional()
    }

    /// The length for each of `keys`, as far as it is known.
    pub fn get_many(&self, keys: &[String]) -> rusqlite::Result<Vec<Option<f64>>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT seconds FROM json_each(?) AS wanted
             LEFT JOIN lengths ON lengths.key = wanted.value ORDER BY wanted.key",
        )?;
        let lengths = stmt.query_map([json!(keys).to_string()], |row| row.get(0))?;
        lengths.collect()
    }

    pub fn put(&self, key: &str, seconds: f64) -> rusqlite::Result<()> {
        self.conn.lock().execute(
            "INSERT OR REPLACE INTO lengths VALUES (?, ?)",
            params![key, seconds],
        )?;
        Ok(())
    }

    pub fn forget_failures(&self) -> rusqlite::Result<()> {
        self.conn.lock().execute(FORGET_FAILURES, [])?;
        Ok(())
    }
}

/// Reads the length from the file itself; `None` when it does not tell. Videos need one of
/// the tools.
pub(crate) fn read_length(item: &MediaItem, (ffmpeg, ffprobe): &Tools) -> io::Result<Option<f64>> {
    let path = &*item.path;
    let own = match item.kind {
        Kind::Audio => audio_duration(Path::new(path)),
        Kind::Video => None,
    };
    match (own, ffprobe, ffmpeg) {
        (Some(own), ..) => Ok(Some(own)),
        (None, Some(ffprobe), _) => probe_duration(ffprobe, path),
        (None, None, Some(ffmpeg)) => probe_duration_ffmpeg(ffmpeg, path),
        (None, None, None) => Err(no_tool()),
    }
}

/// Without ffmpeg nothing is known about a video.
pub(crate) fn no_tool() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "ffmpeg is missing")
}
