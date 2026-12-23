"""State, folder browser, folders, scanning, counting and removing items."""

import os
import re
import shutil
import time

import pytest
from contract_harness import (
    CLIP_BYTES,
    DEFAULT_SETTINGS,
    FFMPEG,
    UNDECODABLE,
    feed,
    folder_paths,
    invalid,
    library,
    link_dir,
    link_file,
    ok,
    posix_only,
    python_bug,
    refused,
    rescan,
    roll,
    set_settings,
    use_folders,
    wait_scan,
    write,
)

SCAN_KEYS = {"running", "message", "last_finished", "processed", "changed", "removed", "total"}
OUTSIDE = "Path is outside the media folder"

# --------------------------------------------------------------------- state


def test_state(c):
    state = ok(c.get("/api/state"))
    assert set(state) == {"version", "settings", "folders", "total", "kinds", "rolls", "scan",
                          "ffmpeg", "auth", "presets", "rescan_intervals", "thumb_quality"}
    assert isinstance(state["version"], str) and state["version"]
    assert state["settings"] == DEFAULT_SETTINGS
    assert state["folders"] == [{"path": "shows", "exists": True},
                                {"path": "music", "exists": True}]
    assert state["total"] == 3 and state["kinds"] == {"video": 2, "audio": 1}
    assert state["rolls"] == 0 and state["auth"] is False
    assert state["ffmpeg"] is False  # this server's PATH is empty
    assert set(state["scan"]) == SCAN_KEYS
    assert state["presets"] == [[1, 1], [1, 2], [2, 2], [2, 3], [3, 3], [3, 4], [4, 4], [4, 5],
                                [5, 6], [6, 8]]
    assert state["rescan_intervals"] == [["Off", 0], ["Every minute", 60],
                                         ["Every 5 minutes", 300], ["Every 15 minutes", 900],
                                         ["Every hour", 3600]]
    assert state["thumb_quality"] == [["Small", 256], ["Medium", 384], ["Large", 512],
                                      ["Extra large", 768]]
    for key, value in state["settings"].items():
        assert type(value) is type(DEFAULT_SETTINGS[key]) or key == "half_life_hours", key


# -------------------------------------------------------------------- browse


def test_browse(c):
    top = ok(c.get("/api/browse"))
    assert set(top) == {"path", "parent", "in_library", "dirs"}
    assert top["path"] == "" and top["parent"] is None and top["in_library"] is False
    dirs = {d["name"]: d for d in top["dirs"]}
    assert dirs["shows"] == {"name": "shows", "path": "shows", "in_library": True}
    assert dirs["other"] == {"name": "other", "path": "other", "in_library": False}
    assert ok(c.get("/api/browse", params={"path": ""})) == top
    shows = ok(c.get("/api/browse", params={"path": "shows"}))
    assert shows == {"path": "shows", "parent": "", "in_library": True, "dirs": []}
    deep = ok(c.get("/api/browse", params={"path": "nested/deep"}))
    assert deep["parent"] == "nested"
    assert deep["dirs"] == [{"name": "er", "path": "nested/deep/er", "in_library": False}]


def test_browse_sorts_like_people_and_hides_dot_folders_and_files(c):
    names = [d["name"] for d in ok(c.get("/api/browse", params={"path": "sort"}))["dirs"]]
    assert [n for n in names if n != "escape"] == ["A", "b", "C"]


@pytest.mark.parametrize(("path", "same_as"), [
    ("/shows/", "shows"), ("shows\\", "shows"), ("nested\\deep", "nested/deep"),
    ("shows/..", ""), ("shows/../music", "music"), ("nested/./deep", "nested/deep"), ("/", ""),
])
def test_browse_tidies_paths(c, path, same_as):
    assert ok(c.get("/api/browse", params={"path": path}))["path"] == same_as


@pytest.mark.parametrize("path", ["..", "../..", "shows/../..", "shows/../../x", "/../etc",
                                  "..\\..", "nested/../../media-other"])
def test_paths_outside_the_media_root(c, path):
    refused(c.get("/api/browse", params={"path": path}), 400, OUTSIDE)
    refused(c.post("/api/folders", json={"path": path}), 400, OUTSIDE)
    refused(c.post("/api/folders/remove", json={"path": path}), 404, "Folder is not in the library")


def test_absolute_paths_do_not_escape(c, outside):
    # "/x" is read as relative to the media root; "C:/x" is outside of it on Windows only.
    for path in [str(outside), "C:/Windows", "//server/share"]:
        assert c.get("/api/browse", params={"path": path}).status_code in (400, 404)
        assert c.post("/api/folders", json={"path": path}).status_code in (400, 404)


@pytest.mark.parametrize("path", ["\x00", "a\x00b", "shows\x00"])
def test_null_bytes(c, path):
    refused(c.get("/api/browse", params={"path": path}), 400, "Invalid path")
    refused(c.post("/api/folders", json={"path": path}), 400, "Invalid path")
    refused(c.post("/api/folders/remove", json={"path": path}), 404, "Folder is not in the library")


@pytest.mark.parametrize("path", ["no such folder", "shows/ep 01.mp4", "shows/ep 01.mp4/x", "a<b?"])
def test_folders_that_are_none(c, path):
    refused(c.get("/api/browse", params={"path": path}), 404, "Folder not found")
    refused(c.post("/api/folders", json={"path": path}), 404, "Folder not found")


def test_links_out_of_the_media_root(c, escape):
    refused(c.get("/api/browse", params={"path": escape}), 400, OUTSIDE)
    refused(c.post("/api/folders", json={"path": escape}), 400, OUTSIDE)
    # The folder that holds the link can still be listed.
    assert ok(c.get("/api/browse", params={"path": "sort"}))["dirs"]


def test_links_within_the_media_root(c, workdir):
    write(workdir / "real" / "a.mp4")
    link_dir(workdir / "alias", workdir / "real")
    base = workdir.name
    assert ok(c.get("/api/browse", params={"path": f"{base}/alias"}))["path"] == f"{base}/real"
    ok(c.post("/api/folders", json={"path": f"{base}/real"}))
    refused(c.post("/api/folders", json={"path": f"{base}/alias"}), 409,
            "That folder is already in your library.")
    dirs = ok(c.get("/api/browse", params={"path": base}))["dirs"]
    assert [d["in_library"] for d in dirs] == [True, True]


@posix_only
def test_unreadable_folder(c, workdir):
    write(workdir / "closed" / "a.mp4")
    write(workdir / "open.mp4")
    use_folders(c, workdir.name)
    (workdir / "closed").chmod(0)
    try:
        if os.access(workdir / "closed", os.R_OK):
            pytest.skip("running as root")
        refused(c.get("/api/browse", params={"path": f"{workdir.name}/closed"}), 403,
                "Cannot read folder: Permission denied")
        status = rescan(c)
        assert status["removed"] == 0 and status["total"] == 2
        assert status["message"].endswith(" — 1 folder(s) unreadable, nothing removed")
    finally:
        (workdir / "closed").chmod(0o755)


@python_bug("a name that is not valid Unicode makes the JSON answer fail -> 500")
def test_browse_survives_undecodable_names(srv, workdir):
    (workdir / "good").mkdir()
    (workdir / f"bad-{UNDECODABLE}").mkdir()
    listing = ok(srv.client().get("/api/browse", params={"path": workdir.name}))
    assert "good" in [d["name"] for d in listing["dirs"]]


# -------------------------------------------------------------------- folders


def test_folders(c):
    use_folders(c)
    state = ok(c.get("/api/state"))
    assert state["folders"] == [] and state["total"] == 0
    assert not any(state["kinds"].values())
    refused(c.post("/api/scan"), 409, "Add a folder first")

    assert ok(c.post("/api/folders", json={"path": "music"})) == {"ok": True}
    assert wait_scan(c)["total"] == 1  # adding scans by itself
    assert ok(c.post("/api/folders", json={"path": "/shows/"})) == {"ok": True}
    assert wait_scan(c)["total"] == 3
    assert folder_paths(c) == ["music", "shows"]  # in the order they were added
    for again in ["music", "/music", "music/", "shows/../music"]:
        refused(c.post("/api/folders", json={"path": again}), 409,
                "That folder is already in your library.")

    assert ok(c.post("/api/folders/remove", json={"path": "music"})) == {"ok": True}
    assert wait_scan(c)["total"] == 2  # so does removing
    refused(c.post("/api/folders/remove", json={"path": "music"}), 404,
            "Folder is not in the library")
    assert folder_paths(c) == ["shows"]


def test_the_media_root_itself_can_be_added(c):
    use_folders(c, "")
    state = ok(c.get("/api/state"))
    assert state["folders"] == [{"path": "", "exists": True}] and state["total"] > 40
    assert ok(c.get("/api/browse"))["in_library"] is True
    ok(c.post("/api/folders/remove", json={"path": ""}))
    assert wait_scan(c)["total"] == 0


def test_overlapping_folders_count_each_file_once(c):
    use_folders(c, "nested", "nested/deep")
    assert ok(c.get("/api/state"))["total"] == 4


# ------------------------------------------------------------------- scanning


def test_scan_status(c):
    status = ok(c.post("/api/scan"))
    assert set(status) == SCAN_KEYS and isinstance(status["running"], bool)
    status = wait_scan(c)
    assert set(status) == SCAN_KEYS and status["running"] is False
    assert abs(status["last_finished"] - time.time()) < 60  # seconds, not milliseconds
    assert [status[k] for k in ("processed", "changed", "removed", "total")] == [3, 0, 0, 3]
    assert re.fullmatch(r"Scan finished in \d+\.\ds — 3 files found, 0 updated, 0 removed",
                        status["message"])
    assert ok(c.get("/api/state"))["scan"] == status


def test_scan_requests_pile_up_harmlessly(c):
    for _ in range(5):
        ok(c.post("/api/scan"))
    assert wait_scan(c)["total"] == 3


def test_what_a_scan_finds(c):
    use_folders(c, "nested")
    items = library(c)
    assert set(items) == {"z.mp4", "UPPER.MP4", "archive.tar.mp4", ".dot.mp4"}
    assert {i["title"] for i in items.values()} == {"z", "UPPER", "archive.tar", ".dot"}
    upper = items["UPPER.MP4"]
    assert (upper["ext"], upper["kind"], upper["playable"]) == ("mp4", "video", True)
    assert items["z.mp4"]["folder"] == "nested/deep/er"


def test_scan_does_not_follow_folder_links(c, workdir):
    write(workdir / "real" / "a.mp4")
    try:
        (workdir / "alias").symlink_to(workdir / "real", target_is_directory=True)
    except OSError:
        pytest.skip("symlinks are not allowed here")
    use_folders(c, workdir.name)
    assert [i["folder"] for i in library(c).values()] == [f"{workdir.name}/real"]


def test_rescan_notices_new_changed_and_removed_files(srv, c, workdir):
    base = workdir.name
    keep, change, drop = (write(workdir / n) for n in ("keep.mp4", "change.mp4", "drop.mp4"))
    use_folders(c, base)
    before = library(c)
    roll(c)
    write(change, CLIP_BYTES * 2)
    os.utime(change, (1_600_000_000, 1_600_000_000))
    drop.unlink()
    write(workdir / "new.mp3")
    status = rescan(c)
    assert [status[k] for k in ("processed", "changed", "removed", "total")] == [3, 2, 1, 3]
    after = library(c)
    assert set(after) == {"keep.mp4", "change.mp4", "new.mp3"}
    assert after["keep.mp4"]["id"] == before["keep.mp4"]["id"]
    assert after["change.mp4"]["id"] == before["change.mp4"]["id"]
    assert after["change.mp4"]["size"] == 2048 and after["change.mp4"]["v"] == "1600000000-2048-2"
    # A changed file keeps its karma.
    rows = dict(srv.query("SELECT title, pick_count FROM media"))
    assert rows == {"keep": 1, "change": 1, "new": 0}
    assert keep.exists()


def test_times_are_stored_exactly(srv, c, workdir):
    """size and mtime decide whether a file changed, so they must match Python's floats bit
    for bit: a library indexed by one implementation shows 0 changes in the other."""
    times = [1_700_000_000_000_000_000, 1_700_000_000_123_456_700, 1_699_999_999_999_999_900,
             1_712_345_678_900_000_100, 1_000_000_001_500_000_000]
    for i, ns in enumerate(times):
        os.utime(write(workdir / f"{i}.mp4"), ns=(ns, ns))
    use_folders(c, workdir.name)
    stored = {path: (size, mtime) for path, size, mtime
              in srv.query("SELECT path, size, mtime FROM media")}
    expected = {}
    for path in workdir.iterdir():
        stat = path.stat()
        expected[os.path.realpath(path)] = (stat.st_size, stat.st_mtime)
    assert stored == expected  # also the paths: native separators, no \\?\ prefix
    assert ok(c.get("/api/scan"))["changed"] == 0


def test_a_missing_folder_removes_nothing(c, workdir, media):
    write(workdir / "a.mp4")
    use_folders(c, "shows", workdir.name)
    away = media / "sort" / ".away"
    shutil.move(workdir, away)
    try:
        status = rescan(c)
        assert status["removed"] == 0 and status["total"] == 3
        assert status["message"].endswith(" — 1 folder(s) unreadable, nothing removed")
        state = ok(c.get("/api/state"))
        assert state["folders"][1] == {"path": workdir.name, "exists": False}
        # The file is gone, its entry is not.
        item = library(c)["a.mp4"]
        refused(c.get(item["file"]), 404, "File is gone — rescan the library")
        assert ok(c.post("/api/folders/remove", json={"path": workdir.name})) == {"ok": True}
        assert wait_scan(c)["total"] == 2
    finally:
        shutil.move(away, workdir)


@python_bug("one name that is not valid Unicode crashes the scan: nothing is indexed")
def test_scan_survives_undecodable_names(c, workdir):
    write(workdir / "good.mp4")
    write(workdir / f"bad-{UNDECODABLE}.mp4")
    use_folders(c, workdir.name)
    assert "good.mp4" in library(c, query="good")


# ---------------------------------------------------------------------- count


@pytest.mark.parametrize(("filters", "matched"), [
    ({}, 3),
    ({"audio": False}, 2),
    ({"video": False}, 1),
    ({"video": False, "audio": False}, 0),
    ({"query": "   "}, 3),
    ({"query": "   ", "video": False}, 1),
    ({"query": "|"}, 3),
    ({"query": "ep"}, 2),
    ({"query": "EP"}, 2),
    ({"query": "EP", "ignore_case": False}, 0),
    ({"query": "ep", "ignore_case": False}, 2),
    ({"query": "ep 01"}, 1),
    ({"query": "01 ep"}, 1),
    ({"query": "ep\u00a001"}, 1),
    ({"query": "ep | track"}, 3),
    ({"query": "ep | track", "audio": False}, 2),
    ({"query": "01|02|track"}, 3),
    ({"query": "shows"}, 2),
    ({"query": "music track"}, 1),
    ({"query": ".mkv"}, 1),
    ({"query": "nothing like this"}, 0),
])
def test_count(c, filters, matched):
    assert ok(c.post("/api/count", json=filters)) == {"matched": matched, "total": 3}


def test_count_ignores_case_beyond_ascii(c, workdir):
    write(workdir / "Élan ДОМ.mp4")
    use_folders(c, workdir.name)
    assert ok(c.post("/api/count", json={"query": "éLAN дом"}))["matched"] == 1
    assert ok(c.post("/api/count", json={"query": "élan", "ignore_case": False}))["matched"] == 0


# --------------------------------------------------------------- removing items


def test_remove_item(c, media):
    items = library(c)
    item = items["track.mp3"]
    page = roll(c)
    assert ok(c.delete(f"/api/media/{item['id']}")) == {"ok": True}
    refused(c.delete(f"/api/media/{item['id']}"), 404, "Not in the library")
    refused(c.get(f"/api/media/{item['id']}/thumb"), 404, "Not in the library")
    refused(c.get(item["file"]), 404, "Not in the library")
    assert ok(c.get("/api/state"))["total"] == 2
    again = ok(c.get("/api/history/-1"))
    assert again["missing"] == 1
    assert [i["id"] for i in again["items"]] == [i["id"] for i in page["items"]
                                                 if i["id"] != item["id"]]
    assert (media / "music" / "track.mp3").exists()  # only the entry goes
    rescan(c)
    assert "track.mp3" in library(c)


def test_unknown_items(c):
    for number in ("0", "-1", "999999"):
        refused(c.delete(f"/api/media/{number}"), 404, "Not in the library")
        refused(c.get(f"/api/media/{number}/thumb"), 404, "Not in the library")
        refused(c.get(f"/api/media/{number}/file/x.mp4"), 404, "Not in the library")


@python_bug("ids beyond 64 bits overflow SQLite -> 500")
def test_absurd_ids(srv):
    huge, c = 2 ** 70, srv.client()
    assert c.get(f"/api/media/{huge}/thumb").status_code in (404, 422)
    assert c.post("/api/items", json={"ids": [huge]}).status_code in (200, 422)


def test_items_by_id(c):
    items = library(c)
    ids = [items[n]["id"] for n in ("ep 02.mkv", "ep 01.mp4")]
    got = ok(c.post("/api/items", json={"ids": [ids[0], 999999, ids[1], ids[0]]}))
    assert set(got) == {"items"}
    assert [i["id"] for i in got["items"]] == [ids[0], ids[1], ids[0]]
    # The same fields as in the feed, without the cursor.
    assert set(got["items"][0]) == set(items["ep 01.mp4"]) - {"key"}
    assert c.get(got["items"][1]["file"]).status_code == 200
    assert ok(c.post("/api/items", json={"ids": []})) == {"items": []}
    assert ok(c.post("/api/items", json={"ids": [999999] * 200})) == {"items": []}


# ------------------------------------------------------- an older config folder


def test_config_from_an_older_version(seeded, outside):
    c = seeded.http
    wait_scan(c)
    state = ok(c.get("/api/state"))
    assert [f["exists"] for f in state["folders"]] == [True, True, False, False]
    assert state["folders"][0]["path"] == "shows" and state["folders"][2]["path"] == "gone"
    assert state["folders"][1]["path"] == str(outside)  # not below the root: shown in full
    assert state["settings"]["theme"] == "system"  # null counts as not set
    assert state["ffmpeg"] is bool(FFMPEG)  # ffmpeg_path works without PATH
    assert state["total"] == 3


def test_files_outside_the_media_root_are_never_served(seeded):
    c = seeded.http
    wait_scan(c)
    (item,) = library(c, query="secret").values()
    assert item["title"] == "secret"  # its name and folder are not defined: it has no place
    why = "Outside the media folder"
    refused(c.get(item["file"]), 403, why)
    refused(c.get(f"/api/media/{item['id']}/thumb"), 403, why)
    refused(c.delete(f"/api/media/{item['id']}"), 403, why)


def test_a_file_link_out_of_the_media_root_is_not_served(c, workdir, outside):
    link_file(workdir / "leak.mp4", outside / "secret.mp4")
    write(workdir / "fine.mp4")
    link_file(workdir / "inside.mp4", workdir / "fine.mp4")
    use_folders(c, workdir.name)
    items = library(c)
    refused(c.get(items["leak.mp4"]["file"]), 403, "Outside the media folder")
    refused(c.get(f"/api/media/{items['leak.mp4']['id']}/thumb"), 403, "Outside the media folder")
    assert c.get(items["inside.mp4"]["file"]).status_code == 200


def test_a_folder_outside_the_media_root_can_be_removed(seeded):
    c = seeded.http
    wait_scan(c)
    folder = folder_paths(c)[-1]
    assert folder.endswith("elsewhere")
    ok(c.post("/api/folders/remove", json={"path": folder}))
    assert folder not in folder_paths(c)


def test_stored_layout_that_does_not_exist(seeded):
    c = seeded.http
    wait_scan(c)
    assert ok(c.get("/api/state"))["settings"]["grid_rows"] == 7
    page = roll(c, query="ep")
    assert (page["rows"], page["cols"]) == (2, 3)
    assert set_settings(c, grid_rows=1, grid_cols=2) == ["grid_rows", "grid_cols"]


def test_feed_does_not_need_folders(c):
    use_folders(c)
    assert ok(feed(c)) == {"items": [], "more": False, "pool": 0}
    invalid(feed(c, limit=0))
