"""Every setting: accepted values, clamping, refusals and what "changed" reports."""

import json

import pytest
from contract_harness import DEFAULT_SETTINGS, ok, python_bug, refused, set_settings

BOOLS = ["ignore_case", "filter_audio", "filter_video", "rescan_on_start", "thumb_prepare"]
CHOICES = {
    "layout_memory": ["creation", "sticky"], "karma_mode": ["time", "pool"],
    "pool_window_unit": ["count", "percent"], "theme": ["dark", "light", "system"],
    "card_details": ["always", "never", "hover"],
    "tap_action": ["vlc", "infuse", "menu", "browser"],
}


def current(client):
    return ok(client.get("/api/state"))["settings"]


def test_every_setting_is_covered():
    numbers = {"grid_rows", "grid_cols", "half_life_hours", "pool_window_value", "thumb_width",
               "rescan_interval_sec"}
    assert {*BOOLS, *CHOICES, *numbers} == set(DEFAULT_SETTINGS)


@pytest.mark.parametrize("key", BOOLS)
def test_booleans(c, key):
    flipped = not DEFAULT_SETTINGS[key]
    assert set_settings(c, **{key: flipped}) == [key]
    assert current(c)[key] is flipped
    assert set_settings(c, **{key: flipped}) == []
    set_settings(c, **{key: DEFAULT_SETTINGS[key]})
    # Other types follow Python's truth rules. app.js only sends real booleans.
    set_settings(c, **{key: 1})
    assert current(c)[key] is True
    set_settings(c, **{key: 0})
    assert current(c)[key] is False


@pytest.mark.parametrize("key", CHOICES)
def test_choices(c, key):
    for value in CHOICES[key]:
        assert set_settings(c, **{key: value}) == [key]
        assert current(c)[key] == value
    for bad in ["chaos", "", None, 1, [CHOICES[key][0]], CHOICES[key][0].upper()]:
        refused(c.post("/api/settings", json={key: bad}), 400, f"Invalid value for {key}")
    assert current(c)[key] == DEFAULT_SETTINGS[key]


@pytest.mark.parametrize(("key", "sent", "stored"), [
    ("half_life_hours", 2, 2), ("half_life_hours", 0.5, 0.5), ("half_life_hours", "3.5", 3.5),
    ("half_life_hours", 0, 0.05), ("half_life_hours", -4, 0.05),
    ("half_life_hours", 1e9, 24 * 365), ("half_life_hours", 0.01, 0.05),
    ("pool_window_value", 7, 7), ("pool_window_value", 0, 1), ("pool_window_value", -3, 1),
    ("pool_window_value", 10 ** 9, 100_000), ("pool_window_value", 2.9, 2),
    ("pool_window_value", "12", 12),
    ("thumb_width", 256, 256), ("thumb_width", 384, 384), ("thumb_width", 768, 768),
    ("thumb_width", 9999, 768), ("thumb_width", 1, 256), ("thumb_width", -50, 256),
    ("thumb_width", 400, 384), ("thumb_width", "700", 768),
    ("thumb_width", 320, 256), ("thumb_width", 448, 384),  # halfway: the smaller one
    ("thumb_width", 640, 512),
    ("rescan_interval_sec", 60, 60), ("rescan_interval_sec", 300, 300),
    ("rescan_interval_sec", 900, 900), ("rescan_interval_sec", 3600, 3600),
    ("rescan_interval_sec", 61, 0), ("rescan_interval_sec", -60, 0),
])
def test_numbers(c, key, sent, stored):
    ok(c.post("/api/settings", json={key: sent}))
    assert current(c)[key] == stored


@pytest.mark.parametrize("key", ["half_life_hours", "pool_window_value", "thumb_width",
                                 "rescan_interval_sec", "grid_rows", "grid_cols"])
def test_things_that_are_no_numbers(c, key):
    for bad in ["x", "", None, [], [5], {}, "nan", "inf"]:
        refused(c.post("/api/settings", json={key: bad}), 400, f"Invalid value for {key}")
    assert current(c) == DEFAULT_SETTINGS


@python_bug("int(float('inf')) raises OverflowError, which is not handled -> 500")
def test_a_number_too_big_for_a_float(srv):
    # 1e999: Python reads infinity; other JSON parsers may refuse the body. Not a crash.
    for key in ("thumb_width", "pool_window_value"):
        response = srv.client().post("/api/settings", content=f'{{"{key}": 1e999}}'.encode(),
                                     headers={"Content-Type": "application/json"})
        assert response.status_code in (200, 400, 422)


def test_changed_lists_only_what_changed(c):
    assert set_settings(c) == []
    changed = set_settings(c, theme="dark", ignore_case=True, thumb_width=9999, karma_mode="time")
    assert changed == ["theme", "thumb_width", "karma_mode"]
    assert set_settings(c, thumb_width=800) == []  # clamped to what it was already


def test_layout_settings(c):
    for rows, cols in ok(c.get("/api/state"))["presets"]:
        ok(c.post("/api/settings", json={"grid_rows": rows, "grid_cols": cols}))
        now = current(c)
        assert (now["grid_rows"], now["grid_cols"]) == (rows, cols)
    set_settings(c, grid_rows=2, grid_cols=3)
    for bad in [{"grid_rows": 7}, {"grid_rows": 3, "grid_cols": 2}, {"grid_cols": 0},
                {"grid_rows": 1}, {"grid_rows": -1, "grid_cols": -1}]:
        refused(c.post("/api/settings", json=bad), 400, "Unknown layout")
    # One of the two is checked together with the stored other one.
    assert set_settings(c, grid_cols=2) == ["grid_cols"]
    assert set_settings(c, grid_rows=1) == ["grid_rows"]


@pytest.mark.parametrize("key", ["paths", "ffmpeg_path", "custom_players", "nope", ""])
def test_unknown_settings(c, key):
    """"paths" above all: it would open any folder on the server."""
    refused(c.post("/api/settings", json={key: ["/etc"]}), 400, f"Unknown setting {key}")


def test_one_bad_value_saves_nothing(c):
    for bad in [{"theme": "dark", "karma_mode": "chaos"}, {"theme": "dark", "nope": 1},
                {"theme": "dark", "grid_rows": 7}]:
        assert c.post("/api/settings", json=bad).status_code == 400
    assert current(c) == DEFAULT_SETTINGS


def test_settings_file(srv, c):
    """The file the desktop app and other versions read, too."""
    set_settings(c, theme="dark", half_life_hours=2.5)
    stored = json.loads((srv.config / "settings.json").read_text("utf-8"))
    assert stored["theme"] == "dark" and stored["half_life_hours"] == 2.5
    assert [p.replace("\\", "/").rpartition("/")[2] for p in stored["paths"]] == ["shows", "music"]


def test_settings_of_other_programs_are_kept(seeded):
    set_settings(seeded.http, card_details="always")
    set_settings(seeded.http, card_details="never")
    stored = json.loads((seeded.config / "settings.json").read_text("utf-8"))
    assert stored["card_details"] == "never"
    assert stored["win_geometry"] == "AdnQywADAAA=" and stored["from_the_future"] == {"a": [1]}
    assert stored["custom_players"] == [{"name": "mpv", "path": "/usr/bin/mpv"}]
