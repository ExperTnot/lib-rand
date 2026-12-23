//! The last shuffles of the feed, so that paging never sorts the library again.

use std::collections::VecDeque;
use std::sync::Arc;

use librand_core::{FeedOrder, Filters, Library, LibraryError};
use parking_lot::Mutex;

const KEPT: usize = 4;

pub struct Feeds {
    library: Arc<Library>,
    /// The latest at the end.
    orders: Mutex<VecDeque<(Key, FeedOrder)>>,
}

#[derive(PartialEq)]
struct Key {
    seed: String,
    filters: Filters,
    library_version: u64,
}

impl Feeds {
    #[must_use]
    pub fn new(library: Arc<Library>) -> Self {
        Self {
            library,
            orders: Mutex::default(),
        }
    }

    pub fn forget(&self) {
        self.orders.lock().clear();
    }

    /// Runs `work` on the shuffle of the items that the filters let through.
    pub fn with<T>(
        &self,
        seed: String,
        filters: Filters,
        work: impl FnOnce(&mut FeedOrder) -> T,
    ) -> Result<T, LibraryError> {
        let key = Key {
            seed,
            filters,
            library_version: self.library.version(),
        };
        // Also tells the library that its items are still in use.
        self.library.items()?;
        let mut orders = self.orders.lock();
        let known = orders.iter().position(|(other, _)| *other == key);
        let (key, mut order) = match known.and_then(|at| orders.remove(at)) {
            Some(entry) => entry,
            None => {
                let order = FeedOrder::new(key.filters.pool(&self.library)?, key.seed.as_str());
                (key, order)
            }
        };
        let result = work(&mut order);
        orders.push_back((key, order));
        while orders.len() > KEPT {
            orders.pop_front();
        }
        Ok(result)
    }
}
