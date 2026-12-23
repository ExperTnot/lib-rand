"""Serving media files: ranges, validators, types, names and downloads."""

import os
import re
from email.utils import parsedate_to_datetime
from urllib.parse import quote, unquote

import pytest
from conftest import AUDIO_EXTS, VIDEO_EXTS
from contract_harness import (
    CLIP_BYTES,
    WINDOWS,
    disposition,
    invalid,
    library,
    ok,
    posix_only,
    use_folders,
    write,
)

BIG = CLIP_BYTES * 300 + b"end"  # as in conftest: more than any copy buffer
SIZE = len(CLIP_BYTES)

BROWSER_TYPES = {
    "mp4": "video/mp4", "m4v": "video/x-m4v", "mov": "video/quicktime", "3gp": "video/3gpp",
    "mp3": "audio/mpeg", "m4a": "audio/mp4", "aac": "audio/aac", "wav": "audio/wav",
    "flac": "audio/flac",
}
OTHER_TYPES = {
    "mkv": "video/x-matroska", "webm": "video/webm", "avi": "video/x-msvideo",
    "wmv": "video/x-ms-wmv", "ogg": "audio/ogg", "opus": "audio/opus", "ts": "video/mp2t",
}


@pytest.fixture
def clip(c):
    return library(c)["ep 01.mp4"]["file"]


def ranged(client, url, value, **headers):
    return client.get(url, headers={"Range": value, **headers})


# ----------------------------------------------------------------------- whole


def test_get_and_head(c, clip):
    got = c.get(clip)
    assert got.status_code == 200 and got.content == CLIP_BYTES
    head = c.head(clip)
    assert head.status_code == 200 and head.content == b""
    for response in (got, head):
        assert response.headers["content-length"] == str(SIZE)
        assert response.headers["accept-ranges"] == "bytes"
        assert response.headers["content-type"] == "video/mp4"
        assert "content-range" not in response.headers
    for name in ("etag", "last-modified", "content-disposition"):
        assert got.headers[name] == head.headers[name]


def test_big_and_empty_files(c):
    use_folders(c, "big")
    items = library(c)
    assert c.get(items["big.mp4"]["file"]).content == BIG
    part = ranged(c, items["big.mp4"]["file"], "bytes=1000-250000")
    assert part.status_code == 206 and part.content == BIG[1000:250001]
    empty = c.get(items["empty.mp4"]["file"])
    assert empty.status_code == 200 and empty.content == b""
    assert empty.headers["content-length"] == "0"
    nothing = ranged(c, items["empty.mp4"]["file"], "bytes=0-")
    assert nothing.status_code == 416 and nothing.headers["content-range"] == "bytes */0"


# ---------------------------------------------------------------------- ranges


@pytest.mark.parametrize(("value", "first", "last"), [
    ("bytes=0-9", 0, 9), ("bytes=0-0", 0, 0), ("bytes=0-1", 0, 1), ("bytes=100-199", 100, 199),
    ("bytes=1000-", 1000, SIZE - 1), ("bytes=0-", 0, SIZE - 1), ("bytes=-5", SIZE - 5, SIZE - 1),
    ("bytes=-5000", 0, SIZE - 1), ("bytes=1000-5000", 1000, SIZE - 1),
    (f"bytes={SIZE - 1}-", SIZE - 1, SIZE - 1), ("bytes=0-5,3-9", 0, 9),
])
def test_one_range(c, clip, value, first, last):
    got = ranged(c, clip, value)
    assert got.status_code == 206 and got.content == CLIP_BYTES[first:last + 1]
    assert got.headers["content-range"] == f"bytes {first}-{last}/{SIZE}"
    assert got.headers["content-length"] == str(last + 1 - first)
    assert got.headers["content-type"] == "video/mp4"
    assert got.headers["accept-ranges"] == "bytes"
    head = c.head(clip, headers={"Range": value})
    assert head.status_code == 206 and head.content == b""
    assert head.headers["content-range"] == got.headers["content-range"]
    assert head.headers["content-length"] == got.headers["content-length"]


@pytest.mark.parametrize("value", [f"bytes={SIZE}-", "bytes=5000-", "bytes=5000-6000", "bytes=-0"])
def test_unsatisfiable_ranges(c, clip, value):
    got = ranged(c, clip, value)
    assert got.status_code == 416 and got.headers["content-range"] == f"bytes */{SIZE}"
    assert not got.content


def test_many_ranges(c, clip):
    got = ranged(c, clip, "bytes=0-1, 100-103,-2")
    assert got.status_code == 206 and "content-range" not in got.headers
    match = re.fullmatch(r'multipart/byteranges; boundary="?([^"]+)"?',
                         got.headers["content-type"])
    assert match and got.headers["content-length"] == str(len(got.content))
    parts = got.content.split(b"--" + match[1].encode())
    assert parts[0].strip() == b"" and parts[-1].strip() == b"--"
    found = []
    for part in parts[1:-1]:
        head, _, body = part.partition(b"\r\n\r\n")
        lines = dict(line.split(": ", 1) for line in head.decode().strip().split("\r\n"))
        lines = {k.lower(): v for k, v in lines.items()}
        assert lines["content-type"] == "video/mp4"
        assert body.endswith(b"\r\n")
        found.append((lines["content-range"], body[:-2]))
    assert found == [
        (f"bytes 0-1/{SIZE}", CLIP_BYTES[:2]), (f"bytes 100-103/{SIZE}", CLIP_BYTES[100:104]),
        (f"bytes {SIZE - 2}-{SIZE - 1}/{SIZE}", CLIP_BYTES[-2:]),
    ]


@pytest.mark.parametrize("value", ["bytes=abc", "bytes=", "bytes=5-2", "items=0-1", "nonsense"])
def test_malformed_ranges(c, clip, value):
    """Starlette answers 400, the RFC says to ignore them (200 and the whole file). No player
    sends these: anything but a crash or a wrong part will do."""
    got = ranged(c, clip, value)
    assert got.status_code in (200, 400, 416)
    if got.status_code == 200:
        assert got.content == CLIP_BYTES


# ------------------------------------------------------------------ validators


def test_validators(c, workdir):
    path = write(workdir / "clip.mp4")
    os.utime(path, (1_600_000_000, 1_600_000_000))
    use_folders(c, workdir.name)
    url = library(c)["clip.mp4"]["file"]
    first = c.get(url)
    etag, modified = first.headers["etag"], first.headers["last-modified"]
    assert re.fullmatch(r'"[^"]+"', etag)  # strong: a weak one never matches If-Range
    assert modified.endswith(" GMT")
    assert parsedate_to_datetime(modified).timestamp() == 1_600_000_000
    assert ranged(c, url, "bytes=0-0").headers["etag"] == etag

    for good in (etag, modified):
        assert ranged(c, url, "bytes=0-9", **{"If-Range": good}).status_code == 206
    for stale in ('"other"', f"W/{etag}", "Mon, 01 Jan 2001 00:00:00 GMT"):
        got = ranged(c, url, "bytes=0-9", **{"If-Range": stale})
        assert got.status_code == 200 and got.content == CLIP_BYTES

    write(path, CLIP_BYTES + b"more")
    os.utime(path, (1_600_000_100, 1_600_000_100))
    changed = c.get(url)  # served as it is now, without a rescan
    assert changed.content == CLIP_BYTES + b"more" and changed.headers["etag"] != etag
    got = ranged(c, url, "bytes=0-9", **{"If-Range": etag})
    assert got.status_code == 200 and len(got.content) == SIZE + 4


# ------------------------------------------------------------- types and names


def test_types(c):
    use_folders(c, "types")
    items = library(c)
    assert len(items) == len(VIDEO_EXTS) + len(AUDIO_EXTS)
    for ext in VIDEO_EXTS + AUDIO_EXTS:
        item = items[f"file.{ext}"]
        assert item["kind"] == ("video" if ext in VIDEO_EXTS else "audio"), ext
        assert item["ext"] == ext and item["playable"] is (ext in BROWSER_TYPES), ext
        expected = BROWSER_TYPES.get(ext) or OTHER_TYPES.get(ext) or "application/octet-stream"
        assert c.head(item["file"]).headers["content-type"] == expected, ext


NAMES = {
    # file name: name in the player link (ASCII, safe to percent-decode twice)
    f"Ep 01 {chr(0x2013)} Café & Co #1 (50%).MP4": "Ep-01-Cafe-Co-1-50.mp4",
    "plain-name_1.0.mkv": "plain-name_1.0.mkv",
    "日本語.mp4": "media.mp4",
    "--..a..--.mp4": "a.mp4",
    "ﬁne ½ Ⅷ.mp3": "fine-12-VIII.mp3",
    "it's; a=b, c+d.mp4": "it-s-a-b-c-d.mp4",
    "%41%2e.mp4": "41-2e.mp4",
    "e\u0301 decomposed.mp4": "e-decomposed.mp4",
    "straße øre.mp4": "strae-re.mp4",
    "a" * 120 + ".mp4": "a" * 80 + ".mp4",
    "🎬 emoji.mp4": "emoji.mp4",
}


def test_links_and_download_names(c, workdir):
    for name in NAMES:
        write(workdir / name)
    use_folders(c, workdir.name)
    items = library(c)
    assert set(items) == set(NAMES)
    for name, item in items.items():
        path, _, token = item["file"].partition("?t=")
        assert path == f"/api/media/{item['id']}/file/{NAMES[name]}"
        assert re.fullmatch(r"\d+\.[0-9a-f]{40}", token)
        assert unquote(unquote(quote(item["file"], safe=""))) == item["file"]
        assert disposition(c.get(item["file"])) == ("inline", name)
        assert disposition(c.get(item["file"] + "&download=1")) == ("attachment", name)


@posix_only
def test_hostile_file_names(c, workdir):
    names = ['quote".mp4', "back\\slash.mp4", "new\nline.mp4", "semi;filename=x.mp4"]
    for name in names:
        write(workdir / name)
    use_folders(c, workdir.name)
    items = library(c)
    assert set(items) == set(names)
    for name, item in items.items():
        assert disposition(c.get(item["file"])) == ("inline", name)


@pytest.mark.parametrize(("value", "kind"), [
    *[(v, "attachment") for v in ("1", "true", "True", "TRUE", "t", "yes", "Y", "on", "ON")],
    *[(v, "inline") for v in ("0", "false", "False", "f", "no", "N", "off", "OFF")],
])
def test_download_flag(c, clip, value, kind):
    """app.js sends 1; the other spellings are what pydantic accepts as a boolean."""
    got = c.get(f"{clip}&download={value}")
    assert got.status_code == 200 and disposition(got) == (kind, "ep 01.mp4")
    assert c.head(f"{clip}&download={value}").headers["content-disposition"] == \
        got.headers["content-disposition"]


def test_download_flag_nonsense(c, clip):
    for value in ("2", "maybe", "-1"):
        invalid(c.get(f"{clip}&download={value}"))


def test_download_supports_ranges(c, clip):
    got = ranged(c, f"{clip}&download=1", "bytes=0-9")
    assert got.status_code == 206 and disposition(got) == ("attachment", "ep 01.mp4")


def test_the_name_in_the_link_is_ignored(c, clip):
    base = clip.partition("/file/")[0]
    for name in ("x", "caf%C3%A9.mp4", "a%20b", ".mp4"):
        assert c.get(f"{base}/file/{name}").content == CLIP_BYTES


def test_playing_does_not_lock_the_file(c, workdir):
    path = write(workdir / "clip.mp4", BIG)
    use_folders(c, workdir.name)
    url = library(c)["clip.mp4"]["file"]
    with c.stream("GET", url) as response:  # a player that gives up half-way
        next(response.iter_raw(1000))
    ok(c.get("/api/state"))
    if not WINDOWS:
        path.unlink()
