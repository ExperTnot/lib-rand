//! The thumbnail queue, its failure memory, and thumbnails made with real tools.
#![allow(clippy::unwrap_used, reason = "tests may fail loudly")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use librand_core::library::FoundFile;
use librand_core::media::{
    Tool, cover_art_bytes, jpeg_size, probe_duration, probe_duration_ffmpeg, ratio_key,
    resolve_tool,
};
use librand_core::{
    Kind, Library, MediaItem, PrepareState, Preparer, Priority, SettingsStore, ThumbOptions,
    ThumbOutcome, Thumbnails, run_scan,
};
use parking_lot::{Condvar, Mutex};
use rusqlite::Connection;
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(10);

fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![0xff, 0xd8, 0xff, 0xc0, 0, 17, 8];
    data.extend(height.to_be_bytes());
    data.extend(width.to_be_bytes());
    data.extend([3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xda]);
    data.resize(data.len() + 1000, 0);
    data
}

fn item(id: i64, title: &str) -> MediaItem {
    MediaItem {
        id,
        path: format!("/m/{title}.mp4").into(),
        title: title.into(),
        kind: Kind::Video,
        size: 1,
        mtime: 1.0,
        last_picked: 0.0,
        pick_count: 0,
    }
}

/// An engine whose jobs are recorded and wait until the gate opens. Titles starting with
/// "bad" give no thumbnail.
struct Rig {
    thumbs: Arc<Thumbnails>,
    settings: Arc<SettingsStore>,
    log: Arc<Log>,
    folder: TempDir,
}

#[derive(Default)]
struct Log {
    state: Mutex<(Vec<String>, bool)>,
    changed: Condvar,
}

impl Log {
    fn made(&self) -> Vec<String> {
        self.state.lock().0.clone()
    }

    fn open_gate(&self) {
        self.state.lock().1 = true;
        self.changed.notify_all();
    }

    fn wait_for_start(&self) {
        let mut state = self.state.lock();
        self.changed
            .wait_while_for(&mut state, |(made, _)| made.is_empty(), LONG);
        assert!(!state.0.is_empty());
    }
}

fn rig(workers: usize) -> Rig {
    let folder = tempfile::tempdir().unwrap();
    let settings = Arc::new(SettingsStore::open(folder.path().join("s.json")));
    let log = Arc::new(Log::default());
    let record = Arc::clone(&log);
    let maker = move |item: &MediaItem, dst: &Path, _width: u32| {
        let mut state = record.state.lock();
        state.0.push(item.title.to_string());
        record.changed.notify_all();
        record
            .changed
            .wait_while_for(&mut state, |(_, open)| !*open, LONG);
        drop(state);
        !item.title.starts_with("bad") && fs::write(dst, jpeg(160, 90)).is_ok()
    };
    let options = ThumbOptions {
        workers,
        maker: Some(Arc::new(maker)),
        ..ThumbOptions::default()
    };
    let cache = folder.path().join("cache");
    let thumbs = Arc::new(Thumbnails::new(cache, Arc::clone(&settings), options).unwrap());
    Rig {
        thumbs,
        settings,
        log,
        folder,
    }
}

fn ask(thumbs: &Thumbnails, item: &MediaItem, priority: Priority) -> mpsc::Receiver<ThumbOutcome> {
    let (sender, receiver) = mpsc::channel();
    thumbs.request(item, priority, move |outcome| drop(sender.send(outcome)));
    receiver
}

fn wait_until_idle(thumbs: &Thumbnails) {
    let deadline = Instant::now() + LONG;
    while thumbs.queued() > 0 {
        assert!(Instant::now() < deadline, "the queue never emptied");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn queue_serves_screens_first_and_each_file_once() {
    let Rig {
        thumbs,
        log,
        folder: _folder,
        ..
    } = rig(1);
    let [a, b, c, d, e, f, g] = [
        (0, "a"),
        (1, "b"),
        (2, "c"),
        (3, "d"),
        (4, "e"),
        (5, "f"),
        (6, "g"),
    ]
    .map(|(id, title)| item(id, title));
    let first = ask(&thumbs, &a, Priority::Idle);
    log.wait_for_start();
    assert!(!thumbs.busy());
    ask(&thumbs, &b, Priority::Ahead);
    let c_idle = ask(&thumbs, &c, Priority::Idle);
    ask(&thumbs, &d, Priority::Now);
    let c_now = ask(&thumbs, &c, Priority::Now);
    thumbs.prefetch(&[e.clone(), f.clone()]);
    thumbs.prefetch(&[f, g, b]);
    assert!(thumbs.busy());
    assert_eq!(thumbs.queued(), 6);
    log.open_gate();
    assert_eq!(
        first.recv_timeout(LONG).unwrap(),
        ThumbOutcome::Ready(thumbs.path_for(&a))
    );
    assert_eq!(
        c_idle.recv_timeout(LONG).unwrap(),
        c_now.recv_timeout(LONG).unwrap()
    );
    wait_until_idle(&thumbs);
    let made = log.made();
    assert_eq!(made[..3], ["a", "d", "c"]);
    let mut rest = made[3..].to_vec();
    rest.sort();
    assert_eq!(rest, ["b", "f", "g"]);
    assert_eq!(thumbs.ratios_for(&[a, e]).unwrap(), [(0, 1.7778)].into());
}

#[test]
fn failures_are_remembered_as_no_shape() {
    let Rig {
        thumbs,
        log,
        folder,
        ..
    } = rig(2);
    log.open_gate();
    let (a, bad) = (item(0, "a"), item(7, "bad"));
    let answers = [&bad, &bad, &a, &a].map(|item| ask(&thumbs, item, Priority::Now));
    let answers = answers.map(|answer| answer.recv_timeout(LONG).unwrap());
    let ready = ThumbOutcome::Ready(thumbs.path_for(&a));
    assert_eq!(
        answers,
        [
            ThumbOutcome::Failed,
            ThumbOutcome::Failed,
            ready.clone(),
            ready
        ]
    );
    assert!(thumbs.path_for(&a).is_file());
    let mut made = log.made();
    made.sort();
    assert_eq!(made, ["a", "bad"]);
    let both = [bad.clone(), a];
    assert_eq!(
        thumbs.ratios_for(&both).unwrap(),
        [(7, 0.0), (0, 1.7778)].into()
    );
    assert_eq!(thumbs.wait_for(&bad, Priority::Now), ThumbOutcome::Failed);
    assert_eq!(log.made().len(), 2);
    thumbs.clear_failures().unwrap();
    assert!(
        thumbs
            .ratios_for(std::slice::from_ref(&bad))
            .unwrap()
            .is_empty()
    );
    assert_eq!(thumbs.wait_for(&bad, Priority::Now), ThumbOutcome::Failed);
    assert_eq!(log.made().len(), 3);
    assert_eq!(thumbs.clear().unwrap(), 1);
    assert!(thumbs.ratios_for(&both).unwrap().is_empty());
    drop(folder);
}

#[test]
fn shapes_of_older_thumbnails_are_learned() {
    let Rig {
        thumbs,
        folder: _folder,
        ..
    } = rig(1);
    let a = item(0, "a");
    fs::write(thumbs.path_for(&a), jpeg(100, 300)).unwrap();
    assert_eq!(
        thumbs.ratios_for(std::slice::from_ref(&a)).unwrap(),
        [(0, 0.3333)].into()
    );
    fs::remove_file(thumbs.path_for(&a)).unwrap();
    assert_eq!(thumbs.ratios_for(&[a]).unwrap(), [(0, 0.3333)].into());
}

#[test]
fn cancelled_requests_leave_the_queue() {
    let Rig {
        thumbs,
        log,
        folder: _folder,
        ..
    } = rig(1);
    let [a, b, c, d] = [(0, "a"), (1, "b"), (2, "c"), (3, "d")].map(|(id, title)| item(id, title));
    let running = ask(&thumbs, &a, Priority::Now);
    log.wait_for_start();
    let (sender, answers) = mpsc::channel();
    let request = |item: &MediaItem, name: &'static str| {
        let sender = sender.clone();
        thumbs.request(item, Priority::Now, move |_| sender.send(name).unwrap())
    };
    let (b1, c1, _c2) = (request(&b, "b1"), request(&c, "c1"), request(&c, "c2"));
    thumbs.prefetch(std::slice::from_ref(&d));
    let d1 = request(&d, "d1");
    let a2 = request(&a, "a2");
    b1.cancel();
    c1.cancel();
    d1.cancel();
    a2.cancel();
    assert_eq!(thumbs.queued(), 3);
    log.open_gate();
    running.recv_timeout(LONG).unwrap();
    wait_until_idle(&thumbs);
    drop(sender);
    thumbs.stop();
    assert_eq!(
        log.made(),
        ["a", "c", "d"],
        "d falls back to the look-ahead, b is dropped"
    );
    assert_eq!(answers.try_iter().collect::<Vec<_>>(), ["c2"]);
}

#[test]
fn stopping_answers_everyone() {
    let Rig {
        thumbs,
        log,
        folder: _folder,
        ..
    } = rig(1);
    let running = ask(&thumbs, &item(0, "a"), Priority::Now);
    log.wait_for_start();
    let waiting = ask(&thumbs, &item(1, "b"), Priority::Now);
    thumbs.stop();
    assert_eq!(waiting.recv_timeout(LONG).unwrap(), ThumbOutcome::Cancelled);
    assert_eq!(
        thumbs.wait_for(&item(2, "c"), Priority::Now),
        ThumbOutcome::Cancelled
    );
    log.open_gate();
    assert!(matches!(
        running.recv_timeout(LONG).unwrap(),
        ThumbOutcome::Ready(_)
    ));
}

#[test]
fn a_panicking_maker_or_callback_does_not_stop_the_queue() {
    let folder = tempfile::tempdir().unwrap();
    let settings = Arc::new(SettingsStore::open(folder.path().join("s.json")));
    let maker = |item: &MediaItem, dst: &Path, _: u32| {
        assert_ne!(&*item.title, "bad");
        fs::write(dst, jpeg(1, 1)).is_ok()
    };
    let options = ThumbOptions {
        workers: 1,
        maker: Some(Arc::new(maker)),
        last_resort: None,
    };
    let thumbs = Thumbnails::new(folder.path(), settings, options).unwrap();
    assert_eq!(
        thumbs.wait_for(&item(0, "bad"), Priority::Now),
        ThumbOutcome::Failed
    );
    thumbs.request(&item(1, "a"), Priority::Now, |_| panic!("on purpose"));
    let answer = thumbs.wait_for(&item(2, "b"), Priority::Now);
    assert!(matches!(answer, ThumbOutcome::Ready(_)));
}

#[test]
fn preparer_makes_what_is_missing() {
    let Rig {
        thumbs,
        settings,
        log,
        folder,
    } = rig(2);
    log.open_gate();
    let library = Arc::new(Library::open(folder.path().join("lib.db")).unwrap());
    let files = ["a", "b", "bad"].map(|title| FoundFile {
        path: format!("/m/{title}.mp4"),
        kind: Kind::Video,
        title: title.to_owned(),
        size: 1,
        mtime: 1.0,
    });
    library.upsert_many(&files).unwrap();
    let engine = Arc::clone(&thumbs);
    let preparer = Preparer::new(engine, library, Arc::clone(&settings)).unwrap();
    preparer.poke();
    assert_eq!(preparer.state(), PrepareState::Off);
    settings.set("thumb_prepare", true);
    preparer.poke();
    let deadline = Instant::now() + LONG;
    while preparer.state() != PrepareState::Done && preparer.state() != PrepareState::DiskFull {
        assert!(Instant::now() < deadline, "{:?}", preparer.state());
        thread::sleep(Duration::from_millis(5));
    }
    if preparer.state() == PrepareState::DiskFull {
        println!("skipped: too little free disk space for the preparer");
        return;
    }
    let mut made = log.made();
    made.sort();
    assert_eq!(made, ["a", "b", "bad"]);
    assert_eq!(
        serde_json::to_value(PrepareState::DiskFull).unwrap(),
        "disk full"
    );
}

// ------------------------------------------------------------------ real tools

#[test]
fn a_tool_is_looked_for_again_when_it_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(folder.path().join("settings.json"));
    let at = |name: &str| folder.path().join(name);
    let choose = |name: &str| settings.set("ffmpeg_path", at(name).to_string_lossy().as_ref());
    let tool = Tool::new("cargo", "ffmpeg_path");
    choose("mine");
    let usual = tool.path(&settings).expect("cargo is on PATH");
    fs::write(at("mine"), "").unwrap();
    assert_eq!(tool.path(&settings), Some(usual.clone()), "not looked for");
    assert_eq!(tool.find(&settings), Some(at("mine")));
    fs::remove_file(at("mine")).unwrap();
    assert_eq!(tool.path(&settings), Some(usual), "it is gone");
    fs::write(at("other"), "").unwrap();
    choose("other");
    assert_eq!(tool.path(&settings), Some(at("other")), "another setting");

    let none = Tool::new("no such tool", "ffprobe_path");
    assert_eq!(none.path(&settings), None);
}

struct Tools {
    ffmpeg: PathBuf,
    ffprobe: Option<PathBuf>,
}

fn tools(test: &str) -> Option<Tools> {
    let ffmpeg = resolve_tool("", "ffmpeg");
    if ffmpeg.is_none() {
        println!("skipped {test}: ffmpeg is not on PATH");
    }
    Some(Tools {
        ffmpeg: ffmpeg?,
        ffprobe: resolve_tool("", "ffprobe"),
    })
}

fn ffmpeg(tools: &Tools, args: &[&str], out: &Path) {
    let status = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status();
    assert!(status.unwrap().success());
}

fn engine(folder: &Path, options: ThumbOptions) -> Thumbnails {
    let settings = Arc::new(SettingsStore::open(folder.join("s.json")));
    settings.set("thumb_width", 256);
    Thumbnails::new(folder.join("cache"), settings, options).unwrap()
}

fn scanned_items(folder: &Path, media: &Path) -> Vec<MediaItem> {
    let library = Library::open(folder.join("lib.db")).unwrap();
    run_scan(
        &library,
        &[media.to_str().unwrap().to_owned()],
        &|_| (),
        &|| false,
    )
    .unwrap();
    library.items().unwrap().to_vec()
}

#[test]
fn video_thumbnail_end_to_end() {
    let Some(tools) = tools("video_thumbnail_end_to_end") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media ü");
    fs::create_dir(&media).unwrap();
    let source = "testsrc=size=320x240:rate=10:duration=2,setsar=2/1";
    let clip = media.join("clip.mkv");
    ffmpeg(
        &tools,
        &["-f", "lavfi", "-i", source, "-c:v", "mjpeg"],
        &clip,
    );
    fs::write(media.join("broken.mp4"), "not a video").unwrap();
    let clip_text = clip.to_str().unwrap();
    let banner = probe_duration_ffmpeg(&tools.ffmpeg, clip_text)
        .unwrap()
        .unwrap();
    assert!((banner - 2.0).abs() < 0.2, "{banner}");
    if let Some(ffprobe) = &tools.ffprobe {
        let probed = probe_duration(ffprobe, clip_text).unwrap().unwrap();
        assert!((probed - 2.0).abs() < 0.2, "{probed}");
    }
    let thumbs = engine(folder.path(), ThumbOptions::default());
    let items = scanned_items(folder.path(), &media);
    let find = |title: &str| items.iter().find(|item| &*item.title == title).unwrap();
    let answer = thumbs.wait_for(find("clip"), Priority::Now);
    let ThumbOutcome::Ready(path) = answer else {
        panic!("{answer:?}")
    };
    // Twice as wide as its pixels say: 640x240 squared, then scaled to 256 wide.
    assert_eq!(jpeg_size(&path), Some((256, 96)));
    assert_eq!(
        thumbs.wait_for(find("broken"), Priority::Now),
        ThumbOutcome::Failed
    );
    let shapes = thumbs.ratios_for(&items).unwrap();
    assert_eq!(
        shapes,
        [(find("clip").id, 2.6667), (find("broken").id, 0.0)].into()
    );
    let stats = thumbs.stats().unwrap();
    assert_eq!(
        (stats.count, thumbs.queued()),
        (1, 0),
        "no part files are left behind"
    );
}

#[test]
fn covers_of_common_formats() {
    let Some(tools) = tools("covers_of_common_formats") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    fs::create_dir(&media).unwrap();
    let cover = folder.path().join("cover.jpg");
    let picture = "testsrc=size=400x200:rate=1";
    ffmpeg(
        &tools,
        &["-f", "lavfi", "-i", picture, "-frames:v", "1"],
        &cover,
    );
    let tone = [
        "-f",
        "lavfi",
        "-i",
        "sine=duration=0.2",
        "-i",
        cover.to_str().unwrap(),
    ];
    let maps = [
        "-map",
        "0:a",
        "-map",
        "1:v",
        "-c:v",
        "copy",
        "-disposition:v",
        "attached_pic",
    ];
    let args = [&tone[..], &maps[..]].concat();
    for name in ["a.flac", "b.m4a", "c.mp3"] {
        ffmpeg(&tools, &args, &media.join(name));
        assert_eq!(
            cover_art_bytes(&media.join(name)),
            Some(fs::read(&cover).unwrap()),
            "{name}"
        );
    }
    ffmpeg(&tools, &tone[..4], &media.join("plain.wav"));
    let thumbs = engine(folder.path(), ThumbOptions::default());
    let items = scanned_items(folder.path(), &media);
    assert_eq!(items.len(), 4);
    for item in &items {
        let answer = thumbs.wait_for(item, Priority::Now);
        if &*item.title == "plain" {
            assert_eq!(answer, ThumbOutcome::Failed);
        } else {
            assert_eq!(answer, ThumbOutcome::Ready(thumbs.path_for(item)));
            assert_eq!(
                jpeg_size(&thumbs.path_for(item)),
                Some((256, 128)),
                "{}",
                item.title
            );
        }
    }
}

/// An MP3 frame header with an ID3 tag holding two pictures, the front cover second.
fn mp3_with_covers(front: &[u8], other: &[u8]) -> Vec<u8> {
    let size = |len: usize| {
        let len = u32::try_from(len).unwrap();
        [21, 14, 7, 0].map(|shift| (len >> shift & 0x7f) as u8)
    };
    let mut frames = Vec::new();
    for (kind, picture) in [(6_u8, other), (3, front)] {
        let mut body = b"\0image/jpeg\0".to_vec();
        body.extend([kind, 0]);
        body.extend(picture);
        frames.extend(b"APIC");
        frames.extend(size(body.len()));
        frames.extend([0, 0]);
        frames.extend(body);
    }
    let mut data = b"ID3\x04\0\0".to_vec();
    data.extend(size(frames.len()));
    data.extend(frames);
    for _ in 0..4 {
        data.extend([0xff, 0xfb, 0x90, 0x64]);
        data.resize(data.len() + 413, 0);
    }
    data
}

#[test]
fn embedded_covers_work_without_ffmpeg() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    fs::create_dir(&media).unwrap();
    let (front, other) = (jpeg(300, 200), jpeg(10, 10));
    let song = media.join("song.mp3");
    fs::write(&song, mp3_with_covers(&front, &other)).unwrap();
    fs::write(media.join("plain.mp3"), "no tags").unwrap();
    assert_eq!(cover_art_bytes(&song), Some(front));
    assert_eq!(cover_art_bytes(&media.join("plain.mp3")), None);
    assert_eq!(cover_art_bytes(&media.join("missing.mp3")), None);
}

#[test]
fn the_last_resort_is_asked_when_nothing_else_works() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    fs::create_dir(&media).unwrap();
    fs::write(media.join("odd.mp4"), "not a video").unwrap();
    fs::write(media.join("worse.mp4"), "not a video").unwrap();
    let items = scanned_items(folder.path(), &media);
    let last_resort = |item: &MediaItem, dst: &Path, width: u32| {
        let data = if &*item.title == "odd" {
            jpeg(256, 128)
        } else {
            vec![1, 2, 3]
        };
        width == 256 && fs::write(dst, data).is_ok()
    };
    let options = ThumbOptions {
        last_resort: Some(Arc::new(last_resort)),
        ..ThumbOptions::default()
    };
    let thumbs = engine(folder.path(), options);
    for item in &items {
        let answer = thumbs.wait_for(item, Priority::Now);
        if &*item.title == "odd" {
            assert_eq!(answer, ThumbOutcome::Ready(thumbs.path_for(item)));
            assert_eq!(jpeg_size(&thumbs.path_for(item)), Some((256, 128)));
        } else {
            assert_eq!(answer, ThumbOutcome::Failed, "too small to be an image");
        }
    }
    assert_eq!(thumbs.stats().unwrap().count, 1);
}

/// A song of silence: 8 bits, 1000 samples a second.
fn write_wav(path: &Path, seconds: u32) {
    let samples = seconds * 1000;
    let mut data = b"RIFF".to_vec();
    data.extend((36 + samples).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(1000_u32.to_le_bytes());
    data.extend(1000_u32.to_le_bytes());
    data.extend(b"\x01\0\x08\0data");
    data.extend(samples.to_le_bytes());
    data.resize(data.len() + samples as usize, 128);
    fs::write(path, data).unwrap();
}

#[test]
fn lengths_are_read_once_and_outlive_the_thumbnails() {
    let Rig { thumbs, folder, .. } = rig(1);
    let path = folder.path().join("song.wav");
    let song = MediaItem {
        path: path.to_str().unwrap().into(),
        kind: Kind::Audio,
        ..item(7, "song")
    };
    let songs = [song.clone()];
    // It is not there yet, which is not remembered.
    assert_eq!(thumbs.length(&song), None);
    assert!(thumbs.known_lengths(&songs).unwrap().is_empty());
    write_wav(&path, 65);
    assert!(thumbs.known_lengths(&songs).unwrap().is_empty());
    assert_eq!(thumbs.length(&song), Some(65.0));
    fs::remove_file(&path).unwrap();
    thumbs.clear().unwrap();
    assert_eq!(thumbs.length(&song), Some(65.0));
    assert_eq!(thumbs.known_lengths(&songs).unwrap(), [(7, 65.0)].into());
    // Another version of the file.
    let newer = MediaItem { mtime: 2.0, ..song };
    assert!(thumbs.known_lengths(&[newer]).unwrap().is_empty());
}

/// What a new start finds in the cache folder of `thumbs`.
fn after_a_restart(folder: &Path, item: &MediaItem) -> (Option<f64>, Option<f64>) {
    let thumbs = engine(folder, ThumbOptions::default());
    let items = std::slice::from_ref(item);
    let shape = thumbs.ratios_for(items).unwrap().get(&item.id).copied();
    (
        shape,
        thumbs.known_lengths(items).unwrap().get(&item.id).copied(),
    )
}

#[test]
fn an_unreachable_file_is_not_remembered() {
    let folder = tempfile::tempdir().unwrap();
    let clip = item(1, "on a drive that is not there");
    let thumbs = engine(folder.path(), ThumbOptions::default());
    assert_eq!(thumbs.wait_for(&clip, Priority::Now), ThumbOutcome::Failed);
    drop(thumbs);
    assert_eq!(after_a_restart(folder.path(), &clip), (None, None));
}

#[test]
fn a_tool_that_does_not_run_says_nothing_about_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let tool = folder.path().join("ffmpeg.txt");
    fs::write(&tool, "not a program").unwrap();
    let path = folder.path().join("clip.mp4");
    fs::write(&path, "not a video").unwrap();
    let clip = MediaItem {
        path: path.to_str().unwrap().into(),
        ..item(1, "clip")
    };
    let settings = SettingsStore::open(folder.path().join("s.json"));
    settings.set("ffmpeg_path", tool.to_str().unwrap());
    settings.set("ffprobe_path", tool.to_str().unwrap());
    let thumbs = engine(folder.path(), ThumbOptions::default());
    assert_eq!(thumbs.wait_for(&clip, Priority::Now), ThumbOutcome::Failed);
    assert_eq!(thumbs.length(&clip), None);
    drop(thumbs);
    assert_eq!(after_a_restart(folder.path(), &clip), (None, None));
}

#[test]
fn wrong_failures_of_older_versions_are_forgotten_once() {
    let folder = tempfile::tempdir().unwrap();
    let clip = item(1, "clip");
    drop(engine(folder.path(), ThumbOptions::default()));
    let key = ratio_key(&clip.path, clip.size, clip.mtime);
    let write = |version: i64| {
        for (file, row) in [
            ("thumbs.db", "INSERT INTO ratios VALUES (?, 0, 0)"),
            ("lengths.db", "INSERT INTO lengths VALUES (?, 0)"),
        ] {
            let conn = Connection::open(folder.path().join("cache").join(file)).unwrap();
            conn.execute(row, [&key]).unwrap();
            conn.pragma_update(None, "user_version", version).unwrap();
        }
    };
    write(0);
    assert_eq!(after_a_restart(folder.path(), &clip), (None, None));
    // Those written since are right.
    write(1);
    assert_eq!(
        after_a_restart(folder.path(), &clip),
        (Some(0.0), Some(0.0))
    );
}
