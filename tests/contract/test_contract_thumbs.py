"""Thumbnails made by the real ffmpeg, their shapes in the feed, the cache and look-ahead."""

import hashlib
import json
import os
import shutil
from concurrent.futures import ThreadPoolExecutor

import pytest
from contract_harness import (
    DEFAULT_SETTINGS,
    FFMPEG,
    Server,
    feed,
    jpeg_size,
    library,
    ok,
    poll,
    posix_only,
    python_bug,
    refused,
    set_settings,
    use_folders,
)

SHAPES = {  # as the browser shows them; 0 = there is no thumbnail
    "clip.mp4": 1.7778, "wide.mp4": 1.7778, "Tall É.mp4": 0.5625, "anamorphic.mp4": 2.0,
    "cover.flac": 2.0, "big.flac": 2.0, "silent.flac": 0, "broken.mkv": 0,
}
SONGS = {name: shape for name, shape in SHAPES.items() if name.endswith(".flac")}
GOOD = [name for name, shape in SHAPES.items() if shape]


@pytest.fixture(scope="module")
def maker(real_media, tmp_path_factory):
    server = Server(tmp_path_factory.mktemp("thumbs") / "config", real_media)
    yield server
    server.stop()


@pytest.fixture
def t(maker):
    """Its client, reset: "songs" indexed (one ffmpeg call each, a video takes two or three),
    nothing cached, default settings."""
    client = maker.http
    set_settings(client, **DEFAULT_SETTINGS)
    use_folders(client, "songs")
    idle(client)
    ok(client.post("/api/thumbs/clear"))
    return client


def stats(client):
    return ok(client.get("/api/thumbs/stats"))


def idle(client):
    poll(lambda: stats(client)["queued"] == 0, "thumbnails still queued", every=0.05)
    return stats(client)


def shapes(client, **kw):
    return {name: item["ar"] for name, item in library(client, **kw).items()}


def thumb(client, item):
    return client.get(f"/api/media/{item['id']}/thumb?v={item['v']}-512")


def test_thumbnails(maker, t):
    assert ok(t.get("/api/state"))["ffmpeg"] is True
    use_folders(t, "songs", "clips")
    items = library(t)
    assert set(items) == set(SHAPES)
    sizes = {}
    with ThreadPoolExecutor(len(items)) as pool:
        answers = dict(zip(items, pool.map(lambda i: thumb(t, i), items.values()), strict=True))
    for name, got in answers.items():
        if name in GOOD:
            assert got.status_code == 200 and got.headers["content-type"] == "image/jpeg"
            assert got.headers["cache-control"] == "private, max-age=604800"
            assert got.headers["content-length"] == str(len(got.content))
            sizes[name] = jpeg_size(got.content)
        else:
            assert got.status_code == 204 and got.content == b""
            assert got.headers["cache-control"] == "private, max-age=600"
    # Never enlarged; at most thumb_width wide; square pixels.
    assert sizes == {"clip.mp4": (320, 180), "wide.mp4": (512, 288), "Tall É.mp4": (90, 160),
                     "anamorphic.mp4": (360, 180), "cover.flac": (200, 100), "big.flac": (512, 256)}

    idle(t)
    files = list(maker.thumbs_dir.glob("*.jpg"))
    now = stats(t)
    assert now == {"count": len(GOOD), "bytes": sum(f.stat().st_size for f in files), "queued": 0,
                   "prepare": "off"}
    assert shapes(t) == SHAPES
    # Rolls and items by id know the shapes, too.
    got = ok(t.post("/api/items", json={"ids": [items["clip.mp4"]["id"],
                                                items["silent.flac"]["id"]]}))
    assert [i["ar"] for i in got["items"]] == [1.7778, 0]


def test_the_cache_uses_the_same_names_everywhere(maker, t):
    """A cache made by one implementation is found by the other. The time is part of the name
    as Python prints it: "1700000000.0", never "1700000000"."""
    item = library(t, query="cover")["cover.flac"]
    assert thumb(t, item).status_code == 200
    idle(t)
    ((path, size, mtime),) = maker.query("SELECT path, size, mtime FROM media WHERE id = ?",
                                         item["id"])
    where = f"{os.path.normcase(path)}|{size}|{mtime}"
    file = hashlib.sha1(f"{where}|512|v2".encode()).hexdigest()
    assert (maker.thumbs_dir / f"{file}.jpg").is_file()
    shape = hashlib.sha1(f"{where}|v2".encode()).hexdigest()
    ((ar,),) = maker.query("SELECT ar FROM ratios WHERE key = ?", shape, db="cache/thumbs.db")
    assert ar == 2


def test_whole_seconds_in_cache_names(maker, t, real_media):
    path = real_media / "dated" / "song.flac"
    path.parent.mkdir()
    shutil.copy(real_media / "songs" / "cover.flac", path)
    os.utime(path, (1_700_000_000, 1_700_000_000))
    use_folders(t, "dated")
    assert thumb(t, library(t)["song.flac"]).status_code == 200
    where = os.path.normcase(os.path.realpath(path))
    key = f"{where}|{path.stat().st_size}|1700000000.0|512|v2"
    assert (maker.thumbs_dir / f"{hashlib.sha1(key.encode()).hexdigest()}.jpg").is_file()


def test_thumbnail_width(t):
    item = library(t, query="big")["big.flac"]
    for width in (256, 384, 768):
        set_settings(t, thumb_width=width)
        assert jpeg_size(thumb(t, item).content) == (width, width // 2)
    assert stats(t)["count"] >= 3  # each size is kept


def test_everyone_waits_for_the_same_thumbnail(maker, t):
    item = library(t, query="big")["big.flac"]
    with ThreadPoolExecutor(8) as pool:
        answers = list(pool.map(lambda _: thumb(maker.client(), item), range(8)))
    assert {a.status_code for a in answers} == {200}
    assert len({a.content for a in answers}) == 1
    idle(t)
    assert len(list(maker.thumbs_dir.iterdir())) == 1  # no leftovers of double work


def test_cached_thumbnails_are_not_made_again(maker, t):
    item = library(t, query="cover")["cover.flac"]
    first = thumb(t, item)
    idle(t)
    before = {f.name: f.stat().st_mtime_ns for f in maker.thumbs_dir.iterdir()}
    assert thumb(t, item).content == first.content
    ok(feed(t))
    idle(t)
    after = {f.name: f.stat().st_mtime_ns for f in maker.thumbs_dir.iterdir()}
    assert {name: after[name] for name in before} == before


def test_clear_cache(t):
    items = library(t)  # which also queues all of them
    assert idle(t)["count"] == 2
    assert ok(t.post("/api/thumbs/clear")) == {"removed": 2}
    assert ok(t.post("/api/thumbs/clear")) == {"removed": 0}
    assert stats(t) == {"count": 0, "bytes": 0, "queued": 0, "prepare": "off"}
    assert thumb(t, items["cover.flac"]).status_code == 200


def test_feed_makes_the_next_thumbnails(t):
    """One small page is enough: it and the cards after it are made in the background."""
    page = ok(feed(t, limit=1))
    assert page["more"] and page["items"][0]["ar"] is None
    assert idle(t)["count"] == 2
    assert shapes(t) == SONGS


def test_failures_are_remembered_until_the_quality_changes(t):
    silent = library(t, query="silent")["silent.flac"]
    assert thumb(t, silent).status_code == 204
    idle(t)
    assert shapes(t, query="silent") == {"silent.flac": 0}
    set_settings(t, thumb_width=256)
    assert shapes(t, query="silent") == {"silent.flac": None}  # worth another try


def test_prepare_all_thumbnails(t):
    assert stats(t)["prepare"] == "off"
    assert set_settings(t, thumb_prepare=True) == ["thumb_prepare"]
    poll(lambda: stats(t)["prepare"] in ("done", "disk full"), "preparation did not finish",
         every=0.05)
    done = stats(t)
    if done["prepare"] == "disk full":
        pytest.skip("less than 2 GB free")
    assert done["count"] == 2
    assert shapes(t) == SONGS
    set_settings(t, thumb_prepare=False)
    poll(lambda: stats(t)["prepare"] == "off", "preparation still on")


@posix_only  # a shell script stands in for ffmpeg and writes down each call
def test_each_file_is_tried_once_and_ffprobe_is_not_needed(real_media, tmp_path):
    log, script = tmp_path / "calls", tmp_path / "ffmpeg.sh"
    script.write_text(f'#!/bin/sh\necho "$*" >> "{log}"\nexec "{FFMPEG}" "$@"\n')
    script.chmod(0o755)
    (tmp_path / "config").mkdir()
    (tmp_path / "config" / "settings.json").write_text(json.dumps({"ffmpeg_path": str(script)}))

    def frames():
        calls = log.read_text().splitlines()
        return {name: sum("-frames:v" in line and name in line for line in calls)
                for name in ("wide.mp4", "broken.mkv")}

    server = Server(tmp_path / "config", real_media, ffmpeg=False)  # nothing else on PATH
    try:
        client = server.http
        use_folders(client, "clips")
        items = library(client, query="wide | broken")
        jobs = [items["wide.mp4"]] * 4 + [items["broken.mkv"]] * 4
        with ThreadPoolExecutor(8) as pool:
            answers = [a.status_code for a in pool.map(lambda i: thumb(client, i), jobs)]
        assert answers == [200] * 4 + [204] * 4
        idle(client)
        once = frames()
        assert once["wide.mp4"] == 1 and 1 <= once["broken.mkv"] <= 3  # it may try other moments
        assert thumb(client, items["broken.mkv"]).status_code == 204
        library(client)
        idle(client)
        assert frames() == once
    finally:
        server.stop()


# ------------------------------------------------------------- without ffmpeg


def test_without_ffmpeg_there_is_simply_no_thumbnail(c):
    items = library(c)
    for item in items.values():
        got = thumb(c, item)
        assert got.status_code == 204 and got.content == b""
        assert got.headers["cache-control"] == "private, max-age=600"
    poll(lambda: stats(c)["queued"] == 0, "queue is not empty")
    assert {i["ar"] for i in library(c).values()} == {0}
    assert stats(c)["count"] == 0
    refused(c.get("/api/media/999999/thumb"), 404, "Not in the library")


@pytest.mark.parametrize("kind", ["mp3", "m4a", pytest.param("flac", marks=python_bug(
    "looks for FLAC (and Ogg) pictures in the wrong place: no covers without ffmpeg"))])
def test_covers_without_ffmpeg(c, workdir, real_media, kind):
    """The picture inside the file is served as it is. (ffmpeg only made these files.)"""
    cover = (real_media.parent / "200x100.jpg").read_bytes()
    shutil.copy(real_media.parent / "songs" / f"song.{kind}", workdir)
    use_folders(c, workdir.name)
    got = thumb(c, library(c)[f"song.{kind}"])
    assert got.status_code == 200 and got.content == cover
    assert library(c)[f"song.{kind}"]["ar"] == 2.0
