//! Opens the files the app works with.

use std::{path::Path, sync::Arc};

use anyhow::Context as _;
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use librand_core::{
    History, Library, MediaItem, SettingsStore, ThumbOptions, Thumbnails, media::resolve_tool,
};

use crate::{args::Paths, backend::Backend};

/// Quality of thumbnails taken from the file manager.
const JPEG_QUALITY: u8 = 85;

/// Everything on the disk that belongs to the app.
pub struct Data {
    pub paths: Paths,
    pub backend: Arc<Backend>,
    pub thumbs: Arc<Thumbnails>,
}

impl Data {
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
        let backend = Backend::new(
            Arc::new(library),
            settings,
            History::open(paths.history()),
            paths.feed(),
        );
        Ok(Self {
            paths,
            backend: Arc::new(backend),
            thumbs: Arc::new(thumbs),
        })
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
