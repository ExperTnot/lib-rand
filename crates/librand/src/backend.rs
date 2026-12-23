//! Everything that touches the database and the files of the data folder. All of it
//! blocks; the interface calls it through [`crate::jobs::Jobs`].

use std::{fs, io, path::Path, sync::Arc};

use anyhow::Context as _;
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use librand_core::{
    Batch, Filters, History, Library, LibraryError, MediaItem, Roll, SettingsStore, StoreError,
    ThumbOptions, Thumbnails,
    compat::{JsonStyle, to_json},
    media::resolve_tool,
    roll,
    store::atomic_write,
    unix_now,
};
use parking_lot::Mutex;
use serde_json::Value;

use crate::args::Paths;

/// Quality of thumbnails taken from the file manager.
const JPEG_QUALITY: u8 = 85;

/// Everything on the disk that belongs to the app.
pub struct Backend {
    pub paths: Paths,
    pub library: Arc<Library>,
    pub settings: Arc<SettingsStore>,
    pub thumbs: Arc<Thumbnails>,
    history: Mutex<History>,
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
            paths,
        })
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
        serde_json::from_slice(&fs::read(self.paths.feed()).ok()?).ok()
    }

    pub fn save_feed(&self, feed: &Value) {
        let text = to_json(feed, JsonStyle::Pretty);
        if let Err(error) = atomic_write(&self.paths.feed(), text.as_bytes()) {
            tracing::warn!(%error, "Could not save the feed position");
        }
    }

    pub fn forget_feed(&self) {
        match fs::remove_file(self.paths.feed()) {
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

/// Takes the thumbnail Explorer has for a file. Only without ffmpeg, whose pictures are
/// better, and unless the user turned it off.
fn shell_thumbnails(settings: Arc<SettingsStore>) -> Arc<librand_core::thumbs::ThumbMaker> {
    Arc::new(move |item: &MediaItem, target: &Path, width: u32| {
        let ffmpeg = resolve_tool(&settings.text_or("ffmpeg_path", ""), "ffmpeg");
        if ffmpeg.is_some() || !settings.flag("native_video_thumbs") {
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
    use librand_core::{Kind, library::FoundFile};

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
