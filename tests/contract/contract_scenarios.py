"""Stories with several server starts. They return what was seen, and
test_contract_persistence.py checks it. conftest.py runs them on background threads from the
start of the session: they mostly wait for servers and ffmpeg.
"""

import json
from concurrent.futures import ThreadPoolExecutor

from contract_harness import (
    FFMPEG,
    Server,
    cookie,
    feed,
    link_dir,
    ok,
    poll,
    rescan,
    set_settings,
    use_folders,
    wait_scan,
    write,
)

PASSWORD = "two words é"


def without_tokens(page):
    items = [{**i, "file": i["file"].partition("?t=")[0]} for i in page["items"]]
    return {**page, "items": items}


def snapshot(server, client):
    """Everything a user would notice, plus the files behind it."""
    state = ok(client.get("/api/state"))
    for changing in ("scan", "version"):
        del state[changing]
    return {
        "state": state,
        "history": [without_tokens(ok(client.get(f"/api/history/{i}")))
                    for i in range(state["rolls"])],
        "feed": [without_tokens(ok(feed(client, cycle=n))) for n in (0, 1)],
        "rows": server.query("SELECT id, path, kind, title, size, mtime, last_picked, pick_count "
                             "FROM media ORDER BY id"),
        "settings.json": json.loads((server.config / "settings.json").read_text("utf-8")),
        "history.json": json.loads((server.config / "history.json").read_text("utf-8")),
    }


def thumb_files(server):
    return {f.name: (f.stat().st_size, f.stat().st_mtime_ns) for f in server.thumbs_dir.iterdir()}


def request_thumbs(client, items):
    with ThreadPoolExecutor(4) as pool:
        return list(pool.map(
            lambda i: client.get(f"/api/media/{i['id']}/thumb").status_code, items))


def fill(server):
    """The first owner of the config folder: everything a user can leave in it."""
    client = server.client()
    ok(client.post("/api/login", json={"password": PASSWORD}))
    for folder in ("clips", "songs", "Mixed Case Ü"):
        ok(client.post("/api/folders", json={"path": folder}))
    wait_scan(client)
    set_settings(client, theme="dark", half_life_hours=2.5, pool_window_value=33,
                 tap_action="vlc", layout_memory="creation", grid_rows=2, grid_cols=2)
    for query in ("", "clip", "cover | wide", ""):
        ok(client.post("/api/roll", json={"query": query}))
    set_settings(client, layout_memory="sticky")
    ok(client.post("/api/layout", json={"rows": 1, "cols": 2, "batch": 1}))
    if FFMPEG:
        assert set(request_thumbs(client, ok(feed(client))["items"])) == {200, 204}
        poll(lambda: ok(client.get("/api/thumbs/stats"))["queued"] == 0, "queue", every=0.05)
    return client


def use_it(client):
    """What the second owner leaves for the first one."""
    ok(client.post("/api/roll", json={"query": "songs"}))
    set_settings(client, theme="light")
    first = ok(feed(client))["items"][0]
    ok(client.delete(f"/api/media/{first['id']}"))
    rescan(client)


def handover(first, second, media, base):
    """One config folder, used by one implementation, then the other, then the first again."""
    base.mkdir()
    config = base / "config"
    # Reached through a link, as mounts often are: both must store the same real path.
    link_dir(base / "link", media)
    seen = {}
    for step, cmd in enumerate([first, second, first]):
        server = Server(config, base / "link", cmd=cmd, password=PASSWORD, secret=None)
        try:
            if step == 0:
                client = fill(server)
                session = client.cookies["librand_session"]
                link = ok(feed(client))["items"][0]["file"]
            else:
                client = server.client(headers=cookie(session))
                seen[f"old session {step}"] = client.get("/api/state").status_code
                seen[f"old link {step}"] = server.http.get(link).status_code
                scan = wait_scan(client)  # the scan on start
                seen[f"scan {step}"] = {k: scan[k] for k in ("processed", "changed", "removed")}
                seen[f"rescan {step}"] = rescan(client)["changed"]
                opened = seen[f"opened {step}"] = snapshot(server, client)
                known = [i for i in opened["feed"][0]["items"] if i["ar"]]
                seen[f"thumb answers {step}"] = request_thumbs(client, known)
                seen[f"thumbs opened {step}"] = thumb_files(server)
                use_it(client)
            seen[f"left {step}"] = snapshot(server, client)
            seen[f"thumbs left {step}"] = thumb_files(server)
        finally:
            server.stop()
    return seen


def scan_on_start(base):
    """Three starts on one config folder, with a file added after the first."""
    media, seen = base / "media", []
    for step in range(3):
        write(media / "a" / f"{min(step, 1)}.mp4")
        server = Server(base / "config", media, ffmpeg=False)
        try:
            client = server.http
            if step == 2:
                wait_scan(client)
            state = ok(client.get("/api/state"))
            seen.append((state["total"], state["scan"]["last_finished"] is not None))
            if step == 0:
                use_folders(client, "a")
            set_settings(client, rescan_on_start=step == 1)
        finally:
            server.stop()
    return seen
