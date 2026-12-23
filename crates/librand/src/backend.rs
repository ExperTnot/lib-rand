//! Everything that touches the database and the files of the data folder. All of it
//! blocks; the interface calls it through [`crate::jobs::Jobs`].

use std::{fs, io, path::PathBuf, sync::Arc};

use librand_core::{
    Batch, Filters, History, Library, LibraryError, MediaItem, Roll, SettingsStore, StoreError,
    compat::{JsonStyle, to_json},
    roll,
    store::atomic_write,
    unix_now,
};
use parking_lot::Mutex;
use serde_json::Value;

pub struct Backend {
    pub library: Arc<Library>,
    pub settings: Arc<SettingsStore>,
    history: Mutex<History>,
    feed_file: PathBuf,
}

/// How many items the library has, and how many of them the filters let through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: u64,
    pub matched: u64,
}

#[derive(Debug)]
pub enum RollOutcome {
    /// The roll, already added to the history, and its items.
    Rolled(Box<Batch>, Vec<MediaItem>),
    /// Nothing to pick from; the library has this many items.
    NoMatch(u64),
}

impl Backend {
    #[must_use]
    pub fn new(
        library: Arc<Library>,
        settings: Arc<SettingsStore>,
        history: History,
        feed_file: PathBuf,
    ) -> Self {
        Self {
            library,
            settings,
            history: Mutex::new(history),

            feed_file,
        }
    }

    /// The items the filters let through.
    pub fn pool(&self, filters: &Filters) -> Result<Vec<MediaItem>, LibraryError> {
        Ok(filters.pool(&self.library)?.to_vec())
    }

    pub fn counts(&self, filters: &Filters) -> Result<Counts, LibraryError> {
        Ok(Counts {
            total: self.library.total_count()?,
            matched: filters.count(&self.library)?,
        })
    }

    /// Rolls the dice and adds the roll to the history.
    pub fn roll(&self, filters: &Filters, preset: (u32, u32)) -> Result<RollOutcome, LibraryError> {
        let rolled = roll::roll(
            &self.library,
            &self.settings,
            filters,
            preset,
            unix_now(),
            &mut rand::rng(),
        )?;
        let Some(Roll { picks, batch }) = rolled else {
            return Ok(RollOutcome::NoMatch(self.library.total_count()?));
        };
        log_failure(self.history.lock().append(batch.clone()));
        Ok(RollOutcome::Rolled(Box::new(batch), picks))
    }

    #[must_use]
    pub fn batches(&self) -> Vec<Batch> {
        self.history.lock().batches().to_vec()
    }

    pub fn set_batch_layout(&self, index: usize, (rows, cols): (u32, u32)) {
        log_failure(self.history.lock().set_batch_layout(index, rows, cols));
    }

    pub fn clear_history(&self) {
        log_failure(self.history.lock().clear());
    }

    pub fn reset_karma(&self) -> Result<(), LibraryError> {
        self.library.reset_karma()
    }

    /// The remembered feed, if there is a readable one.
    #[must_use]
    pub fn load_feed(&self) -> Option<Value> {
        serde_json::from_slice(&fs::read(&self.feed_file).ok()?).ok()
    }

    pub fn save_feed(&self, feed: &Value) {
        let text = to_json(feed, JsonStyle::Pretty);
        if let Err(error) = atomic_write(&self.feed_file, text.as_bytes()) {
            tracing::warn!(%error, "Could not save the feed position");
        }
    }

    pub fn forget_feed(&self) {
        match fs::remove_file(&self.feed_file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(%error, "Could not remove the remembered feed");
            }
            _ => {}
        }
    }
}

fn log_failure<T>(result: Result<T, StoreError>) {
    if let Err(error) = result {
        tracing::warn!(%error, "Could not save the roll history");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librand_core::{Kind, library::FoundFile};

    fn backend(count: u32) -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library.db")).unwrap();
        let files: Vec<_> = (0..count)
            .map(|number| FoundFile {
                path: format!("/media/Clip {number}.mp4"),
                kind: if number % 4 == 0 {
                    Kind::Audio
                } else {
                    Kind::Video
                },
                title: format!("Clip {number}.mp4"),
                size: 1000,
                mtime: 1.0,
            })
            .collect();
        library.upsert_many(&files).unwrap();
        let backend = Backend::new(
            Arc::new(library),
            Arc::new(SettingsStore::open(dir.path().join("settings.json"))),
            History::open(dir.path().join("history.json")),
            dir.path().join("feed.json"),
        );
        (dir, backend)
    }

    #[test]
    fn counts_follow_the_filters() {
        let (_dir, backend) = backend(20);
        let mut filters = Filters::default();
        let counts = |filters: &Filters| backend.counts(filters).unwrap();
        assert_eq!(
            counts(&filters),
            Counts {
                total: 20,
                matched: 20
            }
        );
        filters.video = false;
        assert_eq!(counts(&filters).matched, 5);
        filters.query = "clip 1".into();
        assert_eq!(counts(&filters).matched, 2); // 12 and 16
        filters.ignore_case = false;
        assert_eq!(counts(&filters).matched, 0);
    }

    #[test]
    fn a_roll_lands_in_the_history() {
        let (_dir, backend) = backend(20);
        let RollOutcome::Rolled(batch, items) = backend.roll(&Filters::default(), (2, 3)).unwrap()
        else {
            panic!("nothing rolled");
        };
        assert_eq!(items.len(), 6);
        assert_eq!(backend.batches(), [*batch]);
        let filters = Filters {
            query: "nothing".into(),
            ..Filters::default()
        };
        assert!(matches!(
            backend.roll(&filters, (2, 3)).unwrap(),
            RollOutcome::NoMatch(20)
        ));
    }

    #[test]
    fn the_pool_cache_follows_the_library() {
        let (_dir, backend) = backend(20);
        assert_eq!(backend.pool(&Filters::default()).unwrap().len(), 20);
        backend
            .library
            .remove_paths(&["/media/Clip 1.mp4"])
            .unwrap();
        assert_eq!(backend.pool(&Filters::default()).unwrap().len(), 19);
    }
}
