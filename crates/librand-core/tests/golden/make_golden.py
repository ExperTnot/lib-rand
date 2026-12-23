"""Writes golden.json and library.db: what the Python package makes of known inputs.

Run on Windows (for its lower-case table) from the repository root:
    uv run --no-sync python crates/librand-core/tests/golden/make_golden.py
"""

import contextlib
import hashlib
import json
import logging
import math
import ntpath
import os
import posixpath
import random
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3]))

from librand.core import media, roll, scan, store  # noqa: E402
from librand.database import Library, MediaItem  # noqa: E402
from librand.karma import KarmicSampler  # noqa: E402
from librand.search import matches_query, parse_query  # noqa: E402
from librand.ui import layout_math  # noqa: E402
from librand.web.state import RatioStore  # noqa: E402

FLOATS = [
    0.0, -0.0, 1.0, -1.0, 0.1, 1e-4, 9.999e-05, 1e-5, 1e-7, 1.5e-07, 1e15, 9999999999999998.0,
    1e16, 1.2345e16, 1e22, 1e100, 1.5e300, 5e-324, 1734567890.0, 1734567890.1234567,
    1734567890.123456, 1700000000.5, -11644473600.0, -0.5, -1e-07, 2147483647.9999998,
    253402300799.0, 6.0, 0.05, 123456.7, 1234567.8, 0.30000000000000004,
]
PATHS = [
    "", ".", "..", "/", "//", "///", "//a//b", "///a", "a/../b", "a/../..", "../a/..", "/..",
    "/../a", "./a/./b/", "a//b///c", "/media/x/", "/media/../media/./é ü/日本", "a\\b/c",
    "C:", "C:/", "C:\\", "c:a", "C:a/../..", "C:\\a\\..\\..\\b", "C:/Media//Films/./x/", "\\a\\b",
    "\\\\server\\share", "\\\\server\\share\\", "//server/share/a/../b", "\\\\server", "\\\\",
    "\\\\server\\share\\..\\x", "\\\\?\\C:\\a\\..\\b", "\\\\?\\UNC\\server\\share\\a\\.\\b",
    "\\\\?\\unc\\srv\\shr\\..\\q", "\\\\.\\dev\\x", "é:\\x\\..\\y", ".. ", "a/ /b", "...", "a/.../b",
    "H:\\Films\\İstanbul\\ΟΔΥΣΣΕΥΣ.mkv",
]
NAMES = [
    "a.mp4", ".mp4", "..mp4", "...a.mp4", "a", "", "a.", "a.b.c", ".a.b", "x.MKV", "clip.mKv",
    "song.Mp3", "é.ogg", "no ext.", "a.tar.gz", "x.mp4 ", "x.ts", "y.m2ts", "z.jpeg", "k.m\u212av",
]
CASES = [
    "C:/Media/Film.MP4", "h:\\ÄÖÜ\\ẞtraße.mkv", "İstanbul", "ΟΔΥΣΣΕΥΣ", "ǅ ǈ ǋ ǲ", "\u212a\u2126",
    "Ԥ Ԩ Ꙡ Ɤ", "ЖЩ", "日本", "Ａ", "\U00010400", "\U0001e900", "\U0001f3ac.MP4", "Ⴀ Ⴧ Ა Ꭰ", "ϴ Ϳ",
]
SEARCHES = [
    ("summer 2023 | winter", "Summer 2023", "/x"),
    ("summer 2023 | winter", "x", "/winter/x"),
    ("", "anything", "/x"), (" | | ", "anything", "/x"),
    ("STRASSE", "Straße", "/x"), ("straße", "STRAßE", "/x"), ("ü", "Ü", "/x"),
    ("οδυσσευς", "ΟΔΥΣΣΕΥΣ", "/x"), ("οδυσσευσ", "ΟΔΥΣΣΕΥΣ", "/x"), ("ΟΔΥΣ", "οδυσ film", "/x"),
    ("ΟΔΥΣ", "οδυς film", "/x"), ("istanbul", "İSTANBUL", "/x"), ("i\u0307stanbul", "İSTANBUL", "/x"),
    ("İ", "i\u0307", "/x"), ("日本 語", "日本語", "/x"), ("жук", "ЖУК", "/x"), ("a|b", "c", "/B"),
    ("title /x", "title", "/x"), ("e\u0301", "é", "/x"), ("a\u00a0b", "ba", "/x"),
    ("a\x1cb", "ba", "/x"), ("a\u200bb", "ba", "/x"), ("k", "\u212a", "/x"),
    ("x\u3000y|z", "y x", "/"), ("ǆ", "ǅ", "/x"),
]


def random_sources(rng, n):
    """Random floats together with the 53-bit integers they were made from."""
    values = [rng.getrandbits(53) for _ in range(n)]
    return values, mock.Mock(random=mock.Mock(side_effect=[v / 2 ** 53 for v in values]))


def keys():
    files = [
        ("C:/Media/Film.MP4", 123, 1734567890.0), ("/media/Ünï/日本.mkv", 0, 0.0),
        ("H:\\İstanbul\\ΟΔΥΣ.mp3", 5_000_000_000, 1734567890.1234567), ("/a", 1, 1e-07),
        ("/a", 1, -0.5), ("/a|b", 2, 1e16), ("/a", 3, -11644473600.0),
    ]
    out = []
    for path, size, mtime in files:
        row = {"path": path, "size": size, "mtime": mtime}
        for name, module in (("windows", ntpath), ("posix", posixpath)):
            with mock.patch("os.path.normcase", module.normcase):
                row[name] = {
                    "cache": [[w, media.cache_key(path, size, mtime, w)] for w in (256, 512)],
                    "ratio": media.ratio_key(path, size, mtime),
                }
        out.append(row)
    return out


def windows_case_table():
    """Digest of every character's file-name lower case."""
    chars = (chr(c) for c in range(0x110000) if not 0xD800 <= c < 0xE000)
    return hashlib.sha1("".join(map(ntpath.normcase, chars)).encode()).hexdigest()


def file_times(folder):
    out = []
    path = folder / "times.bin"
    path.write_bytes(b"x")
    rng = random.Random(5)
    ns = [0, 100, 1_000_000_000, 1734567890_123456700, 1734567890_999999900, -100, -500_000_000,
          -1_000_000_000, -86400_000_000_100, 4102444800_000000100]
    ns += [rng.randrange(0, 2_000_000_000 * 10 ** 7) * 100 for _ in range(200)]
    for value in ns:
        os.utime(path, ns=(value, value))
        st = path.stat()
        assert st.st_mtime_ns == value
        out.append([str(value), st.st_mtime])
    return out


def searches():
    out = []
    for query, title, path in SEARCHES:
        groups = parse_query(query)
        out.append({
            "query": query, "title": title, "path": path, "groups": groups,
            "ignore": matches_query(title, path, groups, True),
            "match": matches_query(title, path, groups, False),
        })
    return out


def item(i, last_picked=0.0, pick_count=0):
    return MediaItem(i, f"/p{i}", f"t{i}", "video", 1, 0.0, last_picked, pick_count)


def feeds():
    out = []
    for seed, cycle, n, limit in [("seed", 0, 10, 4), ("seed", 1, 10, 4), ("ü 日本", 7, 300, 24),
                                  ("", 0, 1, 5), ("x", 2 ** 40, 25, 25), ("empty", 0, 0, 3)]:
        order = roll.FeedOrder([item(i * 3 + 1) for i in range(n)], seed)
        pages, after, more = [], None, True
        while more:
            page, more = order.page(cycle, after, limit)
            pages.append({"after": after, "more": more, "items": [[k, it.id] for k, it in page]})
            after = page[-1][0] if page else None
        for cursor in ("", "0", "8", "80000000000000000", "FFFF", "ffffffffffffffff", "é"):
            page, more = order.page(cycle, cursor, 3)
            pages.append({"after": cursor, "more": more, "items": [[k, it.id] for k, it in page]})
        out.append({"seed": seed, "cycle": cycle, "ids": [it.id for it in order.pool],
                    "limit": limit, "pages": pages})
    return out


def samplers():
    out = []
    rng = random.Random(11)
    now = 1_734_567_890.25
    for mode, half_life, window, n, picks in [
        ("pool", 6.0, 1, 5, 5), ("pool", 6.0, 2, 8, 3), ("pool", 6.0, 50, 200, 20),
        ("time", 6.0, 20, 200, 20), ("time", 0.05, 20, 30, 30), ("time", 1000.0, 20, 30, 4),
        ("pool", 6.0, 400, 3000, 48),
    ]:
        items = [item(i, rng.choice([0.0, now - rng.random() * 90000, now + 50]),
                      rng.choice([0, 0, 1, 3, 40, 5000])) for i in range(n)]
        ranks = {i: r for r, i in enumerate(rng.sample(range(n), min(n, window + 3)))}
        raw, source = random_sources(rng, picks)
        sampler = KarmicSampler(mode, half_life, window, rng=source)
        sampler.set_recent_ranks(ranks)
        out.append({
            "mode": mode, "half_life": half_life, "window": window, "now": now,
            "items": [[it.id, it.last_picked, it.pick_count] for it in items],
            "ranks": list(ranks.items()), "random": raw,
            "weights": [sampler._weight(it, now) for it in items],
            "picks": [it.id for it in sampler.sample(items, picks, now)],
        })
    return out


def windows_and_descriptions():
    out = []
    values = [20, 1, 0, 100, 150, -3, 33, 50, 2.9, "12", None]
    for value in values:
        for unit in ("percent", "rolls", None):
            for total in (0, 1, 7, 10, 25, 50, 150, 1734, 100001):
                library = mock.Mock(total_count=lambda total=total: total,
                                    recent_pick_ranks=lambda _n: {})
                settings = {"pool_window_value": value, "pool_window_unit": unit}
                sampler = roll.make_sampler(settings.get, library)
                out.append({"settings": settings, "total": total, "window": sampler.pool_window,
                            "text": roll.randomness_description(settings.get, sampler)})
    for hours in (6.0, 0.5, 0.05, 0.01, 12, 100000.0, 1e6, 1234567.0, 0.1234567, 1e-5, 2.50):
        settings = {"karma_mode": "time", "half_life_hours": hours}
        library = mock.Mock(total_count=lambda: 40)
        sampler = roll.make_sampler(settings.get, library)
        out.append({"settings": settings, "total": 40, "window": sampler.pool_window,
                    "half_life": sampler.half_life_hours,
                    "text": roll.randomness_description(settings.get, sampler)})
    return out


def presets():
    values = [(2, 3), (7, 7), ("2", "3"), (2.9, 3.1), (None, 3), (True, True), ("x", 3), (6, 8)]
    return [[[r, c], list(roll.valid_preset(r, c))] for r, c in values]


def masonry():
    rng = random.Random(3)
    out = []
    for cols, col_w, gap, max_h in [(1, 300, 6, 500), (3, 311.33, 6, 595.0), (6, 402.5, 10, 900.1)]:
        m = layout_math.Masonry(cols, col_w, gap, max_h)
        ratios = [rng.choice([16 / 9, 1.0, 9 / 16, 0.2, 0.0, 4 / 3, rng.random() * 3])
                  for _ in range(60)]
        out.append({"cols": cols, "col_w": col_w, "gap": gap, "max_h": max_h, "ratios": ratios,
                    "placed": [m.place(r) for r in ratios], "heights": m.heights,
                    "x": [m.x(i) for i in range(cols)], "shortest": m.shortest,
                    "tallest": m.tallest})
    return out


def jpegs(folder):
    def frame(width, height, sof=0xC0):
        return (bytes((0xFF, sof)) + (17).to_bytes(2, "big") + b"\x08" + height.to_bytes(2, "big")
                + width.to_bytes(2, "big") + b"\x03" + b"\x00" * 9)

    soi, sos = b"\xff\xd8", b"\xff\xda" + b"\x00" * 64
    app0 = b"\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00"
    blobs = [
        soi + app0 + b"\xff\xff" + frame(320, 180) + sos, soi + frame(512, 910, 0xC2) + sos,
        soi + frame(0, 10) + sos, soi + b"\xff\xc4\x00\x04ab" + frame(7, 9, 0xCF) + sos,
        soi + b"\xff\x01\xff\xd3" + frame(65535, 1) + sos, soi + b"\xff\xfe\x00\x00" + frame(3, 4),
        soi + sos, soi + frame(5, 6)[:8], soi, b"", b"\xff", b"\x89PNG\r\n\x1a\n" + b"\x00" * 64,
        soi + b"\xff\xe0\x00", soi + b"\x00" + frame(5, 6) + sos,
    ]
    out = []
    for blob in blobs:
        path = folder / "x.jpg"
        path.write_bytes(blob)
        out.append([blob.hex(), media.jpeg_size(path)])
    return out


def settings_files(folder):
    texts = [
        None, "", "{not json", "[1, 2]", "{}",
        '{"theme": "dark", "zeta": {"b": [1, 2.50, {}], "a": []}, "karma_mode": "time", "n": null}',
        '{"paths": ["H:\\\\Films\\\\Ünï", "/日本/\U0001f3ac"], "half_life_hours": 1e16, '
        '"feed": {"ar": 1.7778, "delta": -12.300000000000001, "tiny": 1e-07, "x": "\\u007f\\u0001"}}',
        '{"win_geometry": "AdnQywADAAAAAA==", "grid_rows": 3.0, "ignore_case": 1, "big": 12345678901}',
    ]
    changes = [
        {"theme": "light", "grid_rows": 3, "new key ü": "\"q\"\t\\\n"}, {"ignore_case": True},
        {"missing": None, "karma_mode": "time", "paths": ["/a"]},
        {"grid_rows": 2.0, "half_life_hours": 6}, {"theme": "system"},
    ]
    out = []
    path = folder / "settings.json"
    for text in texts:
        for change in changes:
            path.unlink(missing_ok=True)
            if text is not None:
                path.write_text(text, encoding="utf-8", newline="")
            settings = store.SettingsStore(path)
            changed = settings.set_many(change)
            settings.save()
            out.append({"before": text, "change": change, "changed": changed,
                        "after": path.read_bytes().decode("utf-8")})
    return out


def history_files(folder):
    good = {"paths": ["H:\\Films\\Ünï.mp4", "/日本/\U0001f3ac.mkv"], "rows": 2, "cols": 3,
            "info": {"query": "ü \x7f", "ar": 1e-07, "x": {"y": [1.5, None, True]}, "layout": "2×3"}}
    batches = [
        good, {**good, "extra": 1}, {**good, "rows": "3", "cols": 3.9}, {**good, "rows": 7},
        {**good, "paths": []}, {**good, "paths": "x"}, {**good, "info": {}}, {**good, "info": None},
        {k: v for k, v in good.items() if k != "cols"}, "text", None, [],
        {**good, "paths": ["/a", 1, None, True, 2.5]}, {**good, "rows": None},
        {**good, "rows": True, "cols": True}, {**good, "rows": "x"},
    ]
    documents = [
        None, "", "{broken", "[]", "{}", '{"batches": []}', '{"version": 2, "batches": [7]}',
        json.dumps({"version": 2, "batches": batches}),
        json.dumps({"batches": batches}, ensure_ascii=False, indent=1),
    ]
    out = []
    path = folder / "history.json"
    for text in documents:
        path.unlink(missing_ok=True)
        if text is not None:
            path.write_text(text, encoding="utf-8", newline="")
        history = store.History(path)
        loaded = history.count()
        history.append(["/new ü"], 4, 5, {"query": "", "pool_size": 3})
        out.append({"before": text, "loaded": loaded, "after": path.read_bytes().decode("utf-8")})
    many = [{**good, "info": {"n": n}} for n in range(505)]
    path.write_text(json.dumps({"version": 2, "batches": many}), encoding="utf-8")
    history = store.History(path)
    loaded = history.count()
    index = history.append(["/last"], 1, 1, {"n": "last"})
    return {"documents": out, "limit": [loaded, index, history.batch(0)["info"]["n"]]}


def schema(path):
    with contextlib.closing(sqlite3.connect(path)) as conn:
        return conn.execute("SELECT type, name, sql FROM sqlite_master ORDER BY name").fetchall()


def library(folder):
    """Scans a small tree with Python; the Rust test rebuilds the tree elsewhere."""
    root = folder / "ROOT"
    rng = random.Random(9)
    files = []
    for rel in ["a/summer 2023.mp4", "a/Ünï 日本.mkv", "b/song.mp3", "b/deep/Clip.MOV", ".dot.mp4",
                "b/deep/.hidden/secret.mp4", "b/notes.txt", "c.d/x.tar.ts", "old.avi"]:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        size = rng.randrange(0, 5000)
        path.write_bytes(b"x" * size)
        ns = -86400_000_000_100 if rel == "old.avi" else rng.randrange(10 ** 16, 2 * 10 ** 16) * 100
        os.utime(path, ns=(ns, ns))
        files.append([rel, size, str(ns)])
    db = folder / "library.db"
    lib = Library(db)
    result = scan.run_scan(lib, [root])
    items = sorted(lib.pool(["video", "audio"]), key=lambda it: it.path)
    lib.record_picks([items[0].id, items[2].id], 1734567890.25)
    lib.record_picks([items[2].id], 1734567999.5)
    ratios = RatioStore(folder / "thumbs.db")
    ratios.put_many([("k", 1.5)])
    lib._conn().close()
    ratios._db().close()
    prefix = str(root)
    with contextlib.closing(sqlite3.connect(db)) as conn:
        conn.execute("UPDATE media SET path = replace(substr(path, ?), '\\', '/')",
                     (len(prefix) + 2,))
        conn.commit()
        rows = conn.execute("SELECT path, kind, title, size, mtime, last_picked, pick_count "
                            "FROM media ORDER BY path").fetchall()
        conn.execute("PRAGMA journal_mode=DELETE")
        conn.execute("VACUUM")
    shutil.copyfile(db, HERE / "library.db")
    return {"files": files, "result": result, "rows": rows, "schema": schema(db),
            "ratio_schema": schema(folder / "thumbs.db")}


def main():
    assert sys.platform == "win32", "run this on Windows"
    logging.disable(logging.CRITICAL)  # damaged files are part of the inputs
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        data = {
            "floats": [[f, repr(f)] for f in FLOATS],
            "general": [[f, f"{f:g}"] for f in FLOATS if math.isfinite(f)],
            "rounded": [[f, round(f, 4)] for f in (160 / 90, 0.00005, 0.12345, 2.00015, 1 / 3)],
            "norm_path": [[p, ntpath.normpath(p), posixpath.normpath(p)] for p in PATHS],
            "norm_case": [[c, ntpath.normcase(c)] for c in CASES],
            "norm_case_table": windows_case_table(),
            "split_ext": [[n, *posixpath.splitext(n)] for n in NAMES],
            "media_kind": [[n, scan.media_kind(n)] for n in NAMES],
            "keys": keys(),
            "file_times": file_times(folder),
            "searches": searches(),
            "feeds": feeds(),
            "samplers": samplers(),
            "windows": windows_and_descriptions(),
            "presets": presets(),
            "scale_filter": [[w, media.scale_filter(w)] for w in (256, 512, 768)],
            "feed_columns": [[w, layout_math.feed_columns(w)]
                             for w in (0, 299, 300, 390, 605.9, 606, 1280, 5000)],
            "masonry": masonry(),
            "jpegs": jpegs(folder),
            "defaults": store.DEFAULTS,
            "settings": settings_files(folder),
            "history": history_files(folder),
            "library": library(folder),
        }
    text = json.dumps(data, indent=None, separators=(",", ":"))
    text = text.replace('],"', '],\n"').replace('},"', '},\n"')
    (HERE / "golden.json").write_text(text + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {len(text)} bytes")


if __name__ == "__main__":
    main()
