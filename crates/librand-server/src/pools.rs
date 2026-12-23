//! The library's items in memory, so that searches, rolls and new feeds do not read a big
//! library from the disk each time.

use std::collections::{HashMap, VecDeque};
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use librand_core::{FeedOrder, Filters, Kind, Library, LibraryError, MediaItem, Query};
use parking_lot::Mutex;

/// Shuffles kept (seed and filters), so paging never sorts the library again.
const FEED_ORDERS_KEPT: usize = 4;
/// Everything is dropped when nobody asked for this long.
pub const KEEP_IDLE: Duration = Duration::from_secs(10 * 60);

type Items = Arc<[MediaItem]>;

pub struct Pools {
    library: Arc<Library>,
    /// All items, as of a version of the library.
    items: Mutex<Option<(u64, Items)>>,
    feeds: Mutex<VecDeque<(FeedKey, FeedOrder)>>,
    last_used: Mutex<Instant>,
}

#[derive(PartialEq)]
struct FeedKey {
    seed: String,
    filters: Filters,
    library_version: u64,
}

impl Pools {
    #[must_use]
    pub fn new(library: Arc<Library>) -> Self {
        Self {
            library,
            items: Mutex::default(),
            feeds: Mutex::default(),
            last_used: Mutex::new(Instant::now()),
        }
    }

    fn all(&self) -> Result<Items, LibraryError> {
        *self.last_used.lock() = Instant::now();
        // Held while reading, so that several requests read only once.
        let mut cache = self.items.lock();
        // Asked before reading: a change meanwhile only means reading again next time.
        let version = self.library.version();
        if let Some((known, items)) = &*cache
            && *known == version
        {
            return Ok(Arc::clone(items));
        }
        *cache = None;
        let items: Items = self.library.pool(&Kind::ALL)?.into();
        *cache = Some((version, Arc::clone(&items)));
        Ok(items)
    }

    /// The items that the filters let through.
    pub fn filtered(&self, filters: &Filters) -> Result<Items, LibraryError> {
        let items = self.all()?;
        let query = Query::parse(&filters.query, filters.case());
        if query.is_empty() && filters.kinds().len() == Kind::ALL.len() {
            return Ok(items);
        }
        Ok(matching(&items, filters, &query).cloned().collect())
    }

    /// How many items the filters let through.
    pub fn count(&self, filters: &Filters) -> Result<u64, LibraryError> {
        let query = Query::parse(&filters.query, filters.case());
        if query.is_empty() {
            let counts = self.library.kind_counts()?;
            let kinds = filters.kinds();
            return Ok(kinds.iter().filter_map(|kind| counts.get(kind)).sum());
        }
        Ok(matching(&self.all()?, filters, &query).count() as u64)
    }

    /// Notes what [`Library::record_picks`] did to `picks` at `now`; `picks` are the items
    /// as they were before.
    pub fn picked(&self, picks: &[MediaItem], now: f64) {
        let mut cache = self.items.lock();
        let Some((_, items)) = &mut *cache else {
            return;
        };
        let counts: HashMap<i64, i64> = picks.iter().map(|i| (i.id, i.pick_count + 1)).collect();
        for item in Arc::make_mut(items) {
            if let Some(count) = counts.get(&item.id) {
                item.pick_count = *count;
                item.last_picked = now;
            }
        }
    }

    /// Reads the items again next time.
    pub fn forget(&self) {
        *self.items.lock() = None;
    }

    /// Drops everything when nobody asked for `idle`. Returns whether there was anything.
    pub fn forget_if_idle(&self, idle: Duration) -> bool {
        if self.last_used.lock().elapsed() <= idle {
            return false;
        }
        let items = self.items.lock().take();
        let feeds = mem::take(&mut *self.feeds.lock());
        items.is_some() || !feeds.is_empty()
    }

    /// Runs `work` on the shuffle of the items that the filters let through.
    pub fn with_feed<T>(
        &self,
        seed: String,
        filters: Filters,
        work: impl FnOnce(&mut FeedOrder) -> T,
    ) -> Result<T, LibraryError> {
        *self.last_used.lock() = Instant::now();
        let key = FeedKey {
            seed,
            filters,
            library_version: self.library.version(),
        };
        let mut feeds = self.feeds.lock();
        let known = feeds.iter().position(|(other, _)| *other == key);
        let (key, mut order) = match known.and_then(|at| feeds.remove(at)) {
            Some(entry) => entry,
            None => {
                let order = FeedOrder::shared(self.filtered(&key.filters)?, key.seed.as_str());
                (key, order)
            }
        };
        let result = work(&mut order);
        feeds.push_back((key, order));
        while feeds.len() > FEED_ORDERS_KEPT {
            feeds.pop_front();
        }
        Ok(result)
    }
}

fn matching<'a>(
    items: &'a [MediaItem],
    filters: &Filters,
    query: &Query,
) -> impl Iterator<Item = &'a MediaItem> {
    let kinds = filters.kinds();
    items
        .iter()
        .filter(move |item| kinds.contains(&item.kind) && query.matches(&item.title, &item.path))
}

#[cfg(test)]
mod tests {
    use librand_core::library::FoundFile;

    use super::*;

    fn found(name: &str, kind: Kind) -> FoundFile {
        FoundFile {
            path: format!("/m/{name}"),
            kind,
            title: name.to_owned(),
            size: 1,
            mtime: 1.0,
        }
    }

    /// Whatever happens, the items in memory are those in the database.
    #[test]
    fn memory_and_database_agree() {
        let dir = tempfile::tempdir().unwrap();
        let library = Arc::new(Library::open(dir.path().join("library.db")).unwrap());
        let pools = Pools::new(Arc::clone(&library));
        let filters = Filters::default();
        let check = |count: usize| {
            let items = pools.filtered(&filters).unwrap();
            assert_eq!(*items, *library.pool(&Kind::ALL).unwrap());
            assert_eq!(items.len(), count);
        };
        check(0);
        let files = ["a", "b", "c"].map(|name| found(name, Kind::Video));
        library.upsert_many(&files).unwrap();
        check(3);
        for (now, id) in [(10.0, 1), (20.0, 2), (30.0, 1)] {
            let picks = library.items_by_ids(&[id]).unwrap();
            library.record_picks(&[id], now).unwrap();
            pools.picked(&picks, now);
            check(3);
        }
        library.reset_karma().unwrap();
        pools.forget();
        check(3);
        library.remove_paths(&["/m/b"]).unwrap();
        check(2);
        library.upsert_many(&[found("song", Kind::Audio)]).unwrap();

        assert!(!pools.forget_if_idle(Duration::from_secs(60)));
        assert!(pools.forget_if_idle(Duration::ZERO));
        assert!(!pools.forget_if_idle(Duration::ZERO));
        check(3);

        for (query, audio, expected) in [("", false, 2), ("", true, 3), ("SO | a", true, 2)] {
            let filters = Filters {
                query: query.to_owned(),
                audio,
                ..Filters::default()
            };
            assert_eq!(pools.count(&filters).unwrap(), expected);
            assert_eq!(pools.filtered(&filters).unwrap().len() as u64, expected);
            assert_eq!(
                filters.pool(&library).unwrap(),
                *pools.filtered(&filters).unwrap()
            );
        }
    }
}
