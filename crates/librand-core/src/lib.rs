//! UI-free core shared by the desktop app and the web app: the library index, the karmic
//! dice, the feed shuffle, settings, roll history, scanning and thumbnails.
//!
//! Everything here is synchronous and uses plain threads. The files it reads and writes
//! (`library.db`, `settings.json`, `history.json`, `thumbs.db`, `thumbs/*.jpg`) are
//! interchangeable with those of the Python releases.

pub mod compat;
pub mod constants;
pub mod karma;
pub mod layout;
mod lengths;
pub mod library;
pub mod media;
pub mod preparer;
pub mod roll;
pub mod scan;
pub mod scanner;
pub mod search;
pub mod store;
pub mod thumbs;

pub use karma::{KarmaMode, KarmicSampler};
pub use library::{Kind, Library, LibraryError, MediaItem};
pub use preparer::{PrepareState, Preparer};
pub use roll::{FeedOrder, FeedPage, Roll};
pub use scan::{ScanOutcome, run_scan};
pub use scanner::{ScanEvent, ScanStatus, Scanner};
pub use search::{Case, Filters, Query};
pub use store::{Batch, History, SettingsStore, StoreError};
pub use thumbs::{
    Priority, RatioStore, ThumbError, ThumbOptions, ThumbOutcome, Thumbnails, Ticket,
};

/// Seconds since the Unix epoch, the clock used for picks and timestamps.
#[must_use]
pub fn unix_now() -> f64 {
    media::timestamp(std::time::SystemTime::now())
}
