"""The endless feed: order, paging and cursors (shapes and look-ahead: test_contract_thumbs)."""

import hashlib

import pytest
from contract_harness import (
    CLIP_BYTES,
    feed,
    invalid,
    library,
    ok,
    python_bug,
    refused,
    use_folders,
    write,
)


def pages(client, limit, **kw):
    """All items of one cycle, page by page."""
    items, after = [], None
    while True:
        page = ok(feed(client, limit=limit, after=after, **kw))
        assert set(page) == {"items", "more", "pool"} and len(page["items"]) <= limit
        items += page["items"]
        if not page["more"]:
            return items
        assert len(page["items"]) == limit
        after = page["items"][-1]["key"]


def ids(items):
    return [i["id"] for i in items]


def test_pages_cover_the_pool_once_and_change_nothing(srv, c):
    use_folders(c, "types")
    whole = ok(feed(c))
    assert whole["pool"] == len(whole["items"]) == 43 and whole["more"] is False
    for limit in (1, 7, 43):
        assert ids(pages(c, limit)) == ids(whole["items"])
    assert ids(ok(feed(c, cycle=1))["items"]) != ids(whole["items"])
    assert sorted(ids(pages(c, 10, cycle=1))) == sorted(ids(whole["items"]))
    assert ids(ok(feed(c, seed="s2"))["items"]) != ids(whole["items"])
    assert ok(c.get("/api/state"))["rolls"] == 0
    assert srv.query("SELECT DISTINCT last_picked, pick_count FROM media") == [(0, 0)]


@pytest.mark.parametrize(("seed", "cycle"), [("s1", 0), ("s1", 3), ("é—日" * 10, 0)])
def test_the_order_is_the_same_in_every_implementation(c, seed, cycle):
    """A page left open keeps its cursor while the server is swapped underneath."""
    use_folders(c, "types")
    items = ok(feed(c, seed=seed, cycle=cycle))["items"]
    keys = [i["key"] for i in items]
    assert keys == [hashlib.blake2b(f"{seed}:{cycle}:{i['id']}".encode(), digest_size=8).hexdigest()
                    for i in items]
    assert keys == sorted(keys)


def test_cursor_survives_removed_items(c):
    items = ok(feed(c))["items"]
    first = ok(feed(c, limit=1))["items"][0]
    assert first["id"] == items[0]["id"]
    ok(c.delete(f"/api/media/{items[1]['id']}"))
    assert ids(ok(feed(c, after=first["key"]))["items"]) == [items[2]["id"]]
    ok(c.delete(f"/api/media/{first['id']}"))  # even when the cursor's own item goes
    assert ids(ok(feed(c, after=first["key"]))["items"]) == [items[2]["id"]]


def test_cursor_survives_new_items(c, workdir):
    items = ok(feed(c))["items"]
    write(workdir / "new.mp4")
    use_folders(c, "shows", "music", workdir.name)
    rest = ok(feed(c, after=items[0]["key"]))
    assert rest["pool"] == 4
    assert [i for i in ids(rest["items"]) if i in ids(items)] == ids(items[1:])


def test_cursors_at_the_edges(c):
    whole = ok(feed(c))["items"]
    assert ids(ok(feed(c, after=""))["items"]) == ids(whole)
    assert ids(ok(feed(c, after="0"))["items"]) == ids(whole)
    for after in (whole[-1]["key"], "zz"):
        assert ok(feed(c, after=after)) == {"items": [], "more": False, "pool": 3}


def test_filters(c):
    assert set(library(c, query="track")) == {"track.mp3"}
    assert set(library(c, audio=False)) == {"ep 01.mp4", "ep 02.mkv"}
    assert set(library(c, query="EP", ignore_case=False)) == set()
    assert ok(feed(c, query="nothing"))["pool"] == 0
    refused(feed(c, video=False, audio=False), 400, "At least one media type must stay selected")


@pytest.mark.parametrize("bad", [
    {"limit": 0}, {"limit": 61}, {"limit": -1}, {"limit": "x"}, {"limit": None},
    {"seed": ""}, {"seed": "x" * 33}, {"seed": None}, {"seed": 5},
    {"cycle": -1}, {"cycle": 1.5}, {"cycle": None}, {"after": "x" * 33}, {"after": 5},
    {"query": None}, {"limit": 0, "video": False, "audio": False},
])
def test_limits(srv, bad):
    invalid(feed(srv.http, **bad))


def test_limits_that_are_fine(c):
    ok(feed(c, limit=1))
    ok(feed(c, seed="é" * 32))  # characters, not bytes
    ok(feed(c, after="f" * 32))
    invalid(c.post("/api/feed", json={"limit": 5}))  # the seed is required
    assert len(ok(c.post("/api/feed", json={"seed": "s"}))["items"]) == 3


@python_bug("a lone surrogate in the seed cannot be hashed -> 500")
def test_a_seed_that_is_not_unicode(srv):
    response = srv.client().post("/api/feed", content=b'{"seed": "\\ud800"}',
                                 headers={"Content-Type": "application/json"})
    assert response.status_code == 422


def test_item(c, media):
    item = library(c)["ep 02.mkv"]
    stat = (media / "shows" / "ep 02.mkv").stat()
    link, key, ar = item.pop("file"), item.pop("key"), item.pop("ar")
    assert item == {
        "id": item["id"], "title": "ep 02", "kind": "video", "size": len(CLIP_BYTES),
        "ext": "mkv", "name": "ep 02.mkv", "folder": "shows", "playable": False,
        "v": f"{int(stat.st_mtime)}-{stat.st_size}-2",
    }
    assert type(item["id"]) is int and len(key) == 16
    assert link.startswith(f"/api/media/{item['id']}/file/ep-02.mkv?t=")
    assert ar in (None, 0)
