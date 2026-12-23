# ruff: noqa: RUF001
import json
import os
import shutil
from concurrent.futures import ThreadPoolExecutor

import contract_scenarios
import pytest
from contract_harness import (
    CLIP_BYTES,
    DEFAULT_SETTINGS,
    FFMPEG,
    MAIN_CMD,
    OTHER_CMD,
    Server,
    link_dir,
    make_audio,
    make_jpeg,
    make_video,
    mp3_with_cover,
    ok,
    set_settings,
    use_folders,
    write,
)

PASSWORD = "hünter2 & co"  # not ASCII on purpose: it is hashed as UTF-8

VIDEO_EXTS = ("mp4 m4v mkv avi webm mov wmv flv mpg mpeg mpe ts m2ts mts vob 3gp ogv divx asf rm "
              "rmvb f4v mxf").split()
AUDIO_EXTS = ("mp3 flac wav ogg oga opus m4a aac wma aiff aif ape wv mpc tta ac3 dts amr au ra"
              ).split()


def pytest_report_header():
    return [f"contract server: {' '.join(MAIN_CMD)}", f"handover partner: {' '.join(OTHER_CMD)}"]


@pytest.fixture(scope="session")
def media(tmp_path_factory):
    """The media root most tests share. Tests that change files use `workdir`."""
    root = tmp_path_factory.mktemp("shared") / "media"
    for rel in ["shows/ep 01.mp4", "shows/ep 02.mkv", "music/track.mp3", "pair/one.mp4",
                "pair/two.mp4", "nested/deep/er/z.mp4", "nested/UPPER.MP4",
                "nested/archive.tar.mp4", "nested/.dot.mp4", "nested/.secret/no.mp4",
                "nested/.mp4", "nested/noext", "nested/notes.txt"]:
        write(root / rel)
    write(root / "other/readme.txt", b"text")
    for ext in VIDEO_EXTS + AUDIO_EXTS:
        write(root / f"types/file.{ext}", f"{ext:>8}".encode())
    write(root / "big/big.mp4", CLIP_BYTES * 300 + b"end")
    write(root / "big/empty.mp4", b"")
    for name in ["b", "A", "C", ".hidden"]:
        (root / "sort" / name).mkdir(parents=True)
    write(root / "sort/file.mp4")
    return root


@pytest.fixture(scope="session")
def srv(media, tmp_path_factory):
    """No password, no ffmpeg (made-up media would only waste its time). The LIBRAND_*
    variables are wrong on purpose: command line options win."""
    base = tmp_path_factory.mktemp("open")
    server = Server(base / "not" / "yet" / "there", media, ffmpeg=False, env={
        "LIBRAND_PORT": "1", "LIBRAND_HOST": "203.0.113.1",
        "LIBRAND_CONFIG": str(base / "wrong-config"), "LIBRAND_MEDIA_ROOT": str(base / "wrong"),
    })
    yield server
    server.stop()


@pytest.fixture(scope="session")
def locked(media, tmp_path_factory):
    """With a password and a known LIBRAND_SECRET; "shows" is indexed."""
    server = Server(tmp_path_factory.mktemp("locked") / "config", media, password=PASSWORD,
                    ffmpeg=False)
    yield server
    server.stop()


@pytest.fixture(scope="session")
def member(locked):
    """A logged-in browser."""
    client = locked.client()
    ok(client.post("/api/login", json={"password": PASSWORD}))
    use_folders(client, "shows")
    return client


@pytest.fixture
def c(srv):
    """Client of `srv`, reset: "shows" + "music" indexed, default settings, no history."""
    client = srv.http
    set_settings(client, **DEFAULT_SETTINGS)
    use_folders(client, "shows", "music")
    ok(client.delete("/api/history"))
    ok(client.post("/api/karma/reset"))
    return client


@pytest.fixture
def workdir(media, request):
    """A folder below the media root that one test may fill and change: (path, relative)."""
    name = "work-" + "".join(ch if ch.isalnum() else "-" for ch in request.node.name)[:40]
    path = media / name
    path.mkdir()
    yield path
    shutil.rmtree(path, ignore_errors=True)


@pytest.fixture(scope="session")
def outside(tmp_path_factory):
    folder = tmp_path_factory.mktemp("outside") / "private"
    write(folder / "secret.mp4", b"x" * 100)
    return folder


@pytest.fixture(scope="session")
def escape(media, outside):
    """A folder link inside the media root that leads out of it."""
    link_dir(media / "sort" / "escape", outside)
    return "sort/escape"


def make_real_media(base):
    """Media ffmpeg can read, plus files it cannot make a thumbnail of."""
    root = base / "media"
    if FFMPEG:
        with ThreadPoolExecutor(4) as pool:
            covers = [pool.submit(make_jpeg, base / f"{size}.jpg", size)
                      for size in ("200x100", "1000x500")]
            jobs = [
                pool.submit(make_video, root / "clips/clip.mp4", "320x180"),
                pool.submit(make_video, root / "clips/wide.mp4", "1280x720"),
                pool.submit(make_video, root / "clips/Tall É.mp4", "90x160"),
                pool.submit(make_video, root / "clips/anamorphic.mp4", "180x180", ",setsar=2/1"),
                pool.submit(make_audio, root / "songs/silent.flac", "flac"),
            ]
            for job in covers:
                job.result()
            (base / "songs").mkdir()
            write(base / "songs/song.mp3", mp3_with_cover((base / "200x100.jpg").read_bytes()))
            jobs += [
                pool.submit(make_audio, base / "songs/song.flac", "flac", base / "200x100.jpg"),
                pool.submit(make_audio, base / "songs/song.m4a", "aac", base / "200x100.jpg"),
                pool.submit(make_audio, root / "songs/cover.flac", "flac", base / "200x100.jpg"),
                pool.submit(make_audio, root / "songs/big.flac", "flac", base / "1000x500.jpg"),
            ]
            for job in jobs:
                job.result()
    else:
        for rel in ("clips/clip.mp4", "clips/wide.mp4", "clips/Tall É.mp4", "clips/anamorphic.mp4",
                    "songs/silent.flac", "songs/cover.flac", "songs/big.flac"):
            write(root / rel)
    write(root / "clips/broken.mkv", b"not a video" * 100)
    for i, ns in enumerate([1_700_000_000_000_000_000, 1_700_000_001_987_654_300]):
        os.utime(write(root / f"Mixed Case Ü/ÄB {i}.MP3", b"junk" * (i + 1)), ns=(ns, ns))
    return root


@pytest.fixture(scope="session")
def background():
    with ThreadPoolExecutor(4) as pool:
        yield pool


@pytest.fixture(scope="session")
def real_media_job(background, tmp_path_factory):
    return background.submit(make_real_media, tmp_path_factory.mktemp("real"))


@pytest.fixture(scope="session")
def handover_jobs(background, real_media_job, tmp_path_factory):
    base = tmp_path_factory.mktemp("handover")
    pairs = {"main-other-main": (MAIN_CMD, OTHER_CMD), "other-main-other": (OTHER_CMD, MAIN_CMD)}

    def job(name, pair):
        return contract_scenarios.handover(*pair, real_media_job.result(), base / name)

    return {name: background.submit(job, name, pair) for name, pair in pairs.items()
            if name == "main-other-main" or MAIN_CMD != OTHER_CMD}


@pytest.fixture(scope="session")
def scan_on_start_job(background, tmp_path_factory):
    return background.submit(contract_scenarios.scan_on_start, tmp_path_factory.mktemp("starts"))


@pytest.fixture(scope="session", autouse=True)
def start_early(request):
    """Servers and slow jobs that tests of this run need start now, beside the others."""
    wanted = {name for test in request.session.items for name in test.fixturenames}
    for name in ("srv", "locked", "seeded", "real_media_job", "handover_jobs",
                 "scan_on_start_job"):
        if name in wanted:
            request.getfixturevalue(name)


@pytest.fixture(scope="session")
def real_media(real_media_job):
    if not FFMPEG:
        pytest.skip("ffmpeg is not on PATH")
    return real_media_job.result()


@pytest.fixture(scope="session")
def seeded(tmp_path_factory, media, outside):
    """A config folder as an older version or the desktop app may leave it."""
    base = tmp_path_factory.mktemp("seeded")
    config = base / "config"
    config.mkdir()
    settings = {
        "paths": [str(media / "shows"), str(outside), str(media / "gone"),
                  str(base / "elsewhere")],
        "grid_rows": 7, "theme": None, "ffmpeg_path": FFMPEG or "", "win_geometry": "AdnQywADAAA=",
        "custom_players": [{"name": "mpv", "path": "/usr/bin/mpv"}], "from_the_future": {"a": [1]},
    }
    (config / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
    entry = {"paths": [str(media / "shows" / "ep 01.mp4"), str(media / "no longer.mp4")],
             "rows": 1, "cols": 2, "info": {"query": "ä", "layout": "1×2", "extra": [1, None]}}
    bad = [None, {}, {**entry, "paths": []}, {**entry, "rows": 9}, {**entry, "info": {}},
           {k: v for k, v in entry.items() if k != "cols"}, {**entry, "rows": "x"}]
    history = {"version": 2, "batches": [*bad, *[entry] * 500]}
    (config / "history.json").write_text(json.dumps(history), encoding="utf-8")
    server = Server(config, media, ffmpeg=False)
    yield server
    server.stop()
