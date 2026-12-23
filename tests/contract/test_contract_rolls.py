# ruff: noqa: RUF001
"""Rolling, karma, history and layouts."""

import json
import time

import pytest
from contract_harness import (
    FILTERS,
    library,
    ok,
    refused,
    roll,
    set_settings,
    use_folders,
    wait_scan,
)

NONE_LEFT = "At least one media type must stay selected"


def test_roll_and_history_entry(srv, c):
    set_settings(c, grid_rows=1, grid_cols=2)
    started = time.time()
    assert ok(c.post("/api/roll", json={**FILTERS, "query": "ep"})) == {"index": 0, "count": 2}
    page = ok(c.get("/api/history/0"))
    assert set(page) == {"index", "count", "rows", "cols", "info", "items", "missing"}
    assert (page["index"], page["count"], page["missing"]) == (0, 1, 0)
    assert (page["rows"], page["cols"]) == (1, 2)
    rolled = page["info"].pop("rolled")
    assert page["info"] == {
        "query": "ep", "ignore_case": True, "audio": True, "video": True, "layout": "1×2",
        "pool_size": 2, "randomness": "Pool window — last 20 % of library (≈1 items)",
    }
    when = time.mktime(time.strptime(rolled, "%Y-%m-%d %H:%M:%S"))  # local time
    assert abs(when - started) < 5
    assert {i["name"] for i in page["items"]} == {"ep 01.mp4", "ep 02.mkv"}
    # The same fields as in the feed, without the cursor and the shape.
    assert set(page["items"][0]) == set(library(c)["ep 01.mp4"]) - {"key", "ar"}

    rows = srv.query("SELECT title, last_picked, pick_count FROM media")
    picked = {title: (when, count) for title, when, count in rows}
    assert picked["track"] == (0, 0)
    assert picked["ep 01"] == picked["ep 02"] and picked["ep 01"][1] == 1  # one time for a roll
    assert abs(picked["ep 01"][0] - started) < 5


def test_filters_are_remembered(c):
    page = roll(c, query="TRACK", ignore_case=True, video=False)
    assert [i["name"] for i in page["items"]] == ["track.mp3"]
    info = page["info"]
    assert (info["query"], info["video"], info["audio"], info["pool_size"]) == ("TRACK", False,
                                                                                True, 1)


def test_a_roll_never_repeats_an_item(c):
    use_folders(c, "types")
    set_settings(c, grid_rows=5, grid_cols=6)
    for _ in range(5):
        ids = [i["id"] for i in roll(c)["items"]]
        assert len(ids) == len(set(ids)) == 30


def test_rolls_that_cannot_be(c):
    refused(c.post("/api/roll", json={"video": False, "audio": False}), 400, NONE_LEFT)
    refused(c.post("/api/roll", json={"query": "nothing like this"}), 409,
            "No library items match the current search and filters.")
    use_folders(c)
    refused(c.post("/api/roll", json=FILTERS), 409, "The library is empty. Add a folder first.")
    assert ok(c.get("/api/state"))["rolls"] == 0


@pytest.mark.parametrize(("settings", "text"), [
    ({"pool_window_value": 50}, "Pool window — last 50 % of library (≈2 items)"),  # 2.5 -> even
    ({"pool_window_value": 30}, "Pool window — last 30 % of library (≈2 items)"),  # 1.5 -> even
    ({"pool_window_value": 1}, "Pool window — last 1 % of library (≈1 items)"),
    ({"pool_window_value": 500}, "Pool window — last 500 % of library (≈5 items)"),
    ({"pool_window_value": 40, "pool_window_unit": "count"},
     "Pool window — last 40 rolls (≈40 items)"),
    ({"karma_mode": "time"}, "Time cooldown — half-life 6 h"),
    ({"karma_mode": "time", "half_life_hours": 0.05}, "Time cooldown — half-life 0.05 h"),
    ({"karma_mode": "time", "half_life_hours": 1234.5678}, "Time cooldown — half-life 1234.57 h"),
    ({"karma_mode": "time", "half_life_hours": 8760}, "Time cooldown — half-life 8760 h"),
])
def test_randomness_text(c, settings, text):
    use_folders(c, "shows", "music", "pair")  # 5 items
    set_settings(c, **settings)
    assert roll(c)["info"]["randomness"] == text


@pytest.mark.parametrize("mode", ["pool", "time"])
def test_karma_keeps_fresh_picks_away(c, mode):
    """Three items, one at a time. Without karma 1 in 3 rolls repeats the previous item; with
    it about 1 in 50 (time) or 1 in 2000 (pool). A false alarm is a one-in-a-million event."""
    set_settings(c, grid_rows=1, grid_cols=1, karma_mode=mode, pool_window_unit="count",
                 pool_window_value=2)
    rounds, repeats = 40, 0
    for _ in range(rounds):
        ok(c.post("/api/karma/reset"))
        first = roll(c)["items"][0]["id"]
        repeats += roll(c)["items"][0]["id"] == first
    assert repeats <= 7


def test_karma_reset(srv, c):
    roll(c)
    assert srv.query("SELECT SUM(pick_count) FROM media") == [(3,)]
    assert ok(c.post("/api/karma/reset")) == {"ok": True}
    assert srv.query("SELECT DISTINCT last_picked, pick_count FROM media") == [(0, 0)]


# --------------------------------------------------------------------- history


def test_history_indexes(c):
    refused(c.get("/api/history/-1"), 404, "No such roll")
    refused(c.get("/api/history/0"), 404, "No such roll")
    for query in ("01", "02", "track"):
        ok(c.post("/api/roll", json={"query": query}))

    def shown(index):
        page = ok(c.get(f"/api/history/{index}"))
        assert page["count"] == 3
        return page["index"], page["info"]["query"]

    assert [shown(i) for i in (0, 1, 2)] == [(0, "01"), (1, "02"), (2, "track")]
    assert [shown(i) for i in (-1, -2, -3)] == [(2, "track"), (1, "02"), (0, "01")]
    for index in ("3", "-4", "99999"):
        refused(c.get(f"/api/history/{index}"), 404, "No such roll")
    assert ok(c.get("/api/state"))["rolls"] == 3
    assert ok(c.delete("/api/history")) == {"ok": True}
    assert ok(c.delete("/api/history")) == {"ok": True}
    assert ok(c.get("/api/state"))["rolls"] == 0


def past_rolls(client):
    answer = client.get("/api/history")
    if answer.status_code == 405:
        pytest.skip("this server has no list of past rolls")
    return ok(answer)["rolls"]


def test_list_of_past_rolls(c):
    assert past_rolls(c) == []
    first = roll(c, query="ep", ignore_case=False, audio=False)
    second = roll(c, query="TRACK")
    before = ok(c.get("/api/state"))
    assert past_rolls(c) == [
        {"index": 1, "rolled": second["info"]["rolled"], "query": "TRACK",
         "ignore_case": True, "video": True, "audio": True, "items": 1},
        {"index": 0, "rolled": first["info"]["rolled"], "query": "ep",
         "ignore_case": False, "video": True, "audio": False, "items": 2},
    ]
    assert ok(c.get("/api/state")) == before


def test_list_of_old_rolls(seeded):
    """What the entry does not know is null; its missing file still counts."""
    wait_scan(seeded.http)
    rolls = past_rolls(seeded.http)
    assert [r["index"] for r in rolls] == list(range(499, -1, -1))
    assert rolls[-1] == {"index": 0, "rolled": None, "query": "ä", "ignore_case": None,
                         "video": None, "audio": None, "items": 2}


def test_history_file(srv, c, media):
    roll(c, query="track")
    stored = json.loads((srv.config / "history.json").read_text("utf-8"))
    assert set(stored) == {"version", "batches"} and stored["version"] == 2
    (batch,) = stored["batches"]
    assert set(batch) == {"paths", "rows", "cols", "info"}
    assert (batch["rows"], batch["cols"]) == (2, 3)
    assert batch["paths"] == [str((media / "music" / "track.mp3").resolve())]


def test_old_history_is_kept_as_it_was_and_capped_at_500(seeded):
    """conftest seeds 500 good entries and some broken ones, which are dropped."""
    c = seeded.http
    wait_scan(c)
    page = ok(c.get("/api/history/0"))
    assert (page["count"], page["rows"], page["cols"], page["missing"]) == (500, 1, 2, 1)
    assert page["info"] == {"query": "ä", "layout": "1×2", "extra": [1, None]}
    assert [i["name"] for i in page["items"]] == ["ep 01.mp4"]
    assert ok(c.post("/api/roll", json=FILTERS))["index"] == 499
    assert ok(c.get("/api/history/-1"))["count"] == 500


# --------------------------------------------------------------------- layouts


def test_sticky_layout_changes_the_shown_roll(c):
    roll(c)
    roll(c)
    assert ok(c.post("/api/layout", json={"rows": 1, "cols": 1, "batch": 0})) == {
        "ok": True, "memory": "sticky"}
    first, second = ok(c.get("/api/history/0")), ok(c.get("/api/history/1"))
    assert (first["rows"], first["cols"]) == (1, 1) and (second["rows"], second["cols"]) == (2, 3)
    assert first["info"]["layout"] == "2×3"  # how it was rolled
    assert len(first["items"]) == 3
    settings = ok(c.get("/api/state"))["settings"]
    assert (settings["grid_rows"], settings["grid_cols"]) == (1, 1)
    assert len(roll(c)["items"]) == 1


def test_creation_layout_stays(c):
    set_settings(c, layout_memory="creation")
    roll(c)
    assert ok(c.post("/api/layout", json={"rows": 3, "cols": 4, "batch": 0})) == {
        "ok": True, "memory": "creation"}
    page = ok(c.get("/api/history/0"))
    assert (page["rows"], page["cols"]) == (2, 3)
    assert ok(c.get("/api/state"))["settings"]["grid_rows"] == 3


def test_layout_without_a_roll(c):
    roll(c)
    for body in [{"rows": 1, "cols": 2}, {"rows": 1, "cols": 2, "batch": -1},
                 {"rows": 1, "cols": 2, "batch": 1}, {"rows": 1, "cols": 2, "batch": 99}]:
        ok(c.post("/api/layout", json=body))
        assert ok(c.get("/api/history/0"))["cols"] == 3
    for rows, cols in [(2, 1), (0, 0), (9, 9), (-1, 1)]:
        refused(c.post("/api/layout", json={"rows": rows, "cols": cols}), 400, "Unknown layout")
