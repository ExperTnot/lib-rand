import random
from pathlib import Path

from librand.core import roll as rolling
from librand.core.scan import run_scan
from librand.core.store import History, SettingsStore
from librand.database import Library, MediaItem
from librand.karma import KarmicSampler
from librand.search import matches_query, parse_query


def make_tree(root: Path):
    files = [
        "a/summer 2023.mp4", "a/winter 2023.mkv", "b/song.mp3", "b/notes.txt",
        "b/deep/Clip.MOV", ".hidden/secret.mp4",
    ]
    for rel in files:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"x" * 10)
    return files


def test_parse_and_match():
    groups = parse_query("summer 2023 | winter")
    assert groups == [["summer", "2023"], ["winter"]]
    assert matches_query("Summer 2023", "/x", groups, ignore_case=True)
    assert not matches_query("Summer 2023", "/x", groups, ignore_case=False)
    assert matches_query("x", "/winter/x", groups, ignore_case=False)
    assert matches_query("anything", "/x", [], ignore_case=True)


def test_sampler_never_repeats_within_roll():
    items = [MediaItem(i, f"/p{i}", f"t{i}", "video", 1, 0, 0, 0) for i in range(20)]
    sampler = KarmicSampler(rng=random.Random(1))
    picks = sampler.sample(items, 20, now=1000)
    assert len({p.id for p in picks}) == 20


def test_pool_window_pushes_recent_picks_out():
    items = [MediaItem(i, f"/p{i}", f"t{i}", "video", 1, 0, 0, 0) for i in range(4)]
    sampler = KarmicSampler(mode="pool", pool_window=3, rng=random.Random(7))
    sampler.set_recent_ranks({0: 0})  # item 0 was the most recent pick
    counts = dict.fromkeys(range(4), 0)
    for _ in range(2000):
        counts[sampler.sample(items, 1, now=0)[0].id] += 1
    assert counts[0] < 20


def test_scan_indexes_media_and_drops_stale(tmp_path):
    media = tmp_path / "media"
    make_tree(media)
    lib = Library(tmp_path / "lib.db")
    processed, _changed, removed, total = run_scan(lib, [media])
    assert (processed, removed, total) == (4, 0, 4)
    assert lib.kind_counts() == {"video": 3, "audio": 1}
    (media / "b" / "song.mp3").unlink()
    _processed, _changed, removed, total = run_scan(lib, [media])
    assert (removed, total) == (1, 3)
    _processed, _changed, removed, total = run_scan(lib, [])
    assert total == 0


def test_roll_records_picks_and_info(tmp_path):
    media = tmp_path / "media"
    make_tree(media)
    lib = Library(tmp_path / "lib.db")
    run_scan(lib, [media])
    store = SettingsStore(tmp_path / "settings.json")
    pool = rolling.filter_items(lib.pool(["video", "audio"]), "2023", ignore_case=True)
    assert len(pool) == 2
    picks, info, _sampler = rolling.roll(
        lib, store.get, pool, rows=1, cols=2,
        filters={"query": "2023", "ignore_case": True, "audio": True, "video": True},
    )
    assert len(picks) == 2
    assert info["query"] == "2023"
    assert info["layout"] == rolling.preset_text(1, 2)
    assert info["pool_size"] == 2
    assert all(it.pick_count == 1 for it in lib.items_for_paths([p.path for p in picks]))


def test_settings_store_roundtrip(tmp_path):
    path = tmp_path / "s.json"
    store = SettingsStore(path)
    assert store.get("karma_mode") == "pool"
    assert store.set_many({"karma_mode": "time", "theme": "system"}) == ["karma_mode"]
    assert SettingsStore(path).get("karma_mode") == "time"


def test_history_roundtrip_and_validation(tmp_path):
    path = tmp_path / "h.json"
    hist = History(path)
    hist.append(["/a", "/b"], 2, 3, {"query": ""})
    assert hist.set_batch_layout(0, 3, 3)
    reloaded = History(path)
    assert reloaded.count() == 1 and reloaded.batch(0)["rows"] == 3
    path.write_text('{"batches": [{"paths": ["/a"], "rows": 7, "cols": 7, "info": {"x": 1}}]}')
    assert History(path).count() == 0


def test_scan_keeps_index_when_a_root_is_missing(tmp_path):
    media = tmp_path / "media"
    make_tree(media)
    lib = Library(tmp_path / "lib.db")
    run_scan(lib, [media / "a", media / "b"])
    assert lib.total_count() == 4
    _processed, _changed, removed, total = run_scan(lib, [media / "a", media / "gone"])
    assert (removed, total) == (0, 4)


def test_auth_tokens_expire_and_bind_purpose():
    from librand.web.auth import Signer

    signer = Signer("secret", "pw")
    token = signer.sign("file:1", 60, now=1000)
    assert signer.verify("file:1", token, now=1030)
    assert not signer.verify("file:1", token, now=1061)
    assert not signer.verify("file:2", token, now=1030)
    assert not Signer("secret", "other").verify("file:1", token, now=1030)


def test_scale_filter_squares_pixels_then_fits_width():
    from librand.core.media import scale_filter

    assert scale_filter(512) == "scale=trunc(iw*sar/2)*2:ih,setsar=1,scale='min(iw,512)':-2"


def test_fit_grid_fits_flips_and_scrolls():
    from librand.ui.layout_math import fit_grid

    wide = fit_grid(1200, 700, 2, 3, 6)
    assert (wide.rows, wide.cols, wide.flipped) == (2, 3, False)
    assert wide.width <= 1200 and wide.height <= 700 + 0.01
    assert abs(wide.card_w / wide.card_h - 16 / 9) < 1e-9
    tall = fit_grid(600, 1000, 2, 3, 6)
    assert (tall.rows, tall.cols, tall.flipped) == (3, 2, True)  # turned on its side
    assert tall.width <= 600 and tall.height <= 1000 + 0.01
    narrow = fit_grid(320, 400, 4, 5, 20)
    assert narrow.cols < 5 and narrow.width <= 320  # too narrow: fewer columns, scrolls
    few = fit_grid(1200, 700, 4, 4, 2)  # a short last page keeps the full layout's card size
    assert few.cols == 4 and few.rows == 1


def test_masonry_fills_the_shortest_column_and_caps_tall_cards():
    from librand.ui.layout_math import Masonry, feed_columns

    assert feed_columns(390) == 1 and feed_columns(1280) == 4 and feed_columns(5000) == 6
    m = Masonry(2, 300, 6, 500)
    assert m.place(16 / 9) == (0, 0, 168.75)
    assert m.place(1.0) == (1, 0, 300)
    assert m.place(16 / 9)[0:2] == (0, 174.75)
    assert m.place(0.2)[2] == 500  # very tall: capped (letterboxed)


def test_feed_order_pages_by_key_and_survives_pool_changes():
    from collections import namedtuple

    from librand.core.roll import FeedOrder

    It = namedtuple("It", "id")
    order = FeedOrder([It(i) for i in range(10)], "seed")
    first, more = order.page(0, None, 4)
    rest, more2 = order.page(0, first[-1][0], 100)
    assert more and not more2 and len(first) + len(rest) == 10
    assert len({it.id for _, it in first + rest}) == 10
    order.set_pool([It(i) for i in range(10) if i != rest[0][1].id])
    again, _ = order.page(0, first[-1][0], 100)
    assert [it.id for _, it in again] == [it.id for _, it in rest[1:]]
    other, _ = order.page(1, None, 100)
    assert [it.id for _, it in other] != [it.id for _, it in first + rest]


def _jpeg_header(width, height, sof=0xC0):
    app0 = b"\xff\xe0" + (16).to_bytes(2, "big") + b"JFIF\x00" + b"\x01\x01\x00\x00\x01\x00\x01\x00\x00"
    frame = bytes((0xFF, sof)) + (17).to_bytes(2, "big") + b"\x08" + height.to_bytes(2, "big") \
        + width.to_bytes(2, "big") + b"\x03" + b"\x00" * 9
    return b"\xff\xd8" + app0 + b"\xff\xff" + frame + b"\xff\xda" + b"\x00" * 64


def test_jpeg_size_reads_the_frame_header(tmp_path):
    import shutil
    import subprocess

    from librand.core.media import jpeg_size

    for name, data, want in [
        ("base.jpg", _jpeg_header(320, 180), (320, 180)),
        ("prog.jpg", _jpeg_header(512, 910, sof=0xC2), (512, 910)),
        ("none.jpg", b"\xff\xd8\xff\xda" + b"\x00" * 64, None),
        ("png.jpg", b"\x89PNG\r\n\x1a\n" + b"\x00" * 64, None),
        ("short.jpg", b"\xff\xd8\xff\xe0\x00", None),
    ]:
        (tmp_path / name).write_bytes(data)
        assert jpeg_size(tmp_path / name) == want, name
    assert jpeg_size(tmp_path / "missing.jpg") is None
    ffmpeg = shutil.which("ffmpeg")
    if ffmpeg:
        out = tmp_path / "real.jpg"
        subprocess.run([ffmpeg, "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=384x216",
                        "-frames:v", "1", "-q:v", "4", str(out)], check=True)
        assert jpeg_size(out) == (384, 216)
