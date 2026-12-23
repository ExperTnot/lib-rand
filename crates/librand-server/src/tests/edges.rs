//! Values, headers and orders of requests that the page sends rarely or never.

use std::time::UNIX_EPOCH;

use super::*;
use crate::auth::{Signer, now};
use crate::paths::real_path;
use crate::settings::current;

type Headers<'a> = &'a [(&'a str, &'a str)];

impl Answer {
    /// Checks the status and, if it is a text to show, the reason.
    fn is(&self, status: u16, detail: &str) {
        let body: Value = serde_json::from_slice(&self.body).unwrap_or_default();
        let found = body["detail"].as_str().unwrap_or_default();
        assert_eq!((self.status.as_u16(), found), (status, detail), "{body}");
    }
}

impl Rig {
    async fn ask(&self, method: &str, path: &str, headers: Headers<'_>, body: &str) -> Answer {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, value.as_bytes());
        }
        let request = request.body(body.to_owned().into());
        self.send(request.unwrap()).await
    }

    async fn state(&self) -> Value {
        self.get("/api/state").await.json()
    }

    /// Changes settings and returns which ones were different.
    async fn change(&self, settings: Value) -> Value {
        self.post("/api/settings", settings).await.json()["changed"].clone()
    }

    async fn remove(&self, folder: &str) {
        let body = json!({ "path": folder });
        self.post("/api/folders/remove", body).await.json();
        self.idle_scanner().await;
    }

    /// An item of the feed and its link.
    async fn item(&self, title: &str) -> (Value, String) {
        let mut items = self.feed(60).await.into_iter();
        let item = items.find(|item| item["title"] == title).unwrap();
        let link = item["file"].as_str().unwrap().to_owned();
        (item, link)
    }
}

/// A line each, cut at spaces; the last part keeps its own.
fn rows<const N: usize>(table: &str) -> impl Iterator<Item = [&str; N]> {
    let lines = table.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(|line| {
        let mut parts = line.splitn(N, ' ');
        std::array::from_fn(|_| parts.next().unwrap_or_default())
    })
}

#[tokio::test]
async fn settings_are_tidied_or_refused() {
    let rig = rig("", no_thumbs());
    let read = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
    // Each with what is sent = what is stored.
    for [key, cases] in rows(
        r#"half_life_hours "3.5"=3.5 -4=0.05 1e300=8760
        pool_window_value 2.9=2 "12"=12 -3=1 1e300=100000
        thumb_width "700"=768 640=512 -1e300=256 1e300=768
        rescan_interval_sec 900=900 61=0
        ignore_case 0=false "x"=true
        filter_audio ""=false 1=true
        filter_video null=false true=true
        rescan_on_start false=false 2=true
        thumb_prepare "x"=true []=false
        layout_memory "creation"="creation" "sticky"="sticky"
        karma_mode "time"="time" "pool"="pool"
        pool_window_unit "count"="count" "percent"="percent"
        theme "dark"="dark" "light"="light" "system"="system"
        card_details "always"="always" "never"="never" "hover"="hover"
        tap_action "vlc"="vlc" "infuse"="infuse" "menu"="menu" "browser"="browser""#,
    ) {
        for (sent, stored) in cases.split(' ').filter_map(|case| case.split_once('=')) {
            rig.change(json!({key: read(sent)})).await;
            let found = current(&rig.app.settings, key);
            assert_eq!(found, read(stored), "{key} {sent}");
        }
    }
    let before = rig.state().await;
    for [key, cases] in rows(
        r#"layout_memory "STICKY" ["sticky"] 1 null
        theme "DARK" "" ["dark"] true null
        half_life_hours "x" "" "inf" null [5] {}
        thumb_width "x" "" "inf" null [5] {}
        grid_rows "x" "" "inf" null [5] {}"#,
    ) {
        for bad in cases.split(' ') {
            let answer = rig.post("/api/settings", json!({key: read(bad)})).await;
            answer.is(400, &format!("Invalid value for {key}"));
        }
    }
    assert_eq!(rig.state().await, before);
}

#[tokio::test]
async fn settings_change_together_or_not_at_all() {
    let rig = rig("", no_thumbs());
    let before = rig.state().await["settings"].clone();
    // "paths" would open any folder of the server.
    for [bad, detail] in rows(
        r#"
        "karma_mode":"chaos" Invalid value for karma_mode
        "paths":["/etc"] Unknown setting paths
        "ffmpeg_path":"/bin/sh" Unknown setting ffmpeg_path
        "grid_rows":7 Unknown layout
        "grid_rows":3,"grid_cols":2 Unknown layout
        "grid_rows":1 Unknown layout
        "#,
    ) {
        let values = serde_json::from_str(&format!("{{\"theme\":\"dark\",{bad}}}")).unwrap();
        rig.post("/api/settings", values).await.is(400, detail);
    }
    assert_eq!(rig.state().await["settings"], before);

    let several = json!({"theme": "dark", "ignore_case": true, "thumb_width": 9999});
    assert_eq!(rig.change(several).await, json!(["theme", "thumb_width"]));
    // Tidied to what it was already.
    assert_eq!(rig.change(json!({"thumb_width": 800})).await, json!([]));
    // Checked together with the stored rows.
    let narrower = rig.change(json!({"grid_cols": 2}));
    assert_eq!(narrower.await, json!(["grid_cols"]));
}

#[tokio::test]
async fn bodies_that_cannot_be_read() {
    let rig = rig("", no_thumbs());
    let send = async |path: &str, kind: &str, body: &str| {
        let path = format!("/api/{path}");
        rig.ask("POST", &path, &[("Content-Type", kind)], body)
            .await
    };
    let huge = "x".repeat(3 << 20);
    let paths = "settings count roll layout feed items folders folders/remove login";
    for path in paths.split(' ') {
        for body in ["{bad", "", "[]", "\"text\"", "null", "{\"seed\": 1e999}"] {
            let answer = send(path, "application/json", body).await;
            assert_eq!(answer.status.as_u16(), 422, "{path} {body}");
            // The page shows a detail that is text.
            let answer: Value = serde_json::from_slice(&answer.body).unwrap();
            assert!(answer["detail"][0]["msg"].is_string());
        }
        assert_eq!(send(path, "text/plain", "{}").await.status.as_u16(), 422);
        let answer = send(path, "application/json; charset=utf-8", &huge).await;
        answer.is(413, "Request is too large");
    }
    let table = r#"count 422 {"video":"maybe"} {"audio":null} {"query":5}
        count 200 {} {"audio":"off","view":"feed"}
        roll 422 {"query":["x"]} {"ignore_case":{}}
        layout 422 {} {"rows":1.5,"cols":1} {"rows":1,"cols":1,"batch":null}
        layout 400 {"rows":2,"cols":1} {"rows":-1,"cols":1}
        items 422 {} {"ids":["x"]} {"ids":[1180591620717411303424]} {"ids":[ONES,1]}
        items 200 {"ids":[]} {"ids":[ONES]}
        folders 422 {} {"path":5}
        feed 422 {} {"seed":""} {"seed":"\ud800"} {"seed":"TEXTé"} {"seed":"s","after":"TEXTé"}
        feed 422 {"seed":"s","cycle":-1} {"seed":"s","limit":0} {"seed":"s","limit":61}
        feed 200 {"seed":"TEXT","after":"TEXT","limit":60}
        feed 400 {"seed":"s","video":false,"audio":false}"#;
    // The most there may be: characters count, not bytes.
    let table = table.replace("TEXT", &"é".repeat(32));
    let table = table.replace("ONES", &["1"; 200].join(","));
    for [path, status, bodies] in rows(&table) {
        for body in bodies.split(' ') {
            let answer = send(path, "application/json", body).await;
            assert_eq!(answer.status.as_str(), status, "{path} {body}");
        }
    }
}

#[tokio::test]
async fn unknown_routes_wrong_methods_and_ids() {
    let rig = rig("", no_thumbs());
    // Debug builds read static files from the disk. The page sends the last four requests
    // like this, without a body and its type.
    for [status, method, rest] in rows(
        "404 GET Not Found: /nope /api/nope /api/media/1/file/a/b /static/ /static/%00
        404 GET Not Found: /static/../Cargo.toml /static/%2e%2e/Cargo.toml /static/..%5cCargo.toml
        405 GET Method Not Allowed: /api/login /api/media/1
        405 PUT Method Not Allowed: /api/history /static/app.js
        422 GET : /api/history/1.5 /api/media/x/file/a /api/media/1180591620717411303424/thumb
        404 GET Not in the library: /api/media/0/thumb /api/media/-1/file/a
        404 DELETE Not in the library: /api/media/999
        409 POST Add a folder first: /api/scan
        200 POST : /api/karma/reset /api/thumbs/clear /api/logout",
    ) {
        let (detail, paths) = rest.split_once(": ").unwrap();
        for path in paths.split(' ') {
            println!("{method} {path}");
            let answer = rig.ask(method, path, &[], "").await;
            answer.is(status.parse().unwrap(), detail);
        }
    }
}

#[tokio::test]
async fn the_page_and_its_files() {
    let rig = rig("pw", no_thumbs());
    let page = rig.get("/").await;
    assert_eq!(page.header("content-type"), "text/html; charset=utf-8");
    let manifest = rig.get("/static/manifest.webmanifest").await;
    let texts = [&page, &manifest].map(|file| str::from_utf8(&file.body).unwrap());
    let texts = texts.iter().flat_map(|text| text.split('"'));
    let links: Vec<_> = texts.filter(|text| text.starts_with('/')).collect();
    assert!(links.iter().any(|link| link.starts_with("/static/app.js")));
    for link in links {
        let got = rig.get(link).await;
        assert_eq!(got.status, StatusCode::OK, "{link}");
        assert_eq!(got.header("cache-control"), "no-cache");
        let known = format!("\"x\", W/{}", got.header("etag"));
        for (tag, status) in [(known.as_str(), 304), ("\"x\"", 200)] {
            let again = rig.ask("GET", link, &[("If-None-Match", tag)], "").await;
            assert_eq!(again.status.as_u16(), status, "{link}");
            assert_eq!(again.body.is_empty(), status == 304);
        }
    }
}

/// Otherwise the page takes an expired login for a lost connection.
#[tokio::test]
async fn a_refusal_waits_for_the_body_and_keeps_the_connection() {
    let rig = rig("pw", no_thumbs());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0));
    let listener = listener.await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Arc::clone(&rig.app);
    tokio::spawn(serve(listener, app, std::future::pending()));
    for (origin, status) in [("http://evil.example", 403), ("", 401)] {
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        for _ in 0..2 {
            let head = format!(
                "POST /api/count HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nContent-Length: 2\r\n\r\n"
            );
            client.write_all(head.as_bytes()).await.unwrap();
            let mut answer = Vec::new();
            let early = client.read_buf(&mut answer);
            let early = tokio::time::timeout(Duration::from_millis(60), early).await;
            assert!(early.is_err(), "answered before the body was there");
            client.write_all(b"{}").await.unwrap();
            while !answer.ends_with(b"\"}") {
                let read = client.read_buf(&mut answer);
                let read = tokio::time::timeout(Duration::from_secs(10), read).await;
                assert_ne!(read.unwrap().unwrap(), 0, "the connection was closed");
            }
            assert!(answer.starts_with(format!("HTTP/1.1 {status} ").as_bytes()));
        }
    }
}

#[tokio::test]
async fn sessions_and_links() {
    let rig = rig("pw", no_thumbs());
    let shows = rig.app.root.resolve("shows").unwrap();
    rig.app.settings.set("paths", vec![shows.to_str().unwrap()]);
    rig.app.scanner.start();
    rig.idle_scanner().await;
    let sign = |password: &str, purpose: &str, ttl| {
        let signer = Signer::new(&"s".repeat(64), password).unwrap();
        signer.sign(purpose, ttl, now())
    };
    let (session, link) = (sign("pw", "session", 60), sign("pw", "file:1", 60));
    for (token, session_status, link_status) in [
        (session.clone(), 200, 401),
        (link.clone(), 401, 200),
        (sign("pw", "file:2", 60), 401, 401),
        (sign("pw", "session", -5), 401, 401),
        (sign("old", "session", 60), 401, 401),
        (sign("old", "file:1", 60), 401, 401),
        ("99999999999.é".to_owned(), 401, 401),
        (String::new(), 401, 401),
    ] {
        let cookie = format!("librand_session={token}");
        let cookie = [("Cookie", cookie.as_str())];
        let state = rig.ask("GET", "/api/state", &cookie, "").await;
        assert_eq!(state.status.as_u16(), session_status, "{token}");
        let auth = rig.ask("GET", "/api/auth", &cookie, "").await.json();
        assert_eq!(auth["ok"], session_status == 200);
        let token = token.replace('é', "%C3%A9");
        for method in ["GET", "HEAD"] {
            let path = format!("/api/media/1/file/a.mp4?t={token}");
            let file = rig.ask(method, &path, &[], "").await;
            assert_eq!(file.status.as_u16(), link_status, "{token}");
        }
    }
    let delete = format!("/api/media/1?t={link}");
    let delete = rig.ask("DELETE", &delete, &[], "").await;
    delete.is(401, "Login required");
    let cookie = [("Cookie", &*format!("librand_session={session}"))];
    let logout = rig.ask("POST", "/api/logout", &cookie, "").await;
    let gone = "librand_session=; HttpOnly; Max-Age=0; Path=/; SameSite=lax";
    assert_eq!(logout.header("set-cookie"), gone);
}

#[tokio::test]
async fn ranges_and_validators_of_files() {
    let rig = rig("", no_thumbs());
    let data: Vec<u8> = (0..=249).cycle().take(1000).collect();
    let path = rig.dir.path().join("media/new/a.mp4");
    let store = |data: &[u8], seconds| {
        write(&path, data);
        let file = fs::File::options().write(true).open(&path).unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(seconds);
        file.set_modified(time).unwrap();
    };
    store(&data, 1_600_000_000);
    write(&path.with_file_name("empty.mp3"), b"");
    rig.add("new").await;
    let (url, empty) = (rig.item("a").await.1, rig.item("empty").await.1);
    let ask = async |method: &str, url: &str, range: &str, tag: &str| {
        let headers = [("Range", range), ("If-Range", tag)];
        let given = headers.into_iter().filter(|(_, value)| !value.is_empty());
        rig.ask(method, url, &given.collect::<Vec<_>>(), "").await
    };
    for (url, range, status, shown, part) in [
        (&url, "", 200, "", 0..1000),
        (&url, "bytes=-5", 206, "bytes 995-999/1000", 995..1000),
        (&url, "bytes=990-5000", 206, "bytes 990-999/1000", 990..1000),
        (&url, "bytes=1000-", 416, "bytes */1000", 0..0),
        (&empty, "", 200, "", 0..0),
        (&empty, "bytes=0-", 416, "bytes */0", 0..0),
    ] {
        let got = ask("GET", url, range, "").await;
        assert_eq!(got.status.as_u16(), status, "{range}");
        let content_range = got.headers.get("content-range");
        assert_eq!(content_range.map_or("", |it| it.to_str().unwrap()), shown);
        assert_eq!(got.body, data[part.clone()], "{range}");
        if status != 416 {
            assert_eq!(got.header("content-length"), part.len().to_string());
            assert_eq!(got.header("accept-ranges"), "bytes");
        }
        let head = ask("HEAD", url, range, "").await;
        assert_eq!((head.status, head.headers), (got.status, got.headers));
        assert!(head.body.is_empty());
    }
    let malformed = ask("GET", &url, "bytes=5-2", "").await;
    malformed.is(400, "Malformed Range header");

    let many = ask("GET", &url, "bytes=0-1, 100-103,-2", "").await;
    assert_eq!(many.status, StatusCode::PARTIAL_CONTENT);
    let (kind, boundary) = many.header("content-type").split_once("=").unwrap();
    assert_eq!(kind, "multipart/byteranges; boundary");
    let mut expected = Vec::new();
    for (shown, part) in [("0-1", 0..2), ("100-103", 100..104), ("998-999", 998..1000)] {
        let head = format!(
            "--{boundary}\r\nContent-Type: video/mp4\r\nContent-Range: bytes {shown}/1000\r\n\r\n"
        );
        expected.extend([head.as_bytes(), &data[part], b"\r\n"].concat());
    }
    expected.extend(format!("--{boundary}--").bytes());
    assert_eq!(many.body, expected);

    let first = rig.get(&url).await;
    let (etag, modified) = (first.header("etag"), first.header("last-modified"));
    assert_eq!(modified, "Sun, 13 Sep 2020 12:26:40 GMT");
    let weak = format!("W/{etag}");
    let old = "Mon, 01 Jan 2001 00:00:00 GMT";
    for (length, tags) in [(10, [etag, modified]), (1000, [&weak, old])] {
        for tag in tags {
            let part = ask("GET", &url, "bytes=0-9", tag).await;
            assert_eq!(part.body.len(), length, "{tag}");
        }
    }
    // Sent as it is now, also without a scan.
    store(b"changed", 1_600_000_100);
    let changed = ask("GET", &url, "bytes=0-2", etag).await;
    assert_eq!(&changed.body[..], b"changed");
    assert_ne!(changed.header("etag"), etag);
}

#[tokio::test]
async fn types_and_names_of_files() {
    let rig = rig("", no_thumbs());
    let table = "a mkv video/x-matroska false =\"a.mkv\"
        b;c=d MP4 video/mp4 true *=utf-8''b%3Bc%3Dd.MP4
        é日 flac audio/flac true *=utf-8''%C3%A9%E6%97%A5.flac
        e divx application/octet-stream false =\"e.divx\"";
    let files: Vec<[&str; 5]> = rows(table).collect();
    for [title, ext, ..] in &files {
        let name = format!("media/new/{title}.{ext}");
        write(&rig.dir.path().join(name), b"");
    }
    rig.add("new").await;
    for [title, _, kind, playable, shown] in files {
        let (item, url) = rig.item(title).await;
        assert_eq!(item["playable"].to_string(), playable, "{title}");
        for (download, how) in [("False", "inline"), ("1", "attachment")] {
            let got = rig.get(&format!("{url}&download={download}")).await;
            assert_eq!(got.header("content-type"), kind, "{title}");
            let expected = format!("{how}; filename{shown}");
            assert_eq!(got.header("content-disposition"), expected);
        }
        rig.get(&format!("{url}&download=maybe")).await.is(422, "");
    }
}

#[tokio::test]
async fn rolls_that_cannot_be_and_history_indexes() {
    let rig = rig("", no_thumbs());
    let roll = async |body| rig.post("/api/roll", body).await;
    let empty = roll(json!({})).await;
    empty.is(409, "The library is empty. Add a folder first.");
    rig.add("shows").await;
    let nothing = "No library items match the current search and filters.";
    roll(json!({"query": "nope"})).await.is(409, nothing);
    let neither = roll(json!({"video": false, "audio": false})).await;
    neither.is(400, "At least one media type must stay selected");
    assert_eq!(rig.state().await["rolls"], 0);

    for query in ["01", "02", "ep"] {
        roll(json!({ "query": query })).await.json();
    }
    for (asked, index, query) in [(0, 0, "01"), (2, 2, "ep"), (-1, 2, "ep"), (-3, 0, "01")] {
        let roll = rig.get(&format!("/api/history/{asked}")).await.json();
        let found = json!([roll["index"], roll["count"], roll["info"]["query"]]);
        assert_eq!(found, json!([index, 3, query]), "{asked}");
    }
    for asked in [3, -4, i64::MIN] {
        let answer = rig.get(&format!("/api/history/{asked}")).await;
        answer.is(404, "No such roll");
    }

    let karma = || {
        let items = rig.app.library.items_by_ids(&[1, 2]).unwrap();
        [&items[0], &items[1]].map(|item| (item.last_picked > 0.0, item.pick_count))
    };
    assert_eq!(karma(), [(true, 2); 2]);
    rig.ask("POST", "/api/karma/reset", &[], "").await.json();
    assert_eq!(karma(), [(false, 0); 2]);
    for _ in 0..2 {
        rig.ask("DELETE", "/api/history", &[], "").await.json();
        assert_eq!(rig.state().await["rolls"], 0);
    }
}

#[tokio::test]
async fn a_config_folder_of_an_older_version() {
    let dir = folder();
    let base = real_path(dir.path()).unwrap();
    write(&base.join("private/secret.mp4"), b"x");
    // With the separators of the system.
    let place = |name: &str| {
        let path: PathBuf = base.join(name).components().collect();
        path.to_str().unwrap().to_owned()
    };
    let outside = place("private");
    let settings = json!({
        "paths": [place("media/shows"), outside, place("media/gone")],
        "grid_rows": 7, "theme": null, "rescan_on_start": false, "from_the_future": {"a": [1]},
    });
    let info = json!({"query": "ä", "extra": [1, null]});
    let paths = [place("media/shows/ep 01.mp4"), place("media/gone.mp4")];
    let roll = json!({"paths": paths, "rows": 1, "cols": 2, "info": info});
    let history = json!({"version": 2, "batches": vec![roll; 500]}).to_string();
    let file = base.join("config/settings.json");
    write(&file, settings.to_string().as_bytes());
    write(&base.join("config/history.json"), history.as_bytes());

    let rig = open(dir, "", no_thumbs());
    rig.app.start().unwrap();
    assert!(!rig.app.scanner.running() && rig.state().await["total"] == 0);
    rig.app.settings.set("rescan_on_start", true);
    rig.app.start().unwrap();
    rig.idle_scanner().await;
    let state = rig.state().await;
    let folders = [("shows", true), (&outside, true), ("gone", false)];
    let folders = folders.map(|(path, exists)| json!({"path": path, "exists": exists}));
    assert_eq!(state["folders"], json!(folders));
    assert_eq!(state["settings"]["theme"], "system");

    let (secret, link) = rig.item("secret").await;
    let item = format!("/api/media/{}", secret["id"]);
    let thumb = format!("{item}/thumb");
    for (method, path) in [("GET", link), ("GET", thumb), ("DELETE", item)] {
        let answer = rig.ask(method, &path, &[], "").await;
        answer.is(403, "Outside the media folder");
    }

    // What an old roll does not know is null.
    let past = rig.get("/api/history").await.json();
    let oldest = json!({"index": 0, "rolled": null, "query": "ä", "ignore_case": null,
                        "video": null, "audio": null, "items": 2});
    assert_eq!(past["rolls"][499], oldest);
    let shown = rig.get("/api/history/0").await.json();
    assert_eq!((&shown["info"], &shown["missing"]), (&info, &json!(1)));
    rig.post("/api/roll", json!({})).await.json();
    let newest = rig.get("/api/history/-1").await.json();
    let newest = ["index", "count", "rows", "cols"].map(|key| newest[key].clone());
    assert_eq!(newest, [499, 500, 2, 3]);

    rig.remove(&outside).await;
    let stored: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(stored["from_the_future"], settings["from_the_future"]);
    assert_eq!(stored["paths"].as_array().unwrap().len(), 2);
}

/// The next page goes on where it was, whatever left or came meanwhile.
#[tokio::test]
async fn cursors_of_the_feed() {
    let rig = rig("", no_thumbs());
    rig.add("shows").await;
    rig.add("music").await;
    let feed = async |after: &Value| {
        let body = json!({"seed": "s1", "after": after});
        let page = rig.post("/api/feed", body).await.json();
        let ids = page["items"].as_array().unwrap().iter();
        (ids.map(|item| item["id"].clone()).collect::<Vec<_>>(), page)
    };
    let (ids, whole) = feed(&Value::Null).await;
    let cursor = &whole["items"][0]["key"];
    for gone in [&ids[1], &ids[0]] {
        let item = format!("/api/media/{gone}");
        rig.ask("DELETE", &item, &[], "").await.json();
        assert_eq!(feed(cursor).await.0, ids[2..]);
    }
    for n in 0..8 {
        write(&rig.dir.path().join(format!("media/new/{n}.mp4")), b"x");
    }
    rig.add("new").await;
    // The scan also found the two that were removed.
    let (ids, all) = feed(&Value::Null).await;
    let items = all["items"].as_array().unwrap().iter();
    let before = items.filter(|item| item["key"].as_str() <= cursor.as_str());
    assert_eq!(ids.len(), 11);
    assert_eq!(feed(cursor).await.0, ids[before.count()..]);
}

#[tokio::test]
async fn folders_of_the_library() {
    let rig = rig("", no_thumbs());
    for name in ["b", "A", "C", ".hidden"] {
        write(&rig.dir.path().join("media/sort").join(name).join("x"), b"");
    }
    write(&rig.dir.path().join("media/sort/file.mp4"), b"x");
    let dir = |name| json!({"name": name, "path": format!("sort/{name}"), "in_library": false});
    let dirs = ["A", "b", "C"].map(dir);
    let sorted = json!({"path": "sort", "parent": "", "in_library": false, "dirs": dirs});
    assert_eq!(rig.get("/api/browse?path=sort").await.json(), sorted);
    for [path, tidy] in rows("/shows/ shows\nsort%5CA sort/A\nshows/../music music\nshows/..\n/") {
        let found = rig.get(&format!("/api/browse?path={path}")).await.json();
        assert_eq!(found["path"], tidy, "{path}");
    }

    // The last one is the media folder itself.
    for path in ["music", "/shows/", ""] {
        rig.add(path).await;
    }
    assert_eq!(rig.state().await["total"], 4);
    assert_eq!(rig.get("/api/browse").await.json()["in_library"], true);
    let known = (409, "That folder is already in your library.");
    let none = (404, "Folder not found");
    let not_known = (404, "Folder is not in the library");
    for (route, path, (status, detail)) in [
        ("folders", "shows/../music", known),
        ("folders", "/", known),
        ("folders", "no such folder", none),
        ("folders", "shows/ep 01.mp4", none),
        ("folders/remove", "sort", not_known),
        ("folders/remove", "../private", not_known),
        ("folders/remove", "a\0b", not_known),
    ] {
        let route = format!("/api/{route}");
        let answer = rig.post(&route, json!({ "path": path })).await;
        answer.is(status, detail);
    }
    // In the order they were added.
    let mut left = vec!["music", "shows", ""];
    for (path, total) in [("", 3), ("/music", 2), ("shows", 0)] {
        let folders = &rig.state().await["folders"];
        let folders = folders.as_array().unwrap().iter();
        assert_eq!(folders.map(|it| &it["path"]).collect::<Vec<_>>(), left);
        rig.remove(path).await;
        assert_eq!(rig.state().await["total"], total, "{path}");
        left.retain(|known| *known != path.trim_matches('/'));
    }
}

/// A share that is not mounted must not empty the library.
#[tokio::test]
async fn a_missing_folder_removes_nothing() {
    let rig = rig("", no_thumbs());
    rig.add("shows").await;
    rig.add("music").await;
    let base = rig.dir.path();
    fs::rename(base.join("media/music"), base.join("away")).unwrap();
    rig.post("/api/scan", json!({})).await.json();
    rig.idle_scanner().await;
    let state = rig.state().await;
    let status = &state["scan"];
    assert_eq!(json!([status["removed"], status["total"]]), json!([0, 3]));
    let message = status["message"].as_str().unwrap();
    assert!(message.ends_with(" — 1 folder(s) unreadable, nothing removed"));
    assert_eq!(state["folders"][1]["exists"], false);
    let file = rig.get(&rig.item("track").await.1).await;
    file.is(404, "File is gone — rescan the library");
    rig.remove("music").await;
    assert_eq!(rig.state().await["total"], 2);
}

#[cfg(unix)]
#[tokio::test]
async fn links_and_names_that_are_not_unicode() {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let rig = rig("", no_thumbs());
    let media = rig.dir.path().join("media");
    let odd = |name: &[u8]| media.join(std::ffi::OsStr::from_bytes(name));
    write(&odd(b"odd\xff/lost.mp4"), b"x");
    write(&odd(b"shows/odd\xff.mp4"), b"x");
    symlink("shows", media.join("again")).unwrap();
    rig.add("shows").await;
    assert_eq!(rig.state().await["total"], 2);

    let again = rig.post("/api/folders", json!({ "path": "again" })).await;
    again.is(409, "That folder is already in your library.");
    let dir = |name, known| json!({"name": name, "path": name, "in_library": known});
    let dirs = json!([dir("again", true), dir("music", false), dir("shows", true)]);
    assert_eq!(rig.get("/api/browse").await.json()["dirs"], dirs);
}

#[cfg(unix)]
#[tokio::test]
async fn an_unreadable_folder_removes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let rig = rig("", no_thumbs());
    rig.add("shows").await;
    let shows = rig.dir.path().join("media/shows");
    let allow = |mode| fs::set_permissions(&shows, fs::Permissions::from_mode(mode)).unwrap();
    allow(0);
    if fs::read_dir(&shows).is_ok() {
        println!("skipped: root may read everything");
        return;
    }
    let refused = rig.get("/api/browse?path=shows").await;
    rig.post("/api/scan", json!({})).await.json();
    rig.idle_scanner().await;
    // Before the checks, so that the folder can be deleted.
    allow(0o755);
    refused.is(403, "Cannot read folder: Permission denied");
    let status = &rig.state().await["scan"];
    assert_eq!(json!([status["removed"], status["total"]]), json!([0, 2]));
}

#[tokio::test]
async fn clearing_and_retrying_thumbnails() {
    let (options, made, gate) = fake_ffmpeg();
    gate.store(true, Ordering::Relaxed);
    let rig = rig("", options);
    rig.add("shows").await;
    // The shape the feed knows at first, once everything it asked for is made.
    let failed = async || {
        let shape = rig.item("ep 02").await.0["ar"].clone();
        until(|| rig.app.thumbs.queued() == 0).await;
        shape
    };
    failed().await;
    rig.change(json!({"theme": "dark"})).await;
    assert_eq!((failed().await, made.lock().len()), (json!(0.0), 2));
    // Another quality is worth another try.
    rig.change(json!({"thumb_width": 256})).await;
    assert_eq!((failed().await, made.lock().len()), (Value::Null, 3));

    let stats = rig.get("/api/thumbs/stats").await.json();
    let expected = json!({"count": 1, "bytes": jpeg().len(), "queued": 0, "prepare": "off"});
    assert_eq!(stats, expected);
    for removed in [1, 0] {
        let cleared = rig.ask("POST", "/api/thumbs/clear", &[], "").await;
        assert_eq!(cleared.json(), json!({ "removed": removed }));
    }
    let id = &rig.item("ep 01").await.0["id"];
    let thumb = rig.get(&format!("/api/media/{id}/thumb")).await;
    assert_eq!(thumb.body, jpeg());
    assert_eq!(thumb.header("cache-control"), "private, max-age=604800");
}

#[tokio::test]
async fn a_rescan_starts_when_its_time_has_come() {
    let rig = rig("", no_thumbs());
    let later = |seconds: f64| rig.app.scanner.status().last_finished.unwrap() + seconds;
    rig.change(json!({"rescan_interval_sec": 900})).await;
    assert!(!rig.app.rescan_if_due(f64::MAX), "there is no folder");
    rig.add("shows").await;
    fs::remove_file(rig.dir.path().join("media/shows/ep 01.mp4")).unwrap();
    assert!(!rig.app.rescan_if_due(later(899.0)));
    assert_eq!(rig.state().await["total"], 2);
    assert!(rig.app.rescan_if_due(later(901.0)));
    rig.idle_scanner().await;
    assert_eq!(rig.state().await["total"], 1);
    rig.change(json!({"rescan_interval_sec": 0})).await;
    assert!(!rig.app.rescan_if_due(later(1e9)), "switched off");
}
