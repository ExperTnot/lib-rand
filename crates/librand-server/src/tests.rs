//! The server's requests, without a network where possible.

mod edges;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use librand_core::ThumbOptions;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use crate::api::router;
use crate::app::App;
use crate::config::Config;
use crate::serve::serve;

const HOST: &str = "nas:8765";

struct Rig {
    dir: TempDir,
    app: Arc<App>,
    router: Router,
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        assert_eq!(self.status, StatusCode::OK, "{:?}", self.body);
        serde_json::from_slice(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }
}

fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn folder() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in ["shows/ep 01.mp4", "shows/ep 02.mkv", "music/track.mp3"] {
        write(&dir.path().join("media").join(name), &[7; 1000]);
    }
    dir
}

fn rig(password: &str, thumbs: ThumbOptions) -> Rig {
    open(folder(), password, thumbs)
}

fn open(dir: TempDir, password: &str, thumbs: ThumbOptions) -> Rig {
    let config = Config {
        config_dir: dir.path().join("config"),
        media_root: dir.path().join("media"),
        password: password.to_owned(),
        secret: "s".repeat(64),
    };
    let app = Arc::new(App::open(&config, thumbs).unwrap());
    let router = router(Arc::clone(&app));
    Rig { dir, app, router }
}

/// Without ffmpeg: the files are no real media.
fn no_thumbs() -> ThumbOptions {
    ThumbOptions {
        maker: Some(Arc::new(|_, _, _| false)),
        ..ThumbOptions::default()
    }
}

impl Rig {
    async fn send(&self, request: Request<Body>) -> Answer {
        let (head, body) = self
            .router
            .clone()
            .oneshot(request)
            .await
            .unwrap()
            .into_parts();
        Answer {
            status: head.status,
            headers: head.headers,
            body: to_bytes(body, usize::MAX).await.unwrap(),
        }
    }

    async fn get(&self, path: &str) -> Answer {
        self.send(Request::get(path).body(Body::empty()).unwrap())
            .await
    }

    async fn call(&self, method: Method, path: &str, body: Value) -> Answer {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("Content-Type", "application/json")
            // Whatever a proxy says, it must not change the answer.
            .header("X-Forwarded-Proto", "https")
            .body(body.to_string().into());
        self.send(request.unwrap()).await
    }

    async fn post(&self, path: &str, body: Value) -> Answer {
        self.call(Method::POST, path, body).await
    }

    async fn add(&self, folder: &str) {
        self.post("/api/folders", json!({ "path": folder }))
            .await
            .json();
        self.idle_scanner().await;
    }

    async fn idle_scanner(&self) {
        until(|| !self.app.scanner.running()).await;
    }

    async fn feed(&self, limit: usize) -> Vec<Value> {
        let page = self.post("/api/feed", json!({"seed": "s1", "limit": limit}));
        page.await.json()["items"].as_array().unwrap().clone()
    }
}

async fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(Instant::now() < deadline, "waited too long");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A JPEG header of 320x180 pixels with some weight.
fn jpeg() -> Vec<u8> {
    let mut data = vec![0xff, 0xd8, 0xff, 0xc0, 0, 17, 8, 0, 180, 1, 64, 3];
    data.extend([0; 9]);
    data.extend([0xff, 0xda]);
    data.extend([0; 1000]);
    data
}

/// Makes thumbnails of everything but `.mkv` files, once the gate is open, and notes for
/// which files it was asked.
fn fake_ffmpeg() -> (ThumbOptions, Arc<Mutex<Vec<String>>>, Arc<AtomicBool>) {
    let made = Arc::new(Mutex::new(Vec::new()));
    let gate = Arc::new(AtomicBool::new(false));
    let options = {
        let (made, gate) = (Arc::clone(&made), Arc::clone(&gate));
        ThumbOptions {
            maker: Some(Arc::new(move |item, dst, _| {
                made.lock().push(item.path.to_string());
                while !gate.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                !item.path.ends_with(".mkv") && fs::write(dst, jpeg()).is_ok()
            })),
            ..ThumbOptions::default()
        }
    };
    (options, made, gate)
}

#[tokio::test]
async fn a_session_with_the_page() {
    let rig = rig("", no_thumbs());
    let open = rig.get("/api/auth").await.json();
    assert_eq!(open, json!({"required": false, "ok": true}));
    let login = rig.post("/api/login", json!({"password": "any"})).await;
    assert!(login.status == StatusCode::OK && !login.headers.contains_key("set-cookie"));
    let dirs = rig.get("/api/browse").await.json()["dirs"].clone();
    assert_eq!(
        dirs[0],
        json!({"name": "music", "path": "music", "in_library": false})
    );
    rig.add("shows").await;
    rig.add("music").await;
    let twice = rig.post("/api/folders", json!({"path": "/music/"})).await;
    assert_eq!(twice.status, StatusCode::CONFLICT);
    let state = rig.get("/api/state").await.json();
    assert_eq!(state["total"], 3);
    assert_eq!(state["kinds"], json!({"video": 2, "audio": 1}));
    assert_eq!(
        state["folders"][0],
        json!({"path": "shows", "exists": true})
    );

    let query = json!({"query": "ep | track", "audio": false});
    let count = rig.post("/api/count", query).await.json();
    assert_eq!(count, json!({"matched": 2, "total": 3}));
    let layout = json!({"grid_rows": 1, "grid_cols": 2});
    let changed = rig.post("/api/settings", layout).await.json();
    assert_eq!(changed, json!({"changed": ["grid_rows", "grid_cols"]}));
    let rolled = rig.post("/api/roll", json!({})).await.json();
    assert_eq!(rolled, json!({"index": 0, "count": 2}));
    let shown = json!({"rows": 1, "cols": 1, "batch": 0});
    rig.post("/api/layout", shown).await.json();
    let roll = rig.get("/api/history/-1").await.json();
    assert_eq!((&roll["rows"], &roll["cols"]), (&json!(1), &json!(1)));
    assert_eq!(roll["items"].as_array().unwrap().len(), 2);
    let memory = json!({"layout_memory": "creation"});
    rig.post("/api/settings", memory).await.json();
    for batch in [0, 7, -1] {
        let next = json!({"rows": 3, "cols": 4, "batch": batch});
        let answer = rig.post("/api/layout", next).await.json();
        assert_eq!(answer, json!({"ok": true, "memory": "creation"}));
        // Not all of it: the links have the time in them.
        let same = rig.get("/api/history/0").await.json();
        for part in ["rows", "cols", "info"] {
            assert_eq!(same[part], roll[part]);
        }
    }
    assert_eq!(
        rig.get("/api/state").await.json()["settings"]["grid_rows"],
        3
    );

    let item = format!("/api/media/{}", roll["items"][0]["id"]);
    rig.call(Method::DELETE, &item, json!({})).await.json();
    assert_eq!(rig.get("/api/history/0").await.json()["missing"], 1);
    let gone = rig.call(Method::DELETE, &item, json!({})).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn past_rolls_newest_first() {
    let rig = rig("", no_thumbs());
    let empty = rig.get("/api/history").await.json();
    assert_eq!(empty, json!({"rolls": []}));
    rig.add("shows").await;
    rig.post("/api/roll", json!({})).await.json();
    let search = json!({"query": "EP 01", "ignore_case": false, "audio": false});
    assert_eq!(
        rig.post("/api/roll", search).await.status,
        StatusCode::CONFLICT
    );
    let search = json!({"query": "ep 01", "ignore_case": false, "audio": false});
    rig.post("/api/roll", search).await.json();

    let list = rig.get("/api/history").await.json();
    let newest = rig.get("/api/history/-1").await.json();
    assert_eq!(
        list["rolls"][0],
        json!({"index": 1, "rolled": newest["info"]["rolled"], "query": "ep 01",
               "ignore_case": false, "video": true, "audio": false, "items": 1})
    );
    assert_eq!(list["rolls"][1]["index"], 0);
    assert_eq!(list["rolls"][1]["items"], 2);
}

#[tokio::test]
async fn stored_paths_are_plain() {
    let rig = rig("", no_thumbs());
    rig.add("shows").await;
    let stored = rig.app.folders();
    let items = rig.app.library.items_by_ids(&[1, 2]).unwrap();
    for path in stored.iter().chain([&items[0].path.to_string()]) {
        assert!(!path.contains(r"\\?\") && !path.contains("/./"), "{path}");
        assert!(Path::new(path).exists());
    }
    assert_eq!(rig.feed(1).await[0]["folder"], "shows");
}

#[tokio::test]
async fn paths_outside_the_media_folder() {
    let rig = rig("", no_thumbs());
    write(&rig.dir.path().join("private/a.mp4"), b"x");
    for path in [
        "..",
        "../private",
        "shows/../../private",
        "/../private",
        "a\0b",
    ] {
        let refused = rig.post("/api/folders", json!({ "path": path })).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{path}");
    }
    assert!(rig.app.folders().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn links_out_of_the_media_folder() {
    use std::os::unix::fs::symlink;
    let rig = rig("", no_thumbs());
    let base = rig.dir.path();
    write(&base.join("private/secret.mp4"), b"x");
    symlink(base.join("private"), base.join("media/escape")).unwrap();
    symlink("loop", base.join("media/loop")).unwrap();
    symlink(
        "../../private/secret.mp4",
        base.join("media/shows/leak.mp4"),
    )
    .unwrap();
    symlink("ep 01.mp4", base.join("media/shows/fine.mp4")).unwrap();
    for path in ["escape", "loop/../escape", "shows/../escape"] {
        let refused = rig.get(&format!("/api/browse?path={path}")).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{path}");
    }
    let looped = rig.get("/api/browse?path=loop").await;
    assert_eq!(looped.status, StatusCode::NOT_FOUND);
    rig.add("shows").await;
    for item in rig.feed(60).await {
        let status = rig.get(item["file"].as_str().unwrap()).await.status;
        let expected = if item["name"] == "leak.mp4" {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::OK
        };
        assert_eq!(status, expected, "{}", item["name"]);
    }
}

#[tokio::test]
async fn logins_and_links() {
    let rig = rig("hünter2", no_thumbs());
    for path in ["/api/state", "/api/nope", "/api/media/1/thumb"] {
        assert_eq!(rig.get(path).await.status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(rig.get("/").await.status, StatusCode::OK);
    let login = rig.post("/api/login", json!({"password": "hünter2"})).await;
    let cookie = login.header("set-cookie").to_owned();
    let (cookie, attributes) = cookie.split_once("; ").unwrap();
    assert_eq!(
        attributes,
        "HttpOnly; Max-Age=2592000; Path=/; SameSite=lax"
    );
    let request = Request::get("/api/state").header("Cookie", format!("a=b; {cookie}"));
    let state = rig.send(request.body(Body::empty()).unwrap()).await;
    assert_eq!(state.json()["auth"], true);

    let shows = rig.app.root.resolve("shows").unwrap();
    rig.app.settings.set("paths", vec![shows.to_str().unwrap()]);
    rig.app.scanner.start();
    rig.idle_scanner().await;
    let token = rig.app.signer.sign("file:1", 60, crate::auth::now());
    let link = format!("/api/media/1/file/any.name?t={token}");
    assert_eq!(rig.get(&link).await.body.len(), 1000);
    for other in ["2/file/x", "1/thumb", "1"] {
        let refused = rig.get(&format!("/api/media/{other}?t={token}")).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{other}");
    }
}

#[tokio::test]
async fn wrong_passwords_wait_together_without_a_thread() {
    let rig = rig("pw", no_thumbs());
    let started = Instant::now();
    let guess = || rig.post("/api/login", json!({"password": "x"}));
    // One thread runs this test: were it asleep, this would take three seconds.
    let (a, b, c, open) = tokio::join!(guess(), guess(), guess(), rig.get("/api/auth"));
    assert!(
        [a, b, c]
            .iter()
            .all(|a| a.status == StatusCode::UNAUTHORIZED)
    );
    assert_eq!(open.json(), json!({"required": true, "ok": false}));
    let seconds = started.elapsed().as_secs_f64();
    assert!((1.0..2.5).contains(&seconds), "{seconds}");
}

#[tokio::test]
async fn writes_from_other_sites() {
    let rig = rig("", no_thumbs());
    for (origin, expected) in [
        ("http://evil.example", StatusCode::FORBIDDEN),
        ("null", StatusCode::FORBIDDEN),
        ("http://[bad", StatusCode::FORBIDDEN),
        ("http://nas", StatusCode::FORBIDDEN),
        ("http://nas:8765", StatusCode::OK),
        ("https://nas:8765", StatusCode::OK),
    ] {
        let request = Request::post("/api/karma/reset")
            .header("Host", HOST)
            .header("Origin", origin);
        let answer = rig.send(request.body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status, expected, "{origin}");
    }
}

#[tokio::test]
async fn parts_of_a_file() {
    let rig = rig("", no_thumbs());
    // More than one chunk, so that parts span several reads.
    let data: Vec<u8> = (0..700_000_u32).flat_map(u32::to_be_bytes).collect();
    write(&rig.dir.path().join("media/big/big.mp4"), &data);
    rig.add("big").await;
    let url = rig.feed(1).await[0]["file"].as_str().unwrap().to_owned();
    let get = |range: &'static str, method: Method| {
        let request = Request::builder()
            .method(method)
            .uri(&url)
            .header("Range", range);
        rig.send(request.body(Body::empty()).unwrap())
    };
    assert_eq!(rig.get(&url).await.body, data);
    let part = get("bytes=5-2000000", Method::GET).await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.body, data[5..=2_000_000]);
    let head = get("bytes=5-2000000", Method::HEAD).await;
    assert_eq!(head.header("content-length"), "1999996");
    assert!(head.body.is_empty());
    let many = get("bytes=0-1,600000-1200000", Method::GET).await;
    assert_eq!(many.header("content-length"), many.body.len().to_string());
    let text = many
        .body
        .windows(600_001)
        .any(|part| part == &data[600_000..=1_200_000]);
    assert!(text);
}

#[tokio::test]
async fn thumbnails_are_made_once_and_failures_are_remembered() {
    let (options, made, gate) = fake_ffmpeg();
    gate.store(true, Ordering::Relaxed);
    let rig = rig("", options);
    rig.add("shows").await;
    // The page and the cards after it are made in the background.
    assert_eq!(rig.feed(1).await.len(), 1);
    until(|| rig.app.thumbs.queued() == 0 && made.lock().len() == 2).await;
    for item in rig.feed(60).await {
        let url = format!("/api/media/{}/thumb", item["id"]);
        for _ in 0..2 {
            let thumb = rig.get(&url).await;
            if item["ext"] == "mkv" {
                assert_eq!(
                    (thumb.status, &item["ar"]),
                    (StatusCode::NO_CONTENT, &json!(0.0))
                );
                assert_eq!(thumb.header("cache-control"), "private, max-age=600");
            } else {
                assert_eq!(
                    (thumb.status, &item["ar"]),
                    (StatusCode::OK, &json!(1.7778))
                );
                assert_eq!(thumb.header("content-type"), "image/jpeg");
                assert_eq!(thumb.body, jpeg());
            }
        }
    }
    let ids = rig
        .post("/api/items", json!({"ids": [2, 999, 1, 2]}))
        .await
        .json();
    let ids: Vec<_> = ids["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].clone())
        .collect();
    assert_eq!(ids, [2, 1, 2]);
    assert_eq!(made.lock().len(), 2);
}

#[tokio::test]
async fn a_client_that_leaves_does_not_cancel_the_thumbnail_of_others() {
    let (options, made, gate) = fake_ffmpeg();
    let rig = rig("", options);
    rig.add("music").await;
    let leaving = {
        let router = rig.router.clone();
        let request = Request::get("/api/media/1/thumb")
            .body(Body::empty())
            .unwrap();
        tokio::spawn(router.oneshot(request))
    };
    until(|| !made.lock().is_empty()).await;
    let url = "/api/media/1/thumb";
    let (staying, ()) = tokio::join!(rig.get(url), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        leaving.abort();
        gate.store(true, Ordering::Relaxed);
    });
    assert_eq!(staying.status, StatusCode::OK);
    assert_eq!(made.lock().len(), 1);
}

/// `docker stop` must not wait for players.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stops_in_time_with_open_streams() {
    let rig = rig("", no_thumbs());
    let path: PathBuf = rig.dir.path().join("media/big/big.mp4");
    write(&path, b"");
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    rig.add("big").await;
    let url = rig.feed(1).await[0]["file"].as_str().unwrap().to_owned();

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Arc::clone(&rig.app), async {
        let _ = stopped.await;
    }));
    let mut player = tokio::net::TcpStream::connect(address).await.unwrap();
    let request = format!("GET {url} HTTP/1.1\r\nHost: {address}\r\n\r\n");
    player.write_all(request.as_bytes()).await.unwrap();
    let mut start = [0; 15];
    player.read_exact(&mut start).await.unwrap();
    assert_eq!(&start, b"HTTP/1.1 200 OK");

    let started = Instant::now();
    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[tokio::test]
async fn lengths_are_read_on_request() {
    // 65 seconds of silence.
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for number in [1000_u32, 1000, 0x0008_0001] {
        wav.extend(number.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(65_000_u32.to_le_bytes());
    wav.resize(wav.len() + 65_000, 128);
    let length = u32::try_from(wav.len() - 8).unwrap();
    wav[4..8].copy_from_slice(&length.to_le_bytes());
    let dir = folder();
    write(&dir.path().join("media/songs/long.wav"), &wav);
    let rig = open(dir, "", no_thumbs());
    rig.add("songs").await;
    let item = rig.feed(1).await.remove(0);
    assert_eq!(item["length"], Value::Null);
    assert!(item["mtime"].as_f64().unwrap() > 1e9);
    let id = item["id"].to_string();
    let read = rig.post("/api/lengths", json!({ "ids": [item["id"], 999] }));
    assert_eq!(read.await.json()["lengths"], json!({ id: 65.0 }));
    assert_eq!(rig.feed(1).await[0]["length"], 65.0);
    let many: Vec<_> = (0..11).collect();
    let refused = rig.post("/api/lengths", json!({ "ids": many })).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
}
