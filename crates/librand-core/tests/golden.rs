//! Compares this crate with results that were recorded once from the older Python version
//! (`golden/`), whose data files it takes over.
#![allow(clippy::unwrap_used, reason = "tests may fail loudly")]

use std::collections::VecDeque;
use std::convert::Infallible;
use std::fs::{self, File};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use librand_core::compat::{
    float_general, float_repr, norm_case_windows, norm_path_posix, norm_path_windows, round4,
    split_ext,
};
use librand_core::constants::default_settings;
use librand_core::layout::{Masonry, feed_columns};
use librand_core::media::{cache_key, jpeg_size, ratio_key, scale_filter, timestamp};
use librand_core::roll::{make_sampler, randomness_description, valid_preset};
use librand_core::scan::media_kind;
use librand_core::{
    Batch, Case, FeedOrder, History, KarmaMode, KarmicSampler, Kind, Library, MediaItem, Query,
    RatioStore, SettingsStore, run_scan,
};
use rand::TryRng;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};

static GOLDEN: LazyLock<Value> = LazyLock::new(|| {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/golden.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
});

fn read<T: DeserializeOwned>(value: &Value) -> T {
    T::deserialize(value).unwrap()
}

fn golden<T: DeserializeOwned>(name: &str) -> T {
    read(&GOLDEN[name])
}

fn rows(name: &str) -> &'static [Value] {
    GOLDEN[name].as_array().unwrap()
}

fn item(id: i64, last_picked: f64, pick_count: i64) -> MediaItem {
    MediaItem {
        id,
        path: format!("/p{id}").into(),
        title: format!("t{id}").into(),
        kind: Kind::Video,
        size: 1,
        mtime: 0.0,
        last_picked,
        pick_count,
    }
}

#[test]
fn numbers_as_text() {
    for (value, text) in golden::<Vec<(f64, String)>>("floats") {
        assert_eq!(float_repr(value), text);
    }
    for (value, text) in golden::<Vec<(f64, String)>>("general") {
        assert_eq!(float_general(value), text, "{value}");
    }
    for (value, rounded) in golden::<Vec<(f64, f64)>>("rounded") {
        assert_eq!(round4(value).to_bits(), rounded.to_bits(), "{value}");
    }
}

#[test]
fn normal_paths() {
    for (path, windows, posix) in golden::<Vec<(String, String, String)>>("norm_path") {
        assert_eq!(norm_path_windows(&path), windows, "windows {path:?}");
        assert_eq!(norm_path_posix(&path), posix, "posix {path:?}");
    }
}

#[test]
fn windows_letter_case() {
    for (path, lower) in golden::<Vec<(String, String)>>("norm_case") {
        assert_eq!(norm_case_windows(&path), lower);
    }
    let every_char: String = ('\0'..=char::MAX).collect();
    let digest = Sha1::digest(norm_case_windows(&every_char));
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(digest, golden::<String>("norm_case_table"));
}

#[test]
fn extensions_and_kinds() {
    for (name, stem, ext) in golden::<Vec<(String, String, String)>>("split_ext") {
        assert_eq!(split_ext(&name), (&*stem, &*ext));
    }
    for (name, kind) in golden::<Vec<(String, Option<String>)>>("media_kind") {
        assert_eq!(
            media_kind(&name).map(Kind::as_str),
            kind.as_deref(),
            "{name:?}"
        );
    }
}

#[test]
fn cache_keys() {
    let platform = if cfg!(windows) { "windows" } else { "posix" };
    for row in rows("keys") {
        let (path, size, mtime): (String, i64, f64) =
            (read(&row["path"]), read(&row["size"]), read(&row["mtime"]));
        for (width, key) in read::<Vec<(u32, String)>>(&row[platform]["cache"]) {
            assert_eq!(cache_key(&path, size, mtime, width), key, "{path}");
        }
        assert_eq!(
            ratio_key(&path, size, mtime),
            read::<String>(&row[platform]["ratio"])
        );
    }
}

fn time_from_nanos(nanos: &str) -> SystemTime {
    let nanos: i64 = nanos.parse().unwrap();
    let distance = Duration::from_nanos(nanos.unsigned_abs());
    if nanos < 0 {
        UNIX_EPOCH - distance
    } else {
        UNIX_EPOCH + distance
    }
}

#[test]
fn file_times() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("x");
    let file = File::create(&path).unwrap();
    for (nanos, mtime) in golden::<Vec<(String, f64)>>("file_times") {
        let time = time_from_nanos(&nanos);
        assert_eq!(timestamp(time).to_bits(), mtime.to_bits(), "{nanos}");
        file.set_modified(time).unwrap();
        let read_back = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(
            timestamp(read_back).to_bits(),
            mtime.to_bits(),
            "{nanos} on disk"
        );
    }
}

#[test]
fn searches() {
    for row in rows("searches") {
        let text = |key: &str| row[key].as_str().unwrap();
        let exact = Query::parse(text("query"), Case::Match);
        assert_eq!(json!(exact.groups()), row["groups"]);
        assert_eq!(
            json!(exact.matches(text("title"), text("path"))),
            row["match"],
            "{row}"
        );
        let relaxed = Query::parse(text("query"), Case::Ignore);
        assert_eq!(
            json!(relaxed.matches(text("title"), text("path"))),
            row["ignore"],
            "{row}"
        );
    }
}

#[test]
fn feed_pages() {
    for feed in rows("feeds") {
        let ids: Vec<i64> = read(&feed["ids"]);
        let pool: Vec<MediaItem> = ids.into_iter().map(|id| item(id, 0.0, 0)).collect();
        let mut order = FeedOrder::new(pool, feed["seed"].as_str().unwrap());
        let cycle = read(&feed["cycle"]);
        let pages = feed["pages"].as_array().unwrap();
        for (i, want) in pages.iter().enumerate() {
            let limit = if i < pages.len() - 7 {
                read(&feed["limit"])
            } else {
                3
            };
            let page = order.page(cycle, want["after"].as_str(), limit);
            let got: Vec<_> = page
                .items
                .iter()
                .map(|(key, item)| json!([key, item.id]))
                .collect();
            assert_eq!(
                (json!(got), json!(page.more)),
                (want["items"].clone(), want["more"].clone())
            );
        }
    }
}

/// Yields given 53-bit numbers as the random floats they stand for.
struct Replay(VecDeque<u64>);

impl TryRng for Replay {
    type Error = Infallible;

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        Ok(self.0.pop_front().unwrap() << 11)
    }

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        unreachable!("floats use 64 bits")
    }

    fn try_fill_bytes(&mut self, _: &mut [u8]) -> Result<(), Infallible> {
        unreachable!("floats use 64 bits")
    }
}

#[test]
fn sampler_weights_and_picks() {
    for case in rows("samplers") {
        let mut sampler = KarmicSampler::new(
            KarmaMode::from_setting(case["mode"].as_str().unwrap()),
            read(&case["half_life"]),
            read(&case["window"]),
        );
        sampler.recent_ranks = read::<Vec<(i64, u32)>>(&case["ranks"])
            .into_iter()
            .collect();
        let items: Vec<MediaItem> = read::<Vec<(i64, f64, i64)>>(&case["items"])
            .into_iter()
            .map(|(id, last_picked, pick_count)| item(id, last_picked, pick_count))
            .collect();
        let now = read(&case["now"]);
        for (item, want) in items.iter().zip(read::<Vec<f64>>(&case["weights"])) {
            let got = sampler.weight(item, now);
            assert!((got - want).abs() <= 1e-15 * want, "{got} != {want}");
        }
        let random: VecDeque<u64> = read(&case["random"]);
        let picks = sampler.sample(&items, random.len(), now, &mut Replay(random));
        let ids: Vec<i64> = picks.iter().map(|item| item.id).collect();
        assert_eq!(json!(ids), case["picks"]);
    }
}

/// A library holding `total` rows.
fn library_of(folder: &Path, total: u64) -> Library {
    let path = folder.join(format!("{total}.db"));
    let library = Library::open(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT OR IGNORE INTO media (path, kind, title)
             SELECT i, 'video', i FROM n WHERE i <= ?1",
            [i64::try_from(total).unwrap()],
        )
        .unwrap();
    library
}

#[test]
fn pool_windows_and_descriptions() {
    let folder = tempfile::tempdir().unwrap();
    let mut libraries = std::collections::HashMap::new();
    let settings = SettingsStore::open(folder.path().join("settings.json"));
    for case in rows("windows") {
        let total: u64 = read(&case["total"]);
        let library = libraries
            .entry(total)
            .or_insert_with(|| library_of(folder.path(), total));
        settings.set_many(default_settings());
        settings.set_many(read::<Map<String, Value>>(&case["settings"]));
        let sampler = make_sampler(&settings, &library.items().unwrap());
        assert_eq!(json!(sampler.pool_window), case["window"], "{case}");
        assert_eq!(
            json!(randomness_description(&settings, &sampler)),
            case["text"]
        );
        if let Some(half_life) = case.get("half_life") {
            assert_eq!(sampler.half_life_hours, read::<f64>(half_life));
        }
    }
}

#[test]
fn stored_layouts() {
    for ((rows, cols), preset) in golden::<Vec<((Value, Value), (u32, u32))>>("presets") {
        assert_eq!(valid_preset(&rows, &cols), preset, "{rows} {cols}");
    }
}

#[test]
fn feed_geometry() {
    for (width, columns) in golden::<Vec<(f64, u32)>>("feed_columns") {
        assert_eq!(feed_columns(width), columns);
    }
    for case in rows("masonry") {
        let number = |key: &str| case[key].as_f64().unwrap();
        let columns = read(&case["cols"]);
        let mut masonry = Masonry::new(columns, number("col_w"), number("gap"), number("max_h"));
        let placed = read::<Vec<(usize, f64, f64)>>(&case["placed"]);
        for (ratio, want) in read::<Vec<f64>>(&case["ratios"]).into_iter().zip(placed) {
            let got = masonry.place(ratio);
            assert_eq!((got.col, got.y, got.height), want);
        }
        assert_eq!(masonry.heights, read::<Vec<f64>>(&case["heights"]));
        let lefts: Vec<f64> = (0..columns).map(|column| masonry.x(column)).collect();
        assert_eq!(lefts, read::<Vec<f64>>(&case["x"]));
        assert_eq!(
            (masonry.shortest(), masonry.tallest()),
            (number("shortest"), number("tallest"))
        );
    }
}

#[test]
fn jpeg_headers() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("x.jpg");
    for (hex, size) in golden::<Vec<(String, Option<(u32, u32)>)>>("jpegs") {
        let data: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect();
        fs::write(&path, data).unwrap();
        assert_eq!(jpeg_size(&path), size, "{hex}");
    }
    for (width, filter) in golden::<Vec<(u32, String)>>("scale_filter") {
        assert_eq!(scale_filter(width), filter);
    }
}

fn write_before(path: &Path, before: &Value) {
    match before.as_str() {
        Some(text) => fs::write(path, text).unwrap(),
        None => drop(fs::remove_file(path)),
    }
}

#[test]
fn settings_files() {
    assert_eq!(
        Value::Object(default_settings()).to_string(),
        GOLDEN["defaults"].to_string()
    );
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    for case in rows("settings") {
        write_before(&path, &case["before"]);
        let settings = SettingsStore::open(&path);
        let changed = settings.set_many(read::<Map<String, Value>>(&case["change"]));
        settings.save();
        assert_eq!(json!(changed), case["changed"], "{case}");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            case["after"].as_str().unwrap()
        );
    }
}

#[test]
fn history_files() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("history.json");
    let cases = &GOLDEN["history"];
    let batch = |paths: &[&str], (rows, cols), info: Value| Batch {
        paths: paths.iter().map(|&path| path.to_owned()).collect(),
        rows,
        cols,
        info: info.as_object().unwrap().clone(),
    };
    for case in cases["documents"].as_array().unwrap() {
        write_before(&path, &case["before"]);
        let mut history = History::open(&path);
        assert_eq!(json!(history.batches().len()), case["loaded"], "{case}");
        history
            .append(batch(
                &["/new ü"],
                (4, 5),
                json!({"query": "", "pool_size": 3}),
            ))
            .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            case["after"].as_str().unwrap()
        );
    }
    let many: Vec<Value> = (0..505)
        .map(|n| json!({"paths": ["/a"], "rows": 2, "cols": 3, "info": {"n": n}}))
        .collect();
    fs::write(&path, json!({"version": 2, "batches": many}).to_string()).unwrap();
    let mut history = History::open(&path);
    let loaded = history.batches().len();
    let index = history
        .append(batch(&["/last"], (1, 1), json!({"n": "last"})))
        .unwrap();
    assert_eq!(
        json!([loaded, index, history.batches()[0].info["n"]]),
        cases["limit"]
    );
}

type MediaRow = (String, String, String, i64, f64, f64, i64);

fn media_rows(conn: &Connection) -> Vec<MediaRow> {
    let sql = "SELECT path, kind, title, size, mtime, last_picked, pick_count FROM media";
    let mut rows: Vec<MediaRow> = conn
        .prepare(sql)
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn schema(conn: &Connection) -> Value {
    let sql = "SELECT json_group_array(json_array(type, name, sql)) FROM
               (SELECT * FROM sqlite_master ORDER BY name)";
    let text: String = conn.query_row(sql, [], |row| row.get(0)).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// A library written by Python must open as it is, and a scan of the unchanged files must
/// not touch a single row.
#[test]
fn python_library_rescans_without_changes() {
    let expected = &GOLDEN["library"];
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("media");
    for (rel, size, nanos) in read::<Vec<(String, usize, String)>>(&expected["files"]) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![b'x'; size]).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(time_from_nanos(&nanos)).unwrap();
    }
    let db = folder.path().join("library.db");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/library.db");
    fs::write(&db, fs::read(source).unwrap()).unwrap();
    let separator = std::path::MAIN_SEPARATOR_STR;
    let prefix = format!("{}{separator}", root.to_str().unwrap());
    let conn = Connection::open(&db).unwrap();
    conn.execute(
        "UPDATE media SET path = ?1 || replace(path, '/', ?2)",
        [&*prefix, separator],
    )
    .unwrap();
    let before = media_rows(&conn);
    drop(conn);

    let library = Library::open(&db).unwrap();
    let roots = [root.to_str().unwrap().to_owned()];
    let outcome = run_scan(&library, &roots, &|_| (), &|| false).unwrap();
    let (processed, _, _, total): (usize, i64, i64, u64) = read(&expected["result"]);
    assert_eq!(
        (outcome.processed, outcome.changed, outcome.removed),
        (processed, 0, 0)
    );
    assert_eq!(outcome.total, Some(total));
    assert_eq!(library.version(), 0);

    let conn = Connection::open(&db).unwrap();
    let after = media_rows(&conn);
    assert_eq!(after, before);
    let stored: Vec<MediaRow> = read(&expected["rows"]);
    let stripped: Vec<MediaRow> = after
        .into_iter()
        .map(|mut row| {
            row.0 = row.0.strip_prefix(&prefix).unwrap().replace('\\', "/");
            row
        })
        .collect();
    assert_eq!(stripped, stored);
    assert_eq!(schema(&conn), expected["schema"]);
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 0);
}

#[test]
fn new_databases_have_the_same_schema() {
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("library.db");
    let ratios = folder.path().join("thumbs.db");
    Library::open(&library).unwrap();
    RatioStore::open(&ratios).unwrap();
    let expected = &GOLDEN["library"];
    for (path, key) in [(library, "schema"), (ratios, "ratio_schema")] {
        let conn = Connection::open(path).unwrap();
        assert_eq!(schema(&conn), expected[key]);
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }
}
