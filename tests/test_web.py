import sys
import time

import pytest
from fastapi.testclient import TestClient

from librand.web.app import create_app
from librand.web.config import from_env

FILTERS = {"query": "", "ignore_case": True, "video": True, "audio": True}


def make_media(root):
    for rel in ["shows/ep 01.mp4", "shows/ep 02.mkv", "music/track.mp3", "other/readme.txt"]:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(bytes(range(256)) * 4)


def wait_scan(client):
    for _ in range(100):
        status = client.get("/api/scan").json()
        if not status["running"]:
            return status
        time.sleep(0.05)
    raise AssertionError("scan did not finish")


@pytest.fixture
def media(tmp_path):
    root = tmp_path / "media"
    make_media(root)
    return root


def client_for(tmp_path, media, password=""):
    config = from_env(config_dir=str(tmp_path / "config"), media_root=str(media),
                      password=password, secret="s" * 64)
    return TestClient(create_app(config))


def test_full_flow(tmp_path, media):
    with client_for(tmp_path, media) as c:
        assert c.get("/api/auth").json() == {"required": False, "ok": True}
        names = [d["name"] for d in c.get("/api/browse").json()["dirs"]]
        assert names == ["music", "other", "shows"]
        assert c.post("/api/folders", json={"path": "shows"}).status_code == 200
        wait_scan(c)
        assert c.post("/api/folders", json={"path": "music"}).status_code == 200
        assert c.post("/api/folders", json={"path": "music"}).status_code == 409
        wait_scan(c)
        state = c.get("/api/state").json()
        assert state["total"] == 3 and [f["path"] for f in state["folders"]] == ["shows", "music"]

        count = c.post("/api/count", json={**FILTERS, "query": "ep | track", "audio": False})
        assert count.json() == {"matched": 2, "total": 3}

        assert c.post("/api/settings", json={"grid_rows": 1, "grid_cols": 2}).status_code == 200
        rolled = c.post("/api/roll", json=FILTERS).json()
        assert rolled == {"index": 0, "count": 2}
        roll = c.get("/api/history/-1").json()
        assert (roll["rows"], roll["cols"], len(roll["items"])) == (1, 2, 2)
        item = roll["items"][0]

        ranged = c.get(item["file"], headers={"Range": "bytes=0-9"})
        assert ranged.status_code == 206 and len(ranged.content) == 10

        assert c.post("/api/layout", json={"rows": 1, "cols": 1, "batch": 0}).status_code == 200
        assert c.get("/api/history/0").json()["rows"] == 1

        assert c.delete(f"/api/media/{item['id']}").status_code == 200
        assert c.get("/api/state").json()["total"] == 2
        assert c.post("/api/folders/remove", json={"path": "music"}).status_code == 200
        wait_scan(c)
        assert c.delete("/api/history").status_code == 200
        assert c.get("/api/state").json()["rolls"] == 0


def test_rejects_paths_outside_media(tmp_path, media):
    with client_for(tmp_path, media) as c:
        for bad in ["..", "../..", "shows/../../x", "/../etc"]:
            assert c.get("/api/browse", params={"path": bad}).status_code in (400, 404)
        assert c.post("/api/folders", json={"path": ".."}).status_code == 400


def test_settings_validation(tmp_path, media):
    with client_for(tmp_path, media) as c:
        assert c.post("/api/settings", json={"grid_rows": 7}).status_code == 400
        assert c.post("/api/settings", json={"karma_mode": "chaos"}).status_code == 400
        assert c.post("/api/settings", json={"paths": ["/etc"]}).status_code == 400
        assert c.post("/api/settings", json={"thumb_width": 9999}).status_code == 200
        assert c.get("/api/state").json()["settings"]["thumb_width"] == 768


def test_password_protects_api_but_not_player_links(tmp_path, media):
    with client_for(tmp_path, media, password="hunter2") as c:
        assert c.get("/api/state").status_code == 401
        assert c.post("/api/login", json={"password": "nope"}).status_code == 401
        assert c.post("/api/login", json={"password": "hunter2"}).status_code == 200
        c.post("/api/folders", json={"path": "shows"})
        wait_scan(c)
        c.post("/api/roll", json=FILTERS)
        item = c.get("/api/history/-1").json()["items"][0]

    with client_for(tmp_path, media, password="hunter2") as anon:
        assert anon.get("/api/state").status_code == 401
        assert anon.get(item["file"]).status_code == 200
        tampered = item["file"].replace(f"/media/{item['id']}/", f"/media/{item['id'] + 1}/")
        assert anon.get(tampered).status_code == 401
        no_token = item["file"].split("?")[0]
        assert anon.get(no_token).status_code == 401

    with client_for(tmp_path, media, password="changed") as other:
        assert other.get(item["file"]).status_code == 401


def test_null_byte_and_cross_site_writes_are_refused(tmp_path, media):
    with client_for(tmp_path, media) as c:
        assert c.get("/api/browse", params={"path": "a\x00b"}).status_code == 400
        assert c.post("/api/folders", json={"path": "shows\x00"}).status_code == 400
        evil = {"Origin": "http://evil.example"}
        assert c.post("/api/karma/reset", headers=evil).status_code == 403
        same = {"Origin": "http://testserver"}
        assert c.post("/api/karma/reset", headers=same).status_code == 200


def test_player_link_only_opens_its_file(tmp_path, media):
    with client_for(tmp_path, media, password="pw") as c:
        c.post("/api/login", json={"password": "pw"})
        c.post("/api/folders", json={"path": "shows"})
        wait_scan(c)
        c.post("/api/roll", json=FILTERS)
        item = c.get("/api/history/-1").json()["items"][0]
    token = item["file"].split("?t=")[1]
    with client_for(tmp_path, media, password="pw") as anon:
        assert anon.head(item["file"]).status_code == 200
        assert anon.get(f"/api/media/{item['id']}/thumb?t={token}").status_code == 401


@pytest.mark.skipif(sys.platform == "win32", reason="symlinks need admin rights on Windows")
def test_symlinks_out_of_media_are_refused(tmp_path, media):
    outside = tmp_path / "outside"
    outside.mkdir()
    (outside / "secret.mp4").write_bytes(b"x" * 100)
    (media / "escape").symlink_to(outside, target_is_directory=True)
    (media / "shows" / "leak.mp4").symlink_to(outside / "secret.mp4")
    with client_for(tmp_path, media) as c:
        assert c.get("/api/browse", params={"path": "escape"}).status_code == 400
        assert c.post("/api/folders", json={"path": "escape"}).status_code == 400
        c.post("/api/folders", json={"path": "shows"})
        wait_scan(c)
        c.post("/api/settings", json={"grid_rows": 1, "grid_cols": 3})
        c.post("/api/roll", json=FILTERS)
        items = c.get("/api/history/-1").json()["items"]
        leak = next(it for it in items if it["name"] == "leak.mp4")
        assert c.get(leak["file"]).status_code == 403


def test_thumbnails_are_generated_once_and_failures_cached(tmp_path, media, monkeypatch):
    from librand.core import media as media_mod

    calls = []

    def fake_frame(_ffmpeg, _ffprobe, src, dst, _width):
        calls.append(src)
        if src.endswith(".mkv"):
            return False
        with open(dst, "wb") as fh:
            fh.write(b"\xff\xd8" + b"0" * 1000)
        return True

    monkeypatch.setattr(media_mod, "extract_video_frame_ffmpeg", fake_frame)
    monkeypatch.setattr(media_mod, "resolve_tool", lambda _cfg, name: f"/fake/{name}")
    with client_for(tmp_path, media) as c:
        c.post("/api/folders", json={"path": "shows"})
        wait_scan(c)
        c.post("/api/settings", json={"grid_rows": 1, "grid_cols": 2})
        c.post("/api/roll", json=FILTERS)
        items = {it["ext"]: it for it in c.get("/api/history/-1").json()["items"]}
        for _ in range(2):
            assert c.get(f"/api/media/{items['mp4']['id']}/thumb").status_code == 200
            assert c.get(f"/api/media/{items['mkv']['id']}/thumb").status_code == 204
        assert len(calls) == 2


def test_player_links_survive_double_decoding(tmp_path):
    from urllib.parse import quote, unquote

    root = tmp_path / "media"
    (root / "Shows [2024]").mkdir(parents=True)
    name = f"Ep 01 {chr(0x2013)} Caf{chr(0xE9)} & Co #1 (50%).MP4"  # en dash, e-acute
    (root / "Shows [2024]" / name).write_bytes(b"x" * 64)
    with client_for(tmp_path, root, password="pw") as c:
        c.post("/api/login", json={"password": "pw"})
        c.post("/api/folders", json={"path": "Shows [2024]"})
        wait_scan(c)
        c.post("/api/roll", json=FILTERS)
        link = c.get("/api/history/-1").json()["items"][0]["file"]
    assert link.split("?")[0].endswith("/file/Ep-01-Cafe-Co-1-50.mp4")
    assert unquote(unquote(quote(link, safe=""))) == link  # iOS apps may decode twice
    with client_for(tmp_path, root, password="pw") as anon:
        got = anon.get(link)
        assert got.status_code == 200
        assert "Caf%C3%A9" in got.headers["content-disposition"]  # real name kept


def _feed(c, **kw):
    body = {**FILTERS, "seed": "s1", "cycle": 0, "after": None, "limit": 2, **kw}
    return c.post("/api/feed", json=body)


def test_feed_pages_cover_the_pool_once_and_write_nothing(tmp_path, media):
    with client_for(tmp_path, media) as c:
        c.post("/api/folders", json={"path": "shows"})
        c.post("/api/folders", json={"path": "music"})
        wait_scan(c)
        seen, after = [], None
        while True:
            page = _feed(c, after=after).json()
            assert page["pool"] == 3
            seen += [it["id"] for it in page["items"]]
            if not page["more"]:
                break
            after = page["items"][-1]["key"]
        assert sorted(seen) == sorted(set(seen)) and len(seen) == 3
        again = [it["id"] for it in _feed(c, limit=60).json()["items"]]
        assert again == seen  # same seed + cycle = same order
        other = [it["id"] for it in _feed(c, limit=60, cycle=1).json()["items"]]
        assert sorted(other) == sorted(seen)  # the next cycle is a fresh shuffle of the same pool
        music = _feed(c, limit=60, query="track").json()
        assert [it["name"] for it in music["items"]] == ["track.mp3"] and music["pool"] == 1
        state = c.get("/api/state").json()
        assert state["rolls"] == 0


def test_feed_cursor_survives_removed_items(tmp_path, media):
    with client_for(tmp_path, media) as c:
        c.post("/api/folders", json={"path": "shows"})
        c.post("/api/folders", json={"path": "music"})
        wait_scan(c)
        full = [it["id"] for it in _feed(c, limit=60).json()["items"]]
        first = _feed(c, limit=1).json()
        assert c.delete(f"/api/media/{full[1]}").status_code == 200
        after = first["items"][0]["key"]
        rest = [it["id"] for it in _feed(c, limit=60, after=after).json()["items"]]
        assert rest == full[2:]


def test_feed_validation_and_items_refresh(tmp_path, media):
    with client_for(tmp_path, media, password="pw") as c:
        assert _feed(c).status_code == 401
        c.post("/api/login", json={"password": "pw"})
        assert _feed(c, limit=61).status_code == 422
        assert _feed(c, seed="x" * 33).status_code == 422
        assert _feed(c, video=False, audio=False).status_code == 400
        c.post("/api/folders", json={"path": "shows"})
        wait_scan(c)
        ids = [it["id"] for it in _feed(c, limit=60).json()["items"]]
        got = c.post("/api/items", json={"ids": [ids[1], 999, ids[0]]}).json()["items"]
        assert [it["id"] for it in got] == [ids[1], ids[0]] and "?t=" in got[0]["file"]


def _jpeg(width, height):
    frame = b"\xff\xc0" + (17).to_bytes(2, "big") + b"\x08" + height.to_bytes(2, "big") \
        + width.to_bytes(2, "big") + b"\x03" + b"\x00" * 9
    return b"\xff\xd8" + frame + b"\xff\xda" + b"\x00" * 1000


def _thumbs(tmp_path, monkeypatch, workers=1):
    import threading

    from librand.core.store import SettingsStore
    from librand.database import MediaItem
    from librand.web import state as state_mod

    monkeypatch.setattr(state_mod, "THUMB_WORKERS", workers)
    thumbs = state_mod.Thumbnails(tmp_path / "cache", SettingsStore(tmp_path / "s.json"))
    order, gate = [], threading.Event()

    def generate(item, dst, _width):
        order.append(item.title)
        gate.wait(5)
        if item.title.startswith("bad"):
            return False
        with open(dst, "wb") as fh:
            fh.write(_jpeg(160, 90))
        return True

    thumbs._generate = generate
    items = {t: MediaItem(i, f"/m/{t}.mp4", t, "video", 1, 1.0, 0, 0)
             for i, t in enumerate(["a", "b", "c", "d", "e", "f", "g", "bad"])}
    return state_mod, thumbs, items, order, gate


def test_thumbnail_queue_serves_screens_first_and_each_file_once(tmp_path, monkeypatch):
    st, thumbs, it, order, gate = _thumbs(tmp_path, monkeypatch)
    first = thumbs.submit(it["a"], st.PRIO_IDLE)
    for _ in range(100):  # a is running
        if order:
            break
        time.sleep(0.01)
    thumbs.submit(it["b"], st.PRIO_AHEAD)
    c_idle = thumbs.submit(it["c"], st.PRIO_IDLE)
    thumbs.submit(it["d"], st.PRIO_NOW)
    assert thumbs.submit(it["c"], st.PRIO_NOW) is c_idle  # same job, moved up
    thumbs.prefetch([it["e"], it["f"]])
    thumbs.prefetch([it["f"], it["g"], it["b"]])  # e is no longer ahead: dropped
    gate.set()
    assert first.result(5) is True
    deadline = time.time() + 5
    while thumbs.stats()["queued"] and time.time() < deadline:
        time.sleep(0.01)
    assert order[:3] == ["a", "d", "c"]
    assert sorted(order[3:]) == ["b", "f", "g"] and len(order) == 6
    shapes = thumbs.ratios_for([it["a"], it["e"]])
    assert shapes == {it["a"].id: 1.7778, it["e"].id: None}
    thumbs.stop()


def test_thumbnail_failures_are_remembered_as_no_shape(tmp_path, monkeypatch):
    import asyncio

    _st, thumbs, it, order, gate = _thumbs(tmp_path, monkeypatch, workers=2)
    gate.set()

    async def both():
        return await asyncio.gather(thumbs.get(it["bad"]), thumbs.get(it["bad"]),
                                    thumbs.get(it["a"]), thumbs.get(it["a"]))

    bad1, bad2, a1, a2 = asyncio.run(both())
    assert bad1 is None and bad2 is None and a1 == a2 and a1.is_file()
    assert sorted(order) == ["a", "bad"]  # concurrent requests share one job
    assert thumbs.ratios_for([it["bad"], it["a"]]) == {it["bad"].id: 0, it["a"].id: 1.7778}
    assert asyncio.run(thumbs.get(it["bad"])) is None and len(order) == 2
    thumbs.clear_failures()
    assert thumbs.ratios_for([it["bad"]]) == {it["bad"].id: None}
    thumbs.stop()


def test_feed_items_carry_thumbnail_shapes_and_queue_the_next_ones(tmp_path, media, monkeypatch):
    from librand.core import media as media_mod

    made = []

    def fake_frame(_ffmpeg, _ffprobe, src, dst, _width):
        made.append(src)
        if src.endswith(".mkv"):
            return False
        with open(dst, "wb") as fh:
            fh.write(_jpeg(320, 180))
        return True

    monkeypatch.setattr(media_mod, "extract_video_frame_ffmpeg", fake_frame)
    monkeypatch.setattr(media_mod, "resolve_tool", lambda _cfg, name: f"/fake/{name}")
    with client_for(tmp_path, media) as c:
        c.post("/api/folders", json={"path": "shows"})
        wait_scan(c)
        first = _feed(c, limit=1).json()
        assert "ar" in first["items"][0]
        deadline = time.time() + 5  # page + look-ahead are made in the background
        while (len(made) < 2 or c.get("/api/thumbs/stats").json()["queued"]) and time.time() < deadline:
            time.sleep(0.02)
        shapes = {it["ext"]: it["ar"] for it in _feed(c, limit=60).json()["items"]}
        assert shapes == {"mp4": 1.7778, "mkv": 0}
        ids = [it["id"] for it in _feed(c, limit=60).json()["items"]]
        again = c.post("/api/items", json={"ids": ids}).json()["items"]
        assert sorted(it["ar"] for it in again) == [0, 1.7778]
        assert c.get(f"/api/media/{ids[0]}/thumb").status_code in (200, 204)
        assert sorted(made) == sorted(set(made))  # nothing was made twice
