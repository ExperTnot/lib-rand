//! Search, dice, scan, stores, layout and feed.
#![allow(clippy::unwrap_used, reason = "tests may fail loudly")]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use librand_core::layout::{CARD_ASPECTS, fit_grid};
use librand_core::library::FoundFile;
use librand_core::media::jpeg_size;
use librand_core::roll::{make_sampler, preset_text, roll};
use librand_core::{
    Batch, FeedOrder, Filters, History, KarmaMode, KarmicSampler, Kind, Library, MediaItem, Roll,
    ScanEvent, ScanOutcome, Scanner, SettingsStore, run_scan,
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
            .sample(&[] as &[MediaItem], 3, 0.0, &mut StdRng::seed_from_u64(1))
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
            total: Some(4),
            unreadable: Vec::new(),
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
            total: Some(3),
            unreadable: Vec::new(),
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
        .items()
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
    library.reset_karma().unwrap();
    let items = library.items().unwrap();
    assert!(
        items
            .iter()
            .all(|i| i.last_picked == 0.0 && i.pick_count == 0)
    );
}

/// Whatever happens, the items in memory are those in the database.
#[test]
fn memory_and_database_agree() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    let found = |name: &str, kind| FoundFile {
        path: format!("/m/{name}"),
        kind,
        title: name.to_owned(),
        size: 1,
        mtime: 1.0,
    };
    let check = |count: usize| {
        let items = library.items().unwrap();
        let ids: Vec<i64> = items.iter().map(|item| item.id).collect();
        assert_eq!(library.items_by_ids(&ids).unwrap(), *items);
        assert_eq!(items.len(), count);
        assert_eq!(library.total_count().unwrap(), count as u64);
    };
    check(0);
    let files = ["a", "b", "c"].map(|name| found(name, Kind::Video));
    library.upsert_many(&files).unwrap();
    check(3);
    let before = library.items().unwrap();
    for (now, ids) in [(10.0, &[1][..]), (20.0, &[2, 3]), (30.0, &[1, 99])] {
        library.record_picks(ids, now).unwrap();
        check(3);
    }
    assert_eq!(before[0].pick_count, 0, "a list handed out stays as it is");
    library.reset_karma().unwrap();
    check(3);
    library.remove_paths(&["/m/b"]).unwrap();
    check(2);
    library.upsert_many(&[found("song", Kind::Audio)]).unwrap();

    assert!(!library.forget_if_idle(Duration::from_secs(60)));
    assert!(library.forget_if_idle(Duration::ZERO));
    assert!(!library.forget_if_idle(Duration::ZERO));
    library.record_picks(&[1], 40.0).unwrap();
    check(3);

    let select = |query: &str, audio, video| Filters {
        query: query.to_owned(),
        audio,
        video,
        ..Filters::default()
    };
    for (filters, expected) in [
        (select("", false, true), 2),
        (select("", true, true), 3),
        (select("", false, false), 0),
        (select("SO | a", true, true), 2),
        (select("SO | a", false, true), 1),
    ] {
        assert_eq!(filters.count(&library).unwrap(), expected);
        assert_eq!(filters.pool(&library).unwrap().len() as u64, expected);
    }
}

#[test]
fn a_file_below_two_roots_counts_twice_but_is_written_once() {
    let folder = tempfile::tempdir().unwrap();
    let media = folder.path().join("media");
    make_tree(&media);
    let library = Library::open(folder.path().join("lib.db")).unwrap();
    for changed in [4, 0] {
        let outcome = scan(&library, &[&media, &media.join("a")]);
        let expected = ScanOutcome {
            processed: 6,
            changed,
            removed: 0,
            total: Some(4),
            unreadable: Vec::new(),
        };
        assert_eq!(outcome, expected);
    }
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
    let items = library.items().unwrap();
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
    let items = library.items().unwrap();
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
    // Both passes together; the second one had nothing left to do.
    assert_eq!((outcome.changed, outcome.total), (4, Some(4)));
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
    let mut rng = StdRng::seed_from_u64(3);
    let now = 1_734_567_890.75;
    let rolled = roll(&library, &settings, &filters, (1, 2), now, &mut rng);
    let Roll { picks, batch } = rolled.unwrap().unwrap();
    assert_eq!((picks.len(), batch.rows, batch.cols), (2, 1, 2));
    let info = &batch.info;
    let keys: Vec<&String> = info.keys().collect();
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
    assert_eq!(info["query"], "2023");
    assert_eq!(info["layout"], *preset_text(1, 2));
    assert_eq!(info["pool_size"], 2);
    let time = info["rolled"].as_str().unwrap();
    assert_eq!(time.len(), "2024-12-19 01:24:50".len());
    assert!(time.ends_with(":50"));
    assert!(picks.iter().map(|pick| &*pick.path).eq(&batch.paths));
    for item in library.items_for_paths(&batch.paths).unwrap() {
        assert_eq!((item.pick_count, item.last_picked), (1, now));
    }
    let filters = Filters {
        audio: false,
        video: false,
        ..Filters::default()
    };
    let nothing = roll(&library, &settings, &filters, (1, 2), now, &mut rng).unwrap();
    assert!(nothing.is_none());
}

/// The latest picks come first; those of one roll in the order of their ids.
#[test]
fn recent_picks_are_ranked() {
    let folder = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(folder.path().join("s.json"));
    settings.set("pool_window_unit", "count");
    settings.set("pool_window_value", 3);
    let picked = [(1, 5.0), (2, 0.0), (3, 9.0), (4, 5.0), (5, 1.0)];
    let items = picked.map(|(id, last_picked)| MediaItem {
        last_picked,
        ..item(id)
    });
    let sampler = make_sampler(&settings, &items);
    assert_eq!(
        sampler.recent_ranks,
        HashMap::from([(3, 0), (1, 1), (4, 2)])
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
fn lists_in_the_settings_lose_no_update() {
    let folder = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(folder.path().join("s.json"));
    thread::scope(|scope| {
        for n in 0..8 {
            let settings = &settings;
            scope.spawn(move || {
                let add = |paths: &mut Vec<String>| {
                    paths.push(format!("/{n}"));
                    if n == 7 { Err("refused") } else { Ok(()) }
                };
                assert_eq!(settings.update_texts("paths", add).is_ok(), n != 7);
            });
        }
    });
    assert_eq!(settings.texts("paths").len(), 7);
    assert_eq!(SettingsStore::open(settings.path()).texts("paths").len(), 7);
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
    assert_eq!(reloaded.batches(), history.batches());
    assert_eq!(reloaded.batches()[0].rows, 3);
    assert!(history.clear().unwrap() && !history.clear().unwrap());
    assert!(History::open(&path).batches().is_empty());
    let bad = r#"{"batches": [{"paths": ["/a"], "rows": 7, "cols": 7, "info": {"x": 1}}]}"#;
    fs::write(&path, bad).unwrap();
    assert!(History::open(&path).batches().is_empty());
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
fn feed_pages_by_key_and_survives_pool_changes() {
    let ids = |items: &[(String, MediaItem)]| items.iter().map(|(_, it)| it.id).collect::<Vec<_>>();
    let mut order = FeedOrder::new((0..10).map(item).collect::<Vec<_>>(), "seed");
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
    let left: Vec<MediaItem> = (0..10).filter(|&id| id != gone).map(item).collect();
    order.set_pool(left);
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
