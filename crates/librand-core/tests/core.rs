//! Search, dice, scan, stores, layout and feed.
#![allow(clippy::unwrap_used, reason = "tests may fail loudly")]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use librand_core::layout::{CARD_ASPECTS, Masonry, Placed, feed_columns, fit_grid};
use librand_core::library::FoundFile;
use librand_core::media::{jpeg_size, scale_filter};
use librand_core::roll::{filter_items, preset_text, roll};
use librand_core::{
    Batch, Case, FeedOrder, Filters, History, KarmaMode, KarmicSampler, Kind, Library, MediaItem,
    Query, ScanEvent, ScanOutcome, Scanner, SettingsStore, run_scan,
};
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::{Map, Value, json};

fn item(id: i64) -> MediaItem {
    MediaItem {
        id,
        path: format!("/p{id}").into(),
        title: format!("t{id}").into(),
        kind: Kind::Video,
        size: 1,
        mtime: 0.0,
        last_picked: 0.0,
        pick_count: 0,
    }
}

fn make_tree(root: &Path) {
    for rel in [
        "a/summer 2023.mp4",
        "a/winter 2023.mkv",
        "b/song.mp3",
        "b/notes.txt",
        "b/deep/Clip.MOV",
        ".hidden/secret.mp4",
    ] {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, [b'x'; 10]).unwrap();
    }
}

fn scan(library: &Library, roots: &[&Path]) -> ScanOutcome {
    let roots: Vec<String> = roots
        .iter()
        .map(|root| root.to_str().unwrap().to_owned())
        .collect();
    run_scan(library, &roots, &|_| (), &|| false).unwrap()
}

#[test]
fn parse_and_match() {
    let query = Query::parse("summer 2023 | winter", Case::Match);
    assert_eq!(query.groups(), [vec!["summer", "2023"], vec!["winter"]]);
    assert!(Query::parse("summer 2023 | winter", Case::Ignore).matches("Summer 2023", "/x"));
    assert!(!query.matches("Summer 2023", "/x"));
    assert!(query.matches("x", "/winter/x"));
    assert!(Query::parse("", Case::Ignore).matches("anything", "/x"));
}

#[test]
fn sampler_never_repeats_within_a_roll() {
    let items: Vec<MediaItem> = (0..20).map(item).collect();
    let sampler = KarmicSampler::new(KarmaMode::Pool, 6.0, 50);
    let picks = sampler.sample(&items, 20, 1000.0, &mut StdRng::seed_from_u64(1));
    assert_eq!(
        picks
            .iter()
            .map(|pick| pick.id)
            .collect::<HashSet<_>>()
            .len(),
        20
    );
    assert_eq!(
        sampler
            .sample(&items, 50, 0.0, &mut StdRng::seed_from_u64(1))
            .len(),
        20
    );
    assert!(
        sampler
            .sample(&[], 3, 0.0, &mut StdRng::seed_from_u64(1))
            .is_empty()
    );
}

#[test]
fn pool_window_pushes_recent_picks_out() {
    let items: Vec<MediaItem> = (0..4).map(item).collect();
    let mut sampler = KarmicSampler::new(KarmaMode::Pool, 6.0, 3);
    sampler.recent_ranks = HashMap::from([(0, 0)]);
    let mut rng = StdRng::seed_from_u64(7);
    let hits = (0..2000)
        .filter(|_| sampler.sample(&items, 1, 0.0, &mut rng)[0].id == 0)
        .count();
    assert!(hits < 20, "{hits}");
}

#[test]
fn scan_indexes_media_and_drops_stale() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("new/lib.db")).unwrap();
    let first = scan(&library, &[&media]);
    assert_eq!(
        first,
        ScanOutcome {
            processed: 4,
            changed: 4,
            removed: 0,
            total: Some(4)
        }
    );
    assert_eq!(
        library.kind_counts().unwrap(),
        [(Kind::Video, 3), (Kind::Audio, 1)].into()
    );
    fs::remove_file(media.join("b/song.mp3")).unwrap();
    let version = library.version();
    let second = scan(&library, &[&media]);
    assert_eq!(
        second,
        ScanOutcome {
            processed: 3,
            changed: 0,
            removed: 1,
            total: Some(3)
        }
    );
    assert_ne!(library.version(), version);
    assert_eq!(scan(&library, &[]).total, Some(0));
}

#[test]
fn scan_keeps_index_when_a_root_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    scan(&library, &[&media.join("a"), &media.join("b")]);
    assert_eq!(library.total_count().unwrap(), 4);
    let outcome = scan(&library, &[&media.join("a"), &media.join("gone")]);
    assert_eq!((outcome.removed, outcome.total), (0, Some(4)));
}

#[test]
fn stopped_scan_removes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    scan(&library, &[&media]);
    let roots = [media.to_str().unwrap().to_owned()];
    let outcome = run_scan(&library, &roots, &|_| (), &|| true).unwrap();
    assert_eq!((outcome.removed, outcome.total), (0, None));
    assert_eq!(library.total_count().unwrap(), 4);
}

#[test]
fn rescans_keep_karma_and_update_changed_files() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    scan(&library, &[&media]);
    let ids: Vec<i64> = library
        .pool(&Kind::ALL)
        .unwrap()
        .iter()
        .map(|item| item.id)
        .collect();
    library.record_picks(&ids, 1234.5).unwrap();
    fs::write(media.join("b/song.mp3"), "longer than before").unwrap();
    assert_eq!(scan(&library, &[&media]).changed, 1);
    for item in library.items_by_ids(&ids).unwrap() {
        assert_eq!((item.last_picked, item.pick_count), (1234.5, 1));
    }
    assert_eq!(library.recent_pick_ranks(2).unwrap().len(), 2);
    library.reset_karma().unwrap();
    assert!(library.recent_pick_ranks(9).unwrap().is_empty());
}

#[test]
fn library_lookups_keep_the_requested_order() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    let files: Vec<FoundFile> = (0..1000)
        .map(|n| FoundFile {
            path: format!("/{n}.mp4"),
            kind: Kind::Video,
            title: n.to_string(),
            size: n,
            mtime: 0.5,
        })
        .collect();
    assert_eq!(library.upsert_many(&files).unwrap(), 1000);
    assert_eq!(library.upsert_many(&files).unwrap(), 0);
    let mut paths: Vec<&str> = files.iter().rev().map(|file| &*file.path).collect();
    paths.insert(3, "/unknown.mp4");
    let found = library.items_for_paths(&paths).unwrap();
    assert!(
        found
            .iter()
            .map(|item| &*item.path)
            .eq(files.iter().rev().map(|file| &*file.path))
    );
    let ids: Vec<i64> = found.iter().map(|item| item.id).collect();
    assert_eq!(library.items_by_ids(&ids).unwrap(), found);
    assert_eq!(
        library.items_by_ids(&[ids[1], -1, ids[1]]).unwrap().len(),
        2
    );
    library.remove_paths(&paths[..2]).unwrap();
    assert_eq!(library.total_count().unwrap(), 998);
}

#[test]
fn concurrent_scans_do_not_remove_each_others_files() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..5 {
                    assert_eq!(scan(&library, &[&media]).removed, 0);
                }
            });
        }
    });
    assert_eq!(library.total_count().unwrap(), 4);
}

#[cfg(unix)]
#[test]
fn links_are_followed_for_files_only() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    let outside = folder.path().join("outside");
    make_tree(&outside);
    fs::create_dir(&media).unwrap();
    symlink(outside.join("a"), media.join("linked")).unwrap();
    symlink(outside.join("b/song.mp3"), media.join("song link.mp3")).unwrap();
    symlink(outside.join("gone.mp4"), media.join("broken.mp4")).unwrap();
    fs::write(media.join(OsStr::from_bytes(b"bad\xff.mp4")), "x").unwrap();
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    let outcome = scan(&library, &[&media]);
    assert_eq!((outcome.processed, outcome.total), (1, Some(1)));
    let items = library.pool(&Kind::ALL).unwrap();
    assert_eq!((&*items[0].title, items[0].size), ("song link", 10));
}

#[cfg(windows)]
#[test]
fn junctions_are_ordinary_folders() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    let outside = folder.path().join("outside");
    make_tree(&outside);
    fs::create_dir(&media).unwrap();
    junction::create(outside.join("a"), media.join("joined")).unwrap();
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    assert_eq!(scan(&library, &[&media]).total, Some(2));
    // The target disappears, like an unplugged drive: the index must survive.
    fs::rename(outside.join("a"), outside.join("moved")).unwrap();
    let outcome = scan(&library, &[&media]);
    assert_eq!((outcome.removed, outcome.total), (0, Some(2)));
}

#[cfg(windows)]
#[test]
fn windows_links_are_followed_for_files_only() {
    use std::os::windows::fs::{symlink_dir, symlink_file};

    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    let outside = folder.path().join("outside");
    make_tree(&outside);
    fs::create_dir(&media).unwrap();
    if let Err(error) = symlink_dir(outside.join("a"), media.join("linked")) {
        println!("skipped: this account may not create symbolic links ({error})");
        return;
    }
    symlink_file(outside.join("b/song.mp3"), media.join("song link.mp3")).unwrap();
    symlink_file(outside.join("gone.mp4"), media.join("broken.mp4")).unwrap();
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    let outcome = scan(&library, &[&media]);
    assert_eq!((outcome.processed, outcome.total), (1, Some(1)));
    let items = library.pool(&Kind::ALL).unwrap();
    assert_eq!((&*items[0].title, items[0].size), ("song link", 10));
}

#[test]
fn scanner_reports_and_queues_one_more_pass() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Arc::new(Library::open(folder.path().join("lib.db")).unwrap());
    let passes = Arc::new(AtomicUsize::new(0));
    let (gate, wait) = mpsc::channel::<()>();
    let wait = parking_lot::Mutex::new(wait);
    let (done, finished) = mpsc::channel();
    let root = media.to_str().unwrap().to_owned();
    let counter = Arc::clone(&passes);
    let scanner = Scanner::new(
        library,
        move || {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                wait.lock().recv().unwrap();
            }
            vec![root.clone()]
        },
        move |event| {
            if let ScanEvent::Finished(outcome) = event {
                done.send(outcome).unwrap();
            }
        },
    );
    assert_eq!(scanner.status().last_finished, None);
    assert!(scanner.start());
    assert!(!scanner.start());
    assert!(!scanner.start());
    assert!(scanner.running());
    gate.send(()).unwrap();
    let outcome = finished
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert_eq!((outcome.changed, outcome.total), (0, Some(4)));
    assert_eq!(passes.load(Ordering::SeqCst), 2);
    let status = serde_json::to_value(scanner.status()).unwrap();
    assert_eq!(
        (&status["running"], &status["total"]),
        (&json!(false), &json!(4))
    );
    assert!(
        status["message"]
            .as_str()
            .unwrap()
            .starts_with("Scan finished in ")
    );
    scanner.stop();
}

#[test]
fn roll_records_picks_and_info() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    scan(&library, &[&media]);
    let settings = SettingsStore::open(folder.path().join("settings.json"));
    let filters = Filters {
        query: "2023".to_owned(),
        ..Filters::default()
    };
    let pool = filters.pool(&library).unwrap();
    assert_eq!(pool.len(), 2);
    let mut rng = StdRng::seed_from_u64(3);
    let now = 1_734_567_890.75;
    let rolled = roll(&library, &settings, &pool, (1, 2), &filters, now, &mut rng);
    let rolled = rolled.unwrap().unwrap();
    assert_eq!(rolled.picks.len(), 2);
    let keys: Vec<&String> = rolled.info.keys().collect();
    let expected = [
        "query",
        "ignore_case",
        "audio",
        "video",
        "randomness",
        "layout",
        "rolled",
        "pool_size",
    ];
    assert_eq!(keys, expected);
    assert_eq!(rolled.info["query"], "2023");
    assert_eq!(rolled.info["layout"], *preset_text(1, 2));
    assert_eq!(rolled.info["pool_size"], 2);
    assert_eq!(
        rolled.info["rolled"].as_str().unwrap().len(),
        "2024-12-19 01:24:50".len()
    );
    assert!(rolled.info["rolled"].as_str().unwrap().ends_with(":50"));
    let paths: Vec<&str> = rolled.picks.iter().map(|pick| &*pick.path).collect();
    for item in library.items_for_paths(&paths).unwrap() {
        assert_eq!((item.pick_count, item.last_picked), (1, now));
    }
    let nothing = roll(&library, &settings, &[], (1, 2), &filters, now, &mut rng).unwrap();
    assert!(nothing.is_none());
}

#[test]
fn filters_choose_kinds_and_text() {
    let filters = Filters {
        audio: false,
        ..Filters::default()
    };
    assert_eq!(filters.kinds(), [Kind::Video]);
    let items = vec![item(1), item(12), item(3)];
    let found = filter_items(items, &Query::parse("T1", Case::Ignore));
    assert_eq!(
        found.iter().map(|item| item.id).collect::<Vec<_>>(),
        [1, 12]
    );
}

#[test]
fn settings_roundtrip() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("deep/s.json");
    let settings = SettingsStore::open(&path);
    assert_eq!(settings.text_or("karma_mode", ""), "pool");
    let changes = [("karma_mode", json!("time")), ("theme", json!("system"))];
    let changes = changes.map(|(key, value)| (key.to_owned(), value));
    assert_eq!(settings.set_many(changes), ["karma_mode"]);
    assert_eq!(
        SettingsStore::open(&path).get("karma_mode"),
        Some(json!("time"))
    );
    assert_eq!(settings.int_or("rescan_interval_sec", 0), 0);
    assert!(settings.flag("rescan_on_start") && !settings.flag("thumb_prepare"));
}

#[test]
fn settings_lock_covers_read_modify_write() {
    let folder = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(folder.path().join("s.json"));
    thread::scope(|scope| {
        for n in 0..8 {
            let settings = &settings;
            scope.spawn(move || {
                let _guard = settings.lock();
                let mut paths = settings.texts("paths");
                paths.push(format!("/{n}"));
                assert!(settings.set("paths", paths));
            });
        }
    });
    assert_eq!(settings.texts("paths").len(), 8);
    assert_eq!(SettingsStore::open(settings.path()).texts("paths").len(), 8);
}

#[test]
fn history_roundtrip_and_validation() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("h.json");
    let mut history = History::open(&path);
    let info = Map::from_iter([("query".to_owned(), Value::from(""))]);
    let batch = Batch {
        paths: vec!["/a".into(), "/b".into()],
        rows: 2,
        cols: 3,
        info,
    };
    assert_eq!(history.append(batch).unwrap(), 0);
    assert!(history.set_batch_layout(0, 3, 3).unwrap());
    assert!(!history.set_batch_layout(0, 3, 3).unwrap());
    assert!(!history.set_batch_layout(9, 3, 3).unwrap());
    let reloaded = History::open(&path);
    assert_eq!((reloaded.count(), reloaded.batch(0).unwrap().rows), (1, 3));
    assert!(history.clear().unwrap() && !history.clear().unwrap());
    assert_eq!(History::open(&path).count(), 0);
    let bad = r#"{"batches": [{"paths": ["/a"], "rows": 7, "cols": 7, "info": {"x": 1}}]}"#;
    fs::write(&path, bad).unwrap();
    assert_eq!(History::open(&path).count(), 0);
}

#[test]
fn scale_filter_squares_pixels_then_fits_width() {
    assert_eq!(
        scale_filter(512),
        "scale=trunc(iw*sar/2)*2:ih,setsar=1,scale='min(iw,512)':-2"
    );
}

#[test]
fn a_grid_takes_the_shape_of_the_window() {
    let shape = |w, h, count| {
        let fit = fit_grid(w, h, count);
        (fit.cols, fit.rows)
    };
    assert_eq!(shape(1200.0, 700.0, 1), (1, 1));
    assert_eq!(shape(1200.0, 700.0, 4), (2, 2));
    assert_eq!(shape(1200.0, 700.0, 6), (3, 2));
    assert_eq!(shape(600.0, 1000.0, 6), (2, 3));
    assert_eq!(shape(400.0, 1300.0, 6), (1, 6));
    assert_eq!(shape(1200.0, 700.0, 12), (4, 3));
    assert_eq!(shape(2400.0, 400.0, 12), (6, 2));
    // Clearly bigger cards are worth an empty place in the last row.
    assert_eq!(shape(600.0, 1500.0, 9), (2, 5));
    assert_eq!(shape(684.0, 760.0, 9), (3, 3));
}

#[test]
fn a_grid_fits_the_window_with_allowed_shapes_or_scrolls() {
    let (tallest, widest) = CARD_ASPECTS;
    for count in [1, 2, 4, 6, 9, 12, 16, 20, 30, 48] {
        for w in (160..2600).step_by(61) {
            for h in (40..1500).step_by(47) {
                let (w, h) = (f64::from(w), f64::from(h));
                let fit = fit_grid(w, h, count);
                let ratio = fit.card_w / fit.card_h;
                let case = format!("{count} in {w}x{h}: {fit:?}");
                assert!(fit.rows * fit.cols >= count, "{case}");
                assert!((fit.rows - 1) * fit.cols < count, "{case}");
                assert!(fit.width <= w + 1e-6, "{case}");
                assert!(ratio > tallest - 1e-9 && ratio < widest + 1e-9, "{case}");
                assert!(fit.card_w >= 150.0 - 1e-9, "{case}");
                if fit.height > h + 1e-6 {
                    // It only scrolls when the smallest card is too big for the window.
                    let rows = f64::from(count.div_ceil(fit.cols));
                    assert!(rows * 75.0 + (rows - 1.0) * 6.0 > h - 1e-6, "{case}");
                }
            }
        }
    }
}

#[test]
fn a_grid_in_no_space_still_has_a_size() {
    for (w, h) in [(0.0, 0.0), (90.0, 40.0), (5000.0, 0.0)] {
        let fit = fit_grid(w, h, 9);
        assert!(fit.card_w > 0.0 && fit.card_h > 0.0, "{fit:?}");
    }
}

#[test]
fn masonry_fills_the_shortest_column_and_caps_tall_cards() {
    assert_eq!([390.0, 1280.0, 5000.0].map(feed_columns), [1, 4, 6]);
    let mut masonry = Masonry::new(2, 300.0, 6.0, 500.0);
    assert_eq!(
        masonry.place(16.0 / 9.0),
        Placed {
            col: 0,
            y: 0.0,
            height: 168.75
        }
    );
    assert_eq!(
        masonry.place(1.0),
        Placed {
            col: 1,
            y: 0.0,
            height: 300.0
        }
    );
    let third = masonry.place(16.0 / 9.0);
    assert_eq!((third.col, third.y), (0, 174.75));
    assert_eq!(masonry.place(0.2).height, 500.0);
}

#[test]
fn feed_pages_by_key_and_survives_pool_changes() {
    let ids = |items: &[(String, MediaItem)]| items.iter().map(|(_, it)| it.id).collect::<Vec<_>>();
    let mut order = FeedOrder::new((0..10).map(item).collect(), "seed");
    let first = order.page(0, None, 4);
    let cursor = first.items.last().unwrap().0.clone();
    let rest = order.page(0, Some(&cursor), 100);
    assert!(first.more && !rest.more);
    let all: Vec<i64> = ids(&first.items)
        .into_iter()
        .chain(ids(&rest.items))
        .collect();
    assert_eq!(all.len(), 10);
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), 10);
    let gone = rest.items[0].1.id;
    order.set_pool((0..10).filter(|&id| id != gone).map(item).collect());
    assert_eq!(
        ids(&order.page(0, Some(&cursor), 100).items),
        ids(&rest.items[1..])
    );
    assert_ne!(ids(&order.page(1, None, 100).items), all);
}

#[test]
fn jpeg_size_of_a_missing_file() {
    assert_eq!(jpeg_size(Path::new("missing.jpg")), None);
}
