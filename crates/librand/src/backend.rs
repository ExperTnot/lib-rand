//! Everything that touches the database and the files of the data folder. All of it
//! blocks; the interface calls it through [`crate::jobs::Jobs`].

use std::{fs, path::Path, sync::Arc};

use anyhow::Context as _;
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use librand_core::{
    Batch, Filters, History, Kind, Library, LibraryError, MediaItem, Roll, SettingsStore,
    StoreError, ThumbOptions, Thumbnails, media::Tool, roll, store::write_json, unix_now,
};
use parking_lot::Mutex;

use crate::{
    args::Paths,
    saved_feeds::{SavedFeed, SavedFeeds},
};

/// Quality of thumbnails taken from the file manager.
const JPEG_QUALITY: u8 = 85;

/// Everything on the disk that belongs to the app.
pub struct Backend {
    pub paths: Paths,
    pub library: Arc<Library>,
    pub settings: Arc<SettingsStore>,
    pub thumbs: Arc<Thumbnails>,
    history: Mutex<History>,
    feeds: Mutex<SavedFeeds>,
}

/// How many items the library has, how many of them are videos, and how many the filters
/// let through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: u64,
    pub videos: u64,
    pub matched: u64,
}

impl Backend {
    /// Opens the data folder, creating what is missing.
    pub fn open(paths: Paths) -> anyhow::Result<Self> {
        let settings = Arc::new(SettingsStore::open(paths.settings()));
        let options = ThumbOptions {
            last_resort: Some(shell_thumbnails(Arc::clone(&settings))),
            ..ThumbOptions::default()
        };
        Self::open_with(paths, settings, options)
    }

    pub fn open_with(
        paths: Paths,
        settings: Arc<SettingsStore>,
        options: ThumbOptions,
    ) -> anyhow::Result<Self> {
        let library = Library::open(paths.library())
            .with_context(|| format!("could not open {}", paths.library().display()))?;
        let thumbs = Thumbnails::new(&paths.cache, Arc::clone(&settings), options)
            .with_context(|| format!("could not open {}", paths.cache.display()))?;
        Ok(Self {
            library: Arc::new(library),
            settings,
            thumbs: Arc::new(thumbs),
            history: Mutex::new(History::open(paths.history())),
            feeds: Mutex::new(read_feeds(&paths.feed()).unwrap_or_default()),
            paths,
        })
    }

    /// The items the filters let through.
    pub fn pool(&self, filters: &Filters) -> Result<Arc<[MediaItem]>, LibraryError> {
        filters.pool(&self.library)
    }

    pub fn counts(&self, filters: &Filters) -> Result<Counts, LibraryError> {
        let kinds = self.library.kind_counts()?;
        Ok(Counts {
            total: kinds.values().sum(),
            videos: kinds.get(&Kind::Video).copied().unwrap_or_default(),
            matched: filters.count(&self.library, &kinds)?,
        })
    }

    /// Rolls and adds the roll to the history. `None` when nothing matches.
    pub fn roll(
        &self,
        filters: &Filters,
        preset: (u32, u32),
    ) -> Result<Option<(Batch, Vec<MediaItem>)>, LibraryError> {
        let rolled = roll::roll(
            &self.library,
            &self.settings,
            filters,
            preset,
            unix_now(),
            &mut rand::rng(),
        )?;
        Ok(rolled.map(|Roll { picks, batch }| {
            log_failure(self.history.lock().append(batch.clone()));
            (batch, picks)
        }))
    }

    #[must_use]
    pub fn batches(&self) -> Vec<Batch> {
        self.history.lock().batches().to_vec()
    }

    pub fn clear_history(&self) {
        log_failure(self.history.lock().clear());
    }

    pub fn reset_karma(&self) -> Result<(), LibraryError> {
        self.library.reset_karma()
    }

    /// The remembered feed that was used last among those that `fits` accepts.
    pub fn saved_feed(&self, fits: impl Fn(&SavedFeed) -> bool) -> Option<SavedFeed> {
        self.feeds.lock().find(fits).cloned()
    }

    pub fn save_feed(&self, feed: SavedFeed) {
        self.change_feeds(|feeds| feeds.put(feed));
    }

    pub fn forget_feed(&self, filters: &Filters) {
        self.change_feeds(|feeds| feeds.forget(filters));
    }

    fn change_feeds(&self, change: impl FnOnce(&mut SavedFeeds)) {
        let mut feeds = self.feeds.lock();
        change(&mut feeds);
        if let Err(error) = write_json(&self.paths.feed(), &feeds.to_json()) {
            tracing::warn!(%error, "Could not save the place in the feed");
        }
    }
}

fn read_feeds(file: &Path) -> Option<SavedFeeds> {
    let saved = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    Some(SavedFeeds::parse(&saved))
}

fn log_failure<T>(result: Result<T, StoreError>) {
    if let Err(error) = result {
        tracing::warn!(%error, "Could not save the roll history");
    }
}

/// Takes the thumbnail Explorer has for a file. Only without ffmpeg, whose pictures are
/// better, and unless the user turned it off.
fn shell_thumbnails(settings: Arc<SettingsStore>) -> Arc<librand_core::thumbs::ThumbMaker> {
    let ffmpeg = Tool::new("ffmpeg", "ffmpeg_path");
    Arc::new(move |item: &MediaItem, target: &Path, width: u32| {
        if ffmpeg.path(&settings).is_some() || !settings.flag("native_video_thumbs") {
            return false;
        }
        let made = librand_shell::explorer_thumbnail(Path::new(&*item.path), width)
            .map_err(anyhow::Error::from)
            .and_then(|picture| {
                let mut file = std::io::BufWriter::new(std::fs::File::create(target)?);
                JpegEncoder::new_with_quality(&mut file, JPEG_QUALITY).encode(
                    &picture.rgb,
                    picture.width,
                    picture.height,
                    ExtendedColorType::Rgb8,
                )?;
                Ok(())
            });
        if let Err(error) = &made {
            tracing::debug!(path = %item.path, %error, "No thumbnail from the system");
        }
        made.is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use librand_core::library::FoundFile;

    fn backend(count: u32) -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            data: dir.path().join("data"),
            cache: dir.path().join("cache"),
        };
        let backend = Backend::open(paths).unwrap();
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
        backend.library.upsert_many(&files).unwrap();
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
                videos: 15,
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
        let rolled = backend.roll(&Filters::default(), (2, 3)).unwrap();
        let (batch, items) = rolled.unwrap();
        assert_eq!(items.len(), 6);
        assert_eq!(backend.batches(), [batch]);
        let filters = Filters {
            query: "nothing".into(),
            ..Filters::default()
        };
        assert!(backend.roll(&filters, (2, 3)).unwrap().is_none());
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
