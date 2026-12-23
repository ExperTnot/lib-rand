"""Restarts, configuration by environment, and handing a config folder from one
implementation to the other and back."""

import os

import pytest
from contract_harness import (
    MAIN_CMD,
    OTHER_CMD,
    Server,
    needs_ffmpeg,
    ok,
    poll,
    posix_only,
    refused,
    set_settings,
    use_folders,
    write,
)

# ---------------------------------------------------------------- command line


def test_options_beat_the_environment(srv):
    """`srv` runs with wrong LIBRAND_* variables (conftest)."""
    srv.ready()
    assert (srv.config / "settings.json").parent.is_dir()  # made, with its parents
    assert not (srv.config.parents[2] / "wrong-config").exists()


def test_environment_only_with_a_broken_config(tmp_path):
    """No options at all; unreadable files mean defaults, a missing media root is no reason
    not to start (the share may come later)."""
    config = tmp_path / "config"
    config.mkdir()
    (config / "settings.json").write_text("{broken", encoding="utf-8")
    (config / "history.json").write_text("[1, 2", encoding="utf-8")
    server = Server(config, tmp_path / "not mounted", args=[], secret=None, env={
        "LIBRAND_CONFIG": "{config}", "LIBRAND_MEDIA_ROOT": "{media}", "LIBRAND_PORT": "{port}",
        "LIBRAND_HOST": "127.0.0.1", "LIBRAND_LOG_LEVEL": "nonsense", "LIBRAND_PASSWORD": "",
    })
    try:
        c = server.http
        state = ok(c.get("/api/state"))
        assert (state["folders"], state["total"], state["rolls"]) == ([], 0, 0)
        assert state["settings"]["thumb_width"] == 512 and state["auth"] is False
        # Before the first scan nothing is known.
        assert ok(c.get("/api/scan")) == {
            "running": False, "message": "", "last_finished": None, "processed": None,
            "changed": None, "removed": None, "total": None}
        refused(c.get("/api/browse"), 404, "Folder not found")
        (tmp_path / "not mounted" / "late").mkdir(parents=True)
        assert [d["name"] for d in ok(c.get("/api/browse"))["dirs"]] == ["late"]
    finally:
        server.stop()


@posix_only
def test_docker_stop(tmp_path, media):
    server = Server(tmp_path / "config", media)
    server.http.get("/api/state")
    _, seconds = server.terminate_gracefully()
    assert seconds < 8  # docker kills after 10


# ----------------------------------------------------------------- the restart


def test_scan_on_start(scan_on_start_job):
    """(items, was there a scan) after each start: a new config, then with rescan_on_start
    off and a file waiting to be found, then with it on."""
    assert scan_on_start_job.result() == [(0, False), (1, False), (2, True)]


@pytest.mark.skipif(not os.environ.get("LIBRAND_CONTRACT_SLOW"),
                    reason="takes 75 s; set LIBRAND_CONTRACT_SLOW=1")
def test_automatic_rescan(tmp_path):
    media = tmp_path / "media"
    write(media / "a" / "1.mp4")
    server = Server(tmp_path / "config", media, ffmpeg=False)
    try:
        c = server.http
        use_folders(c, "a")
        set_settings(c, rescan_interval_sec=60)
        write(media / "a" / "2.mp4")
        poll(lambda: ok(c.get("/api/state"))["total"] == 2, "no rescan", timeout=90, every=1)
    finally:
        server.stop()


# ---------------------------------------------------------------- the handover


DIRECTIONS = ["main-other-main"] + (["other-main-other"] if OTHER_CMD != MAIN_CMD else [])


@pytest.fixture(scope="module", params=DIRECTIONS)
def handover(request, handover_jobs):
    return handover_jobs[request.param].result()


@pytest.mark.parametrize("step", [1, 2])
@pytest.mark.parametrize("part", ["state", "history", "feed", "rows", "settings.json",
                                  "history.json"])
def test_handover_keeps(handover, step, part):
    """"rows" is the library with its karma; "feed" includes the known thumbnail shapes."""
    assert handover[f"opened {step}"][part] == handover[f"left {step - 1}"][part]


def test_handover_left_something_to_keep(handover):
    first, second = handover["opened 1"], handover["opened 2"]
    assert first["state"]["total"] == 10 and first["state"]["auth"] is True
    assert (first["state"]["rolls"], second["state"]["rolls"]) == (4, 5)
    assert first["state"]["settings"]["theme"] == "dark"
    assert second["state"]["settings"]["theme"] == "light"
    assert sum(row[-1] for row in first["rows"]) >= 10


@pytest.mark.parametrize("step", [1, 2])
def test_handover_scan_changes_nothing(handover, step):
    assert handover[f"scan {step}"] == {"processed": 10, "changed": 0, "removed": 0}
    assert handover[f"rescan {step}"] == 0


@pytest.mark.parametrize("step", [1, 2])
def test_handover_keeps_sessions_and_links(handover, step):
    assert handover[f"old session {step}"] == 200 and handover[f"old link {step}"] == 200


@needs_ffmpeg
@pytest.mark.parametrize("step", [1, 2])
def test_handover_does_not_make_thumbnails_again(handover, step):
    before = handover[f"thumbs left {step - 1}"]
    assert len(before) == 6
    assert handover[f"thumb answers {step}"] == [200] * 6
    assert handover[f"thumbs opened {step}"] == before  # same names, same times
    known = {i["name"]: i["ar"] for i in handover[f"opened {step}"]["feed"][0]["items"]}
    assert known["clip.mp4"] == 1.7778 and known["broken.mkv"] == 0


def test_handover_was_between_two_implementations():
    if OTHER_CMD == MAIN_CMD:
        pytest.skip("LIBRAND_CONTRACT_OTHER_CMD is not set: the handover was only a restart")
