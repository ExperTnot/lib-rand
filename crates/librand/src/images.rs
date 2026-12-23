//! Thumbnails for the views: made by the core's engine, decoded on background threads at
//! the size they are shown, and kept in a cache limited by its bytes.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use futures::channel::oneshot;
use gpui_kit::{
    App, AppContext as _, Context, DevicePixels, EventEmitter, RenderImage, Size, Task,
};
use image::{
    DynamicImage, Frame, ImageDecoder, ImageReader,
    imageops::{self, FilterType},
};
use librand_core::{MediaItem, Priority, ThumbOutcome, Thumbnails, Ticket, media::jpeg_size};

use crate::jobs::Jobs;

/// Decoded thumbnails that are no longer shown are kept up to this many bytes.
const SPARE_BYTES: usize = 32 << 20;
/// Sizes are rounded up to this many device pixels, so that small changes of the window
/// do not decode everything again.
const SIZE_STEP: i32 = 32;

/// How a thumbnail fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Covers the box and is cropped (grid).
    Cover,
    /// Shown whole when its shape differs from the box (feed).
    Contain,
}

/// The box a thumbnail is shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    size: Size<DevicePixels>,
    fit: Fit,
}

impl Target {
    #[must_use]
    pub fn new(size: Size<DevicePixels>, fit: Fit) -> Self {
        let step = |side: DevicePixels| {
            DevicePixels((side.0.max(1) + SIZE_STEP - 1) / SIZE_STEP * SIZE_STEP)
        };
        Self {
            size: size.map(step),
            fit,
        }
    }

    /// The size to decode a `width` x `height` picture to: never larger than it is.
    fn decoded(self, width: u32, height: u32) -> (u32, u32) {
        let across = f64::from(self.size.width.0) / f64::from(width);
        let down = f64::from(self.size.height.0) / f64::from(height);
        let scale = match self.fit {
            Fit::Cover => across.max(down),
            Fit::Contain => across.min(down),
        };
        if scale >= 1.0 {
            return (width, height);
        }
        let side = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
        (side(width), side(height))
    }
}

/// What the feed waits for: the shape (width / height) of a thumbnail, `None` when there
/// is none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub id: i64,
    pub ratio: Option<f64>,
}

/// A request to the engine; taken back when dropped.
struct Request(Option<Ticket>);

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(ticket) = self.0.take() {
            ticket.cancel();
        }
    }
}

/// Size and time of the media file; a changed file gets a new thumbnail.
type Version = (i64, u64);

fn version(item: &MediaItem) -> Version {
    (item.size, item.mtime.to_bits())
}

struct Slot {
    version: Version,
    /// The box it was wanted for last.
    target: Target,
    /// The thumbnail on the disk, once the engine has made it.
    file: Option<PathBuf>,
    /// Waits for the file or decodes it. When neither this nor `file` is there, there is
    /// no thumbnail.
    loading: Option<Task<()>>,
    /// The thumbnail and the box it was decoded for.
    image: Option<(Target, Arc<RenderImage>)>,
    shown: bool,
    last_shown: u64,
}

pub struct Images {
    thumbs: Arc<Thumbnails>,
    /// Asking the engine reads the disk, so that happens in the background as well.
    requests: Jobs,
    slots: HashMap<i64, Slot>,
    measuring: HashMap<i64, Task<()>>,
    /// How long items play, with the version of the file. `None` while that is not known,
    /// and when the file does not tell.
    lengths: HashMap<i64, (Version, Option<f64>)>,
    /// Items whose length was not looked up yet.
    unread: Vec<MediaItem>,
    reading: Option<Task<()>>,
    clock: u64,
}

impl fmt::Debug for Images {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Images")
            .field("slots", &self.slots.len())
            .field("bytes", &self.bytes())
            .finish_non_exhaustive()
    }
}

impl EventEmitter<Measured> for Images {}

impl Images {
    #[must_use]
    pub fn new(thumbs: Arc<Thumbnails>, cx: &App) -> Self {
        Self {
            thumbs,
            requests: Jobs::new(cx.background_executor()),
            slots: HashMap::new(),
            measuring: HashMap::new(),
            lengths: HashMap::new(),
            unread: Vec::new(),
            reading: None,
            clock: 0,
        }
    }

    #[must_use]
    pub fn thumbs(&self) -> &Arc<Thumbnails> {
        &self.thumbs
    }

    /// Bytes of all decoded thumbnails.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.slots.values().map(Slot::bytes).sum()
    }

    /// The thumbnail for a box, as far as it is known; asks for it otherwise. While a
    /// better size is on its way the old one is returned.
    pub fn show(
        &mut self,
        item: &MediaItem,
        target: Target,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        let version = version(item);
        if self.slots.get(&item.id).map(|slot| slot.version) != Some(version) {
            let slot = Slot {
                version,
                target,
                file: None,
                loading: Some(self.load(item, cx)),
                image: None,
                shown: true,
                last_shown: self.clock,
            };
            let old = self.slots.insert(item.id, slot);
            drop_textures(old.and_then(|slot| slot.picture()), cx);
            return None;
        }
        let slot = self.slots.get_mut(&item.id)?;
        slot.shown = true;
        slot.last_shown = self.clock;
        let decoded = slot.image.as_ref().map(|(target, _)| *target);
        let picture = slot.picture();
        let decoding = slot.loading.is_some() && slot.target == target;
        slot.target = target;
        if slot.file.is_some() && decoded != Some(target) && !decoding {
            self.decode(item.id, cx);
        }
        picture
    }

    /// How long an item on the screen plays, in seconds, as far as it is known; finds it
    /// out otherwise.
    pub fn length(&mut self, item: &MediaItem, cx: &Context<Self>) -> Option<f64> {
        let version = version(item);
        if let Some((known, length)) = self.lengths.get(&item.id)
            && *known == version
        {
            return *length;
        }
        self.lengths.insert(item.id, (version, None));
        self.unread.push(item.clone());
        if self.reading.is_none() {
            self.reading = Some(self.read_lengths(cx));
        }
        None
    }

    /// The length of an item, if it is known already.
    #[must_use]
    pub fn known_length(&self, item: &MediaItem) -> Option<f64> {
        let (known, length) = self.lengths.get(&item.id)?;
        (*known == version(item)).then_some(*length)?
    }

    /// Looks the lengths up, then reads the files that are left, one after the other: that
    /// must not slow down the thumbnails.
    fn read_lengths(&self, cx: &Context<Self>) -> Task<()> {
        let thumbs = Arc::clone(&self.thumbs);
        cx.spawn(async move |this, cx| {
            let mut left = VecDeque::new();
            // Updates fail only when the app has ended.
            while let Ok(new) = this.update(cx, |this, _| std::mem::take(&mut this.unread)) {
                if !new.is_empty() {
                    let thumbs = Arc::clone(&thumbs);
                    let known = cx.background_spawn(async move {
                        let known = thumbs.known_lengths(&new).unwrap_or_else(|error| {
                            tracing::warn!(%error, "Could not look up the lengths");
                            HashMap::new()
                        });
                        (new, known)
                    });
                    let (new, known) = known.await;
                    let _ = this.update(cx, |this, cx| {
                        for item in new {
                            match known.get(&item.id) {
                                Some(length) => this.set_length(&item, *length, cx),
                                None => left.push_back(item),
                            }
                        }
                    });
                    continue;
                }
                let Some(item) = left.pop_front() else {
                    // Nothing can come in between: this runs where `length` does.
                    let _ = this.update(cx, |this, _| this.reading = None);
                    return;
                };
                let shown = this.update(cx, |this, _| {
                    let shown = this.slots.get(&item.id).is_some_and(|slot| slot.shown);
                    if !shown {
                        // It is asked for again when it is back.
                        this.lengths.remove(&item.id);
                    }
                    shown
                });
                if !shown.unwrap_or(false) {
                    continue;
                }
                let thumbs = Arc::clone(&thumbs);
                let (item, length) = cx
                    .background_spawn(async move {
                        let length = thumbs.length(&item);
                        (item, length)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.set_length(&item, length.unwrap_or(0.0), cx);
                });
            }
        })
    }

    fn set_length(&mut self, item: &MediaItem, length: f64, cx: &mut Context<Self>) {
        if length > 0.0 {
            self.lengths.insert(item.id, (version(item), Some(length)));
            cx.notify();
        }
    }

    /// Asks for the shape of a thumbnail that will be shown soon; the answer comes as a
    /// [`Measured`] event.
    pub fn measure(&mut self, item: &MediaItem, cx: &mut Context<Self>) {
        let id = item.id;
        if self.measuring.contains_key(&id) {
            return;
        }
        let file = self.ask(item, Priority::Ahead);
        let shape = cx.background_spawn(async move {
            let (width, height) = jpeg_size(&file.await?)?;
            Some(f64::from(width) / f64::from(height))
        });
        let task = cx.spawn(async move |this, cx| {
            let ratio = shape.await;
            // Fails only when the app has ended.
            let _ = this.update(cx, |this, cx| {
                this.measuring.remove(&id);
                cx.emit(Measured { id, ratio });
            });
        });
        self.measuring.insert(id, task);
    }

    pub fn stop_measuring(&mut self) {
        self.measuring.clear();
    }

    /// Tells which items are on or near the screen. The others lose their place in the
    /// queue and their texture; their pictures stay until the memory is needed.
    pub fn keep(&mut self, live: &HashSet<i64>, cx: &mut Context<Self>) {
        let mut textures = Vec::new();
        self.slots.retain(|id, slot| {
            if slot.shown && !live.contains(id) {
                slot.shown = false;
                slot.loading = None;
                textures.extend(slot.picture());
                // Its drive may be back when it is shown again.
                if let Some((_, None)) = self.lengths.get(id) {
                    self.lengths.remove(id);
                }
            }
            slot.shown || slot.image.is_some()
        });
        let mut spare: Vec<_> = self
            .slots
            .iter()
            .filter(|(_, slot)| !slot.shown)
            .map(|(id, slot)| (slot.last_shown, *id, slot.bytes()))
            .collect();
        let mut bytes: usize = spare.iter().map(|(_, _, bytes)| bytes).sum();
        spare.sort_unstable();
        for (_, id, size) in spare {
            if bytes <= SPARE_BYTES {
                break;
            }
            bytes -= size;
            self.slots.remove(&id);
        }
        drop_textures(textures, cx);
    }

    /// Forgets everything, for example when the thumbnails on disk are gone.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let images = self.slots.drain().filter_map(|(_, slot)| slot.picture());
        drop_textures(images, cx);
        self.measuring.clear();
        // Another program may be able to tell now.
        self.lengths.retain(|_, (_, length)| length.is_some());
        cx.notify();
    }

    /// The file with the thumbnail, which is made if need be; `None` when it cannot be
    /// made. Dropping the future takes the request back.
    fn ask(
        &self,
        item: &MediaItem,
        priority: Priority,
    ) -> impl Future<Output = Option<PathBuf>> + Send + use<> {
        let (sender, outcome) = oneshot::channel();
        let (thumbs, item) = (Arc::clone(&self.thumbs), item.clone());
        let request = self.requests.run(move || {
            // Nobody may be waiting any more.
            let wanted = !sender.is_canceled();
            Request(wanted.then(|| {
                thumbs.request(&item, priority, move |outcome| {
                    let _ = sender.send(outcome);
                })
            }))
        });
        async move {
            let _request = request.await;
            match outcome.await {
                Ok(ThumbOutcome::Ready(file)) => Some(file),
                _ => None,
            }
        }
    }

    /// Gets the thumbnail for a new slot.
    fn load(&self, item: &MediaItem, cx: &Context<Self>) -> Task<()> {
        let (id, file) = (item.id, self.ask(item, Priority::Now));
        cx.spawn(async move |this, cx| {
            let file = file.await;
            // Fails only when the app has ended.
            let _ = this.update(cx, |this, cx| {
                if let Some(slot) = this.slots.get_mut(&id) {
                    slot.loading = None;
                    slot.file = file;
                    this.decode(id, cx);
                }
            });
        })
    }

    /// Decodes the thumbnail for the box it is wanted for now.
    fn decode(&mut self, id: i64, cx: &Context<Self>) {
        let Some(slot) = self.slots.get_mut(&id) else {
            return;
        };
        let (Some(file), target) = (slot.file.clone(), slot.target) else {
            return;
        };
        // The disk and the database come first: a roll must not wait for pictures.
        let decoding = async move {
            decode(&file, target).inspect_err(|error| {
                tracing::warn!(file = %file.display(), %error, "Could not read a thumbnail");
            })
        };
        let decoded = cx
            .background_executor()
            .spawn_with_priority(gpui_kit::Priority::Low, decoding);
        slot.loading = Some(cx.spawn(async move |this, cx| {
            let decoded = decoded.await;
            let _ = this.update(cx, |this, cx| {
                let Some(slot) = this.slots.get_mut(&id) else {
                    return;
                };
                slot.loading = None;
                match decoded {
                    Ok(image) => {
                        let old = slot.image.replace((target, image));
                        drop_textures(old.map(|(_, image)| image), cx);
                        cx.notify();
                    }
                    Err(_) => slot.file = None,
                }
            });
        }));
    }
}

impl Slot {
    fn picture(&self) -> Option<Arc<RenderImage>> {
        self.image.as_ref().map(|(_, image)| Arc::clone(image))
    }

    fn bytes(&self) -> usize {
        self.image
            .as_ref()
            .and_then(|(_, image)| image.as_bytes(0))
            .map_or(0, <[u8]>::len)
    }
}

/// Frees the graphics memory of images. Deferred, because the window that shows them may
/// be the one being drawn.
fn drop_textures(images: impl IntoIterator<Item = Arc<RenderImage>>, cx: &mut App) {
    let images: Vec<_> = images.into_iter().collect();
    if images.is_empty() {
        return;
    }
    cx.defer(move |cx| {
        for image in images {
            cx.drop_image(image, None);
        }
    });
}

fn decode(file: &Path, target: Target) -> image::ImageResult<Arc<RenderImage>> {
    let mut decoder = ImageReader::open(file)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let mut pixels = image.into_rgba8();
    let (width, height) = target.decoded(pixels.width(), pixels.height());
    if (width, height) != pixels.dimensions() {
        pixels = imageops::resize(&pixels, width, height, FilterType::Triangle);
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // GPUI wants BGRA
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn target(width: i32, height: i32, fit: Fit) -> Target {
        Target::new(size(DevicePixels(width), DevicePixels(height)), fit)
    }

    #[test]
    fn thumbnails_are_decoded_at_the_size_they_are_shown() {
        let box_ = target(300, 160, Fit::Cover); // 320 x 160
        assert_eq!(box_.decoded(640, 360), (320, 180));
        assert_eq!(box_.decoded(500, 1000), (320, 640));
        assert_eq!(box_.decoded(200, 100), (200, 100), "never enlarged");
        assert_eq!(target(320, 160, Fit::Contain).decoded(500, 1000), (80, 160));
    }

    #[test]
    fn small_size_changes_keep_the_picture() {
        assert_eq!(target(300, 170, Fit::Cover), target(310, 180, Fit::Cover));
        assert_ne!(target(300, 170, Fit::Cover), target(330, 180, Fit::Cover));
    }

    #[test]
    fn decoded_pictures_are_bgra() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("red.jpg");
        let red = image::RgbImage::from_pixel(64, 36, image::Rgb([250, 10, 10]));
        red.save(&file).unwrap();
        let image = decode(&file, target(32, 18, Fit::Cover)).unwrap();
        assert_eq!(image.size(0), size(DevicePixels(57), DevicePixels(32)));
        let pixel = &image.as_bytes(0).unwrap()[..4];
        assert!(
            pixel[0] < 40 && pixel[2] > 220 && pixel[3] == 255,
            "{pixel:?}"
        );
    }
}
