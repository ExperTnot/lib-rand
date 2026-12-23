//! Thumbnails for the views: made by the core's engine, decoded on background threads at
//! the size they are shown, and kept in a cache limited by its bytes.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use futures::{StreamExt, channel::mpsc};
use gpui_kit::{App, AppContext, Context, DevicePixels, Entity, EventEmitter, RenderImage, Size};
use image::{
    DynamicImage, Frame, ImageDecoder, ImageReader,
    imageops::{self, FilterType},
};
use librand_core::{MediaItem, Priority, ThumbOutcome, Thumbnails, Ticket, media::jpeg_size};
use parking_lot::Mutex;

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

/// One request to the engine; taken back when dropped.
#[derive(Default)]
struct Request(Arc<RequestState>);

#[derive(Default)]
struct RequestState {
    dropped: AtomicBool,
    ticket: Mutex<Option<Ticket>>,
}

impl RequestState {
    fn dropped(&self) -> bool {
        self.dropped.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        let ticket = self.ticket.lock().take();
        if let Some(ticket) = ticket {
            ticket.cancel();
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.0.dropped.store(true, Ordering::Release);
        self.0.cancel();
    }
}

struct Slot {
    /// Size and time of the media file; a changed file gets a new thumbnail.
    version: (i64, u64),
    target: Target,
    state: State,
    /// The thumbnail and the box it was decoded for.
    image: Option<(Target, Arc<RenderImage>)>,
    shown: bool,
    last_shown: u64,
}

enum State {
    /// The engine was asked for the file.
    Asked {
        _request: Request,
    },
    /// The file is being decoded for this box.
    Decoding {
        file: PathBuf,
        target: Target,
        _request: Request,
    },
    Ready(PathBuf),
    /// There is no thumbnail.
    Missing,
}

enum Message {
    File(i64, PathBuf),
    Image(i64, Target, Arc<RenderImage>),
    Missing(i64),
    Measured(Measured),
}

pub struct Images {
    thumbs: Arc<Thumbnails>,
    /// Asking the engine reads the disk, so that happens in the background as well.
    requests: Jobs,
    messages: mpsc::UnboundedSender<Message>,
    slots: HashMap<i64, Slot>,
    measuring: HashMap<i64, Request>,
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
    pub fn new(thumbs: Arc<Thumbnails>, cx: &mut App) -> Entity<Self> {
        let requests = Jobs::new(cx.background_executor());
        let (messages, mut inbox) = mpsc::unbounded();
        cx.new(|cx: &mut Context<Self>| {
            cx.spawn(async move |this, cx| {
                while let Some(first) = inbox.next().await {
                    let mut batch = vec![first];
                    while let Ok(more) = inbox.try_recv() {
                        batch.push(more);
                    }
                    let received = this.update(cx, |this, cx| {
                        for message in batch {
                            this.receive(message, cx);
                        }
                    });
                    if received.is_err() {
                        break;
                    }
                }
            })
            .detach();
            Self {
                thumbs,
                requests,
                messages,
                slots: HashMap::new(),
                measuring: HashMap::new(),
                clock: 0,
            }
        })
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
        let version = (item.size, item.mtime.to_bits());
        let known = |slot: &Slot| slot.version == version;
        if !self.slots.get(&item.id).is_some_and(known) {
            let slot = Slot {
                version,
                target,
                state: State::Asked {
                    _request: self.request(item, Priority::Now, Message::File),
                },
                image: None,
                shown: true,
                last_shown: self.clock,
            };
            let old = self.slots.insert(item.id, slot);
            drop_textures(old.into_iter().filter_map(Slot::into_image).collect(), cx);
            return None;
        }
        let slot = self.slots.get_mut(&item.id)?;
        slot.shown = true;
        slot.last_shown = self.clock;
        slot.target = target;
        let decoded = slot.image.as_ref().map(|(target, _)| *target);
        let file = match &slot.state {
            State::Decoding {
                file,
                target: wanted,
                ..
            } if *wanted != target => Some(file.clone()),
            State::Ready(file) if decoded != Some(target) => Some(file.clone()),
            _ => None,
        };
        if let Some(file) = file {
            let request = self.decode(item.id, file.clone(), target, cx);
            if let Some(slot) = self.slots.get_mut(&item.id) {
                slot.state = State::Decoding {
                    file,
                    target,
                    _request: request,
                };
            }
        }
        self.slots.get(&item.id)?.picture()
    }

    /// Asks for the shape of a thumbnail that will be shown soon; the answer comes as a
    /// [`Measured`] event.
    pub fn measure(&mut self, item: &MediaItem) {
        if self.measuring.contains_key(&item.id) {
            return;
        }
        let request = self.request(item, Priority::Ahead, |id, file| {
            Message::Measured(Measured {
                id,
                ratio: jpeg_size(&file).map(|(width, height)| f64::from(width) / f64::from(height)),
            })
        });
        self.measuring.insert(item.id, request);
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
                if let State::Decoding { file, .. } = &slot.state {
                    slot.state = State::Ready(file.clone());
                }
                textures.extend(slot.picture());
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
        let images = self.slots.drain().filter_map(|(_, slot)| slot.into_image());
        drop_textures(images.collect(), cx);
        self.measuring.clear();
        cx.notify();
    }

    fn request(
        &self,
        item: &MediaItem,
        priority: Priority,
        ready: impl FnOnce(i64, PathBuf) -> Message + Send + 'static,
    ) -> Request {
        let request = Request::default();
        let state = Arc::clone(&request.0);
        let thumbs = Arc::clone(&self.thumbs);
        let messages = self.messages.clone();
        let item = item.clone();
        self.requests.post(move || {
            if state.dropped() {
                return;
            }
            let id = item.id;
            let done = Arc::clone(&state);
            let ticket = thumbs.request(&item, priority, move |outcome| {
                if done.dropped() {
                    return;
                }
                let message = match outcome {
                    ThumbOutcome::Ready(file) => ready(id, file),
                    ThumbOutcome::Failed | ThumbOutcome::Cancelled => failed(id, priority),
                };
                // Fails only when the app has ended.
                let _ = messages.unbounded_send(message);
            });
            *state.ticket.lock() = Some(ticket);
            if state.dropped() {
                state.cancel();
            }
        });
        request
    }

    fn decode(&self, id: i64, file: PathBuf, target: Target, cx: &App) -> Request {
        let request = Request::default();
        let state = Arc::clone(&request.0);
        let messages = self.messages.clone();
        cx.background_spawn(async move {
            if state.dropped() {
                return;
            }
            let message = match decode(&file, target) {
                Ok(image) => Message::Image(id, target, image),
                Err(error) => {
                    tracing::warn!(file = %file.display(), %error, "Could not read a thumbnail");
                    Message::Missing(id)
                }
            };
            let _ = messages.unbounded_send(message);
        })
        .detach();
        request
    }

    fn receive(&mut self, message: Message, cx: &mut Context<Self>) {
        match message {
            Message::File(id, file) => {
                let Some(target) = self.slots.get(&id).map(|slot| slot.target) else {
                    return;
                };
                let request = self.decode(id, file.clone(), target, cx);
                if let Some(slot) = self.slots.get_mut(&id) {
                    slot.state = State::Decoding {
                        file,
                        target,
                        _request: request,
                    };
                }
            }
            Message::Image(id, target, image) => {
                let Some(slot) = self.slots.get_mut(&id) else {
                    return;
                };
                let State::Decoding {
                    file,
                    target: wanted,
                    ..
                } = &slot.state
                else {
                    return;
                };
                if *wanted != target {
                    return;
                }
                slot.state = State::Ready(file.clone());
                let old = slot.image.replace((target, image));
                drop_textures(old.into_iter().map(|(_, image)| image).collect(), cx);
                cx.notify();
            }
            Message::Missing(id) => {
                if let Some(slot) = self.slots.get_mut(&id) {
                    slot.state = State::Missing;
                }
            }
            Message::Measured(measured) => {
                if self.measuring.remove(&measured.id).is_some() {
                    cx.emit(measured);
                }
            }
        }
    }
}

fn failed(id: i64, priority: Priority) -> Message {
    match priority {
        Priority::Now => Message::Missing(id),
        Priority::Ahead | Priority::Idle => Message::Measured(Measured { id, ratio: None }),
    }
}

impl Slot {
    fn picture(&self) -> Option<Arc<RenderImage>> {
        self.image.as_ref().map(|(_, image)| Arc::clone(image))
    }

    fn into_image(self) -> Option<Arc<RenderImage>> {
        self.image.map(|(_, image)| image)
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
fn drop_textures(images: Vec<Arc<RenderImage>>, cx: &mut App) {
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
