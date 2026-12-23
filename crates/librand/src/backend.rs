//! Everything that touches the database and the files of the data folder. All of it
//! blocks; the interface calls it through [`crate::jobs::Jobs`].

use std::{fs, io, path::PathBuf, sync::Arc};

use librand_core::{
    Batch, Filters, History, Kind, Library, LibraryError, MediaItem, Query, SettingsStore,
    StoreError,
    compat::{JsonStyle, to_json},
    roll,
    store::atomic_write,
    unix_now,
};
use parking_lot::Mutex;
use serde_json::Value;

/// All items of some kinds, as of a version of the library.
struct Pool {
    version: u64,
    kinds: Vec<Kind>,
    items: Arc<Vec<MediaItem>>,
}

pub struct Backend {
    pub library: Arc<Library>,
    pub settings: Arc<SettingsStore>,
    history: Mutex<History>,
    pool: Mutex<Option<Pool>>,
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
            pool: Mutex::default(),
            feed_file,
        }
    }

    fn forget_pool(&self) {
        *self.pool.lock() = None;
    }

    fn kind_pool(&self, kinds: Vec<Kind>) -> Result<Arc<Vec<MediaItem>>, LibraryError> {
        let version = self.library.version();
        let mut cached = self.pool.lock();
        if let Some(pool) = &*cached
            && pool.version == version
            && pool.kinds == kinds
        {
            return Ok(Arc::clone(&pool.items));
        }
        let items = Arc::new(self.library.pool(&kinds)?);
        *cached = Some(Pool {
            version,
            kinds,
            items: Arc::clone(&items),
        });
        Ok(items)
    }

    /// The items the filters let through.
    pub fn pool(&self, filters: &Filters) -> Result<Vec<MediaItem>, LibraryError> {
        let items = self.kind_pool(filters.kinds())?;
        let query = Query::parse(&filters.query, filters.case());
        let wanted = |item: &&MediaItem| query.is_empty() || query.matches(&item.title, &item.path);
        Ok(items.iter().filter(wanted).cloned().collect())
    }

    pub fn counts(&self, filters: &Filters) -> Result<Counts, LibraryError> {
        let total = self.library.total_count()?;
        let query = Query::parse(&filters.query, filters.case());
        let kinds = filters.kinds();
        let matched = if !query.is_empty() {
            let items = self.kind_pool(kinds)?;
            let matching = items
                .iter()
                .filter(|item| query.matches(&item.title, &item.path));
            u64::try_from(matching.count()).unwrap_or(u64::MAX)
        } else if kinds.len() == Kind::ALL.len() {
            total
        } else {
            let counts = self.library.kind_counts()?;
            kinds.iter().filter_map(|kind| counts.get(kind)).sum()
        };
        Ok(Counts { total, matched })
    }

    /// Rolls the dice and adds the roll to the history.
    pub fn roll(
        &self,
        filters: &Filters,
        (rows, cols): (u32, u32),
    ) -> Result<RollOutcome, LibraryError> {
        let pool = self.pool(filters)?;
        let rolled = roll::roll(
            &self.library,
            &self.settings,
            &pool,
            (rows, cols),
            filters,
            unix_now(),
            &mut rand::rng(),
        )?;
        let Some(rolled) = rolled else {
            return Ok(RollOutcome::NoMatch(self.library.total_count()?));
        };
        tracing::info!(
            pool = pool.len(),
            picks = rolled.picks.len(),
            rows,
            cols,
            "Rolled"
        );
        self.forget_pool(); // the picks change the weights
        let batch = Batch {
            paths: rolled
                .picks
                .iter()
                .map(|item| item.path.to_string())
                .collect(),
            rows,
            cols,
            info: rolled.info,
        };
        log_failure(self.history.lock().append(batch.clone()));
        Ok(RollOutcome::Rolled(Box::new(batch), rolled.picks))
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
        self.library.reset_karma()?;
        self.forget_pool();
        Ok(())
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
    use librand_core::library::FoundFile;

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
