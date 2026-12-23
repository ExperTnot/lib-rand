"""Starts a lib-rand web server as a real process and talks to it over HTTP.

Nothing in this folder imports librand: the server under test is whatever command
LIBRAND_CONTRACT_CMD names (see README.md).
"""

import contextlib
import hashlib
import hmac
import http.client
import os
import shlex
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import unquote

import httpx
import pytest

REPO = Path(__file__).resolve().parents[2]
WINDOWS = sys.platform == "win32"
SECRET = "contract-secret-" + "s" * 48
START_TIMEOUT_S = 30
SESSION_COOKIE = "librand_session"

FFMPEG = shutil.which("ffmpeg")
needs_ffmpeg = pytest.mark.skipif(not FFMPEG, reason="ffmpeg is not on PATH")
posix_only = pytest.mark.skipif(WINDOWS, reason="needs POSIX file names, signals or permissions")

# ---------------------------------------------------------------- the commands


def split_command(text):
    """A command line, or simply the path of an executable (spaces allowed)."""
    whole = text.strip().strip('"')
    if program := find_program(whole):
        return [program]
    if WINDOWS:  # keep backslashes
        parts = [part.strip('"') for part in shlex.split(text, posix=False)]
    else:
        parts = shlex.split(text)
    return [find_program(parts[0]) or parts[0], *parts[1:]]


def find_program(name):
    """Absolute path of a program given relative to the repository, or None."""
    for path in (REPO / name, REPO / f"{name}.exe"):
        if path.is_file():
            return str(path)
    return None


PYTHON_CMD = [sys.executable, "-m", "librand.web"]
_env_cmd = os.environ.get("LIBRAND_CONTRACT_CMD", "")
_env_other = os.environ.get("LIBRAND_CONTRACT_OTHER_CMD", "")
MAIN_CMD = split_command(_env_cmd) if _env_cmd.strip() else PYTHON_CMD
OTHER_CMD = split_command(_env_other) if _env_other.strip() else MAIN_CMD


def is_python(cmd):
    return "librand.web" in cmd


def python_bug(reason):
    """The Python server is known to fail this test; every other implementation must pass.

    Unhandled errors close the connection, sometimes before the 500 arrives: such tests use
    a client of their own (`srv.client()`), so that no other test inherits it."""
    return pytest.mark.xfail(is_python(MAIN_CMD), reason=f"Python bug: {reason}", strict=True,
                             raises=(AssertionError, httpx.TransportError))


# ------------------------------------------------------------------ the server


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Server:
    """One server process. Spawning returns at once; the first use waits until it answers,
    so several servers can start side by side."""

    def __init__(self, config, media=None, *, cmd=None, password=None, secret=SECRET,
                 env=None, args=None, ffmpeg=True):
        self.config, self.media = Path(config), Path(media) if media else None
        self.cmd = list(cmd or MAIN_CMD)
        self._password, self._secret = password, secret
        self._env, self._args, self._ffmpeg = dict(env or {}), args, ffmpeg
        self.log_path = self.config.parent / f"{self.config.name}.log"
        self._clients = []
        self._http = None
        self._ready = False
        self._broken = None
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        self._spawn()

    def _environment(self):
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("LIBRAND_")}
        env["PYTHONDONTWRITEBYTECODE"] = "1"
        env["PYTHONPATH"] = str(REPO)
        env["PYTHONIOENCODING"] = "utf-8"
        if self._password is not None:
            env["LIBRAND_PASSWORD"] = self._password
        if self._secret is not None:
            env["LIBRAND_SECRET"] = self._secret
        if not self._ffmpeg:
            nothing = self.config.parent / "empty-path"
            nothing.mkdir(exist_ok=True)
            for key in [k for k in env if k.upper() == "PATH"]:
                del env[key]
            env["PATH"] = str(nothing)
        return env

    def _spawn(self):
        self.port = free_port()
        env = self._environment()
        fill = {"port": self.port, "config": self.config, "media": self.media}
        env.update({k: str(v).format(**fill) for k, v in self._env.items()})
        args = self._args
        if args is None:
            args = ["--media", "{media}", "--config", "{config}",
                    "--host", "127.0.0.1", "--port", "{port}"]
        args = [a.format(**fill) for a in args]
        with self.log_path.open("ab") as log:
            self.process = subprocess.Popen(
                self.cmd + args, cwd=REPO, env=env, stdin=subprocess.DEVNULL, stdout=log,
                stderr=subprocess.STDOUT,
                creationflags=subprocess.CREATE_NO_WINDOW if WINDOWS else 0,
            )

    @property
    def url(self):
        return f"http://127.0.0.1:{self.port}"

    def log(self):
        return self.log_path.read_text("utf-8", errors="replace")

    def ready(self, attempts=3):
        """Wait until it answers. Another process may have taken the port: try again then."""
        if self._broken:  # do not start it again for every test
            raise AssertionError(self._broken)
        deadline = time.monotonic() + START_TIMEOUT_S
        while not self._ready:
            if self.process.poll() is not None:
                attempts -= 1
                if attempts <= 0:
                    self._broken = (f"server exited with {self.process.returncode}:\n"
                                    f"{self.log()[-3000:]}")
                    raise AssertionError(self._broken)
                self._spawn()
            if time.monotonic() > deadline:
                self.stop()
                self._broken = f"server did not answer:\n{self.log()[-3000:]}"
                raise AssertionError(self._broken)
            with contextlib.suppress(httpx.TransportError):
                self._ready = httpx.get(f"{self.url}/api/auth", timeout=5,
                                        trust_env=False).status_code == 200
            if not self._ready:
                time.sleep(0.02)
        return self

    def client(self, **kwargs):
        """A new browser: its own cookies and connections."""
        self.ready()
        client = httpx.Client(base_url=self.url, trust_env=False, timeout=30, **kwargs)
        self._clients.append(client)
        return client

    @property
    def http(self):
        if self._http is None:
            self._http = self.client()
        return self._http

    def raw(self, method, path, headers=None, body=None):
        """A request whose path is sent exactly as written (httpx tidies '..' away)."""
        self.ready()
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        try:
            conn.request(method, path, body=body, headers=headers or {})
            res = conn.getresponse()
            return res.status, {k.lower(): v for k, v in res.getheaders()}, res.read()
        finally:
            conn.close()

    def stop(self):
        for client in self._clients:
            client.close()
        self._clients.clear()
        self._http = None
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(10)

    def terminate_gracefully(self):
        """What `docker stop` does. Returns (exit code, seconds)."""
        started = time.monotonic()
        self.process.send_signal(signal.SIGTERM)
        return self.process.wait(15), time.monotonic() - started

    # ------------------------------------------------------- files it keeps

    def query(self, sql, *params, db="library.db"):
        conn = sqlite3.connect(self.config / db, timeout=10)
        try:
            return conn.execute(sql, params).fetchall()
        finally:
            conn.close()

    @property
    def thumbs_dir(self):
        return self.config / "cache" / "thumbs"


# ------------------------------------------------------------------ the tokens


class Tokens:
    """The signing scheme, written out again: tokens must work across implementations."""

    def __init__(self, secret=SECRET, password=""):
        self._key = hashlib.sha256(f"{secret}\x00{password}".encode()).digest()

    def sign(self, purpose, ttl_s=3600):
        expires = int(time.time() + ttl_s)
        mac = hmac.new(self._key, f"{purpose}|{expires}".encode(), hashlib.sha256).hexdigest()
        return f"{expires}.{mac[:40]}"

    def session(self, ttl_s=3600):
        return self.sign("session", ttl_s)

    def link(self, media_id, ttl_s=3600):
        return self.sign(f"file:{media_id}", ttl_s)


def cookie(token):
    return {"Cookie": f"{SESSION_COOKIE}={token}"}


# ----------------------------------------------------------------- API helpers

FILTERS = {"query": "", "ignore_case": True, "video": True, "audio": True}

DEFAULT_SETTINGS = {
    "ignore_case": True, "filter_audio": True, "filter_video": True, "rescan_on_start": True,
    "thumb_prepare": False, "layout_memory": "sticky", "karma_mode": "pool",
    "pool_window_unit": "percent", "theme": "system", "card_details": "hover",
    "tap_action": "browser", "grid_rows": 2, "grid_cols": 3, "half_life_hours": 6.0,
    "pool_window_value": 20, "thumb_width": 512, "rescan_interval_sec": 0,
}


def poll(check, what, timeout=20.0, every=0.01):
    deadline = time.monotonic() + timeout
    while True:
        value = check()
        if value:
            return value
        if time.monotonic() > deadline:
            raise AssertionError(f"timed out: {what}")
        time.sleep(every)


def ok(response):
    assert response.status_code == 200, (response.status_code, response.text[:500])
    assert response.headers["content-type"].startswith("application/json")
    return response.json()


def refused(response, status, detail):
    """An error the page shows to the user: the `detail` string is part of the contract."""
    assert (response.status_code, response.json()) == (status, {"detail": detail})


def invalid(response):
    """A malformed request. The body is a framework accident (FastAPI sends a list of
    problems): app.js reads only the status, plus `detail` when that is a string."""
    assert response.status_code == 422, (response.status_code, response.text[:500])


def wait_scan(client):
    def finished():
        status = ok(client.get("/api/scan"))
        return None if status["running"] else status
    return poll(finished, "scan did not finish")


def rescan(client):
    ok(client.post("/api/scan"))
    return wait_scan(client)


def folder_paths(client):
    return [f["path"] for f in ok(client.get("/api/state"))["folders"]]


def use_folders(client, *paths):
    """Make the library consist of exactly these folders, scanned."""
    keep = folder_paths(client)
    while keep != list(paths[:len(keep)]):  # the common part stays, and with it the ids
        ok(client.post("/api/folders/remove", json={"path": keep.pop()}))
    for path in paths[len(keep):]:
        ok(client.post("/api/folders", json={"path": path}))
    status = wait_scan(client)  # first: requests during a scan are merged into one more pass
    return rescan(client) if paths else status


def set_settings(client, **values):
    return ok(client.post("/api/settings", json=values))["changed"]


def feed(client, **kw):
    body = {**FILTERS, "seed": "s1", "cycle": 0, "after": None, "limit": 60, **kw}
    return client.post("/api/feed", json=body)


def library(client, **kw):
    """Every item (at most 60) by file name."""
    return {it["name"]: it for it in ok(feed(client, **kw))["items"]}


def roll(client, **kw):
    ok(client.post("/api/roll", json={**FILTERS, **kw}))
    return ok(client.get("/api/history/-1"))


def disposition(response):
    """(type, file name) of a Content-Disposition header, in either allowed form."""
    kind, _, param = response.headers["content-disposition"].partition(";")
    key, _, value = param.strip().partition("=")
    if key == "filename*":
        charset, _, encoded = value.partition("''")
        assert charset.lower() == "utf-8" and encoded.isascii()
        return kind, unquote(encoded, encoding="utf-8", errors="strict")
    assert key == "filename"
    return kind, value.strip('"')


# ----------------------------------------------------------------------- media

CLIP_BYTES = bytes(range(256)) * 4
# Part of a file name the system allows although it is not valid Unicode.
UNDECODABLE = chr(0xD800) if WINDOWS else chr(0xDCFF)  # 0xDCFF: the byte FF


def write(path, data=CLIP_BYTES):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def run_ffmpeg(*args):
    subprocess.run([FFMPEG, "-nostdin", "-hide_banner", "-loglevel", "error", "-y", *args],
                   check=True, timeout=60, stdin=subprocess.DEVNULL)


def make_video(path, size, extra=""):
    path.parent.mkdir(parents=True, exist_ok=True)
    run_ffmpeg("-f", "lavfi", "-i", f"testsrc=size={size}:rate=10", "-t", "1",
               "-vf", f"format=yuv420p{extra}", "-c:v", "mpeg4", "-q:v", "5", str(path))


def make_jpeg(path, size):
    path.parent.mkdir(parents=True, exist_ok=True)
    run_ffmpeg("-f", "lavfi", "-i", f"testsrc=size={size}:rate=1", "-frames:v", "1", str(path))


def make_audio(path, codec, cover=None):
    """A short tone; codec "flac" and "aac" are built into every ffmpeg."""
    path.parent.mkdir(parents=True, exist_ok=True)
    source = ["-f", "lavfi", "-i", "sine=duration=0.3"]
    if cover:
        run_ffmpeg(*source, "-i", str(cover), "-map", "0", "-map", "1", "-c:a", codec,
                   "-c:v", "copy", "-disposition:v", "attached_pic", str(path))
    else:
        run_ffmpeg(*source, "-c:a", codec, str(path))


def mp3_with_cover(jpeg):
    """A minimal MP3: an ID3v2.3 tag holding one picture, then silent MPEG frames."""
    picture = b"\x00image/jpeg\x00\x03\x00" + jpeg
    frame = b"APIC" + len(picture).to_bytes(4, "big") + b"\x00\x00" + picture
    size = bytes((len(frame) >> shift) & 0x7F for shift in (21, 14, 7, 0))
    silence = (b"\xff\xfb\x90\x00" + b"\x00" * 413) * 20
    return b"ID3\x03\x00\x00" + size + frame + silence


def jpeg_size(data):
    """(width, height) of a JPEG."""
    assert data[:2] == b"\xff\xd8", "not a JPEG"
    i = 2
    while True:
        assert data[i] == 0xFF
        marker = data[i + 1]
        if marker == 0xFF:
            i += 1
        elif 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
            height, width = data[i + 5:i + 7], data[i + 7:i + 9]
            return int.from_bytes(width, "big"), int.from_bytes(height, "big")
        else:
            i += 2 + int.from_bytes(data[i + 2:i + 4], "big")


def link_dir(link, target):
    """A symlink to a folder; on Windows without the right to make one, a junction."""
    try:
        link.symlink_to(target, target_is_directory=True)
    except OSError:
        if not WINDOWS:
            pytest.skip("symlinks are not allowed here")
        done = subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(target)],
                              capture_output=True, check=False)
        if done.returncode:
            pytest.skip("neither symlinks nor junctions are allowed here")


def link_file(link, target):
    try:
        link.symlink_to(target)
    except OSError:
        pytest.skip("symlinks are not allowed here")
