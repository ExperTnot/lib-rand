"""Login, session cookie, signed player links, signing key and the cross-site guard."""

import http.client
import http.cookies
import re
import threading
import time

import pytest
from conftest import PASSWORD
from contract_harness import (
    SECRET,
    SESSION_COOKIE,
    WINDOWS,
    Server,
    Tokens,
    cookie,
    feed,
    invalid,
    library,
    ok,
    python_bug,
    refused,
)

TOKENS = Tokens(password=PASSWORD)
MONTH_S = 30 * 24 * 3600

PROTECTED = [
    ("GET", "/api/state"), ("POST", "/api/settings"), ("POST", "/api/count"),
    ("POST", "/api/roll"), ("GET", "/api/history/0"), ("DELETE", "/api/history"),
    ("POST", "/api/layout"), ("POST", "/api/feed"), ("POST", "/api/items"),
    ("POST", "/api/karma/reset"), ("POST", "/api/scan"), ("GET", "/api/scan"),
    ("GET", "/api/browse"), ("POST", "/api/folders"), ("POST", "/api/folders/remove"),
    ("POST", "/api/thumbs/clear"), ("GET", "/api/thumbs/stats"), ("DELETE", "/api/media/1"),
    ("GET", "/api/media/1/thumb"), ("GET", "/api/media/1/file/x.mp4"),
    ("HEAD", "/api/media/1/file/x.mp4"), ("POST", "/api/logout"), ("GET", "/api/no-such-route"),
]


def set_cookie(response):
    values = response.headers.get_list("set-cookie")
    assert len(values) == 1
    jar = http.cookies.SimpleCookie(values[0])
    assert list(jar) == [SESSION_COOKIE]
    return jar[SESSION_COOKIE]


# ------------------------------------------------------------------- the login


def test_without_a_password_everyone_is_in(srv):
    c = srv.client()
    assert ok(c.get("/api/auth")) == {"required": False, "ok": True}
    login = c.post("/api/login", json={"password": "anything"})
    assert ok(login) == {"ok": True} and "set-cookie" not in login.headers
    assert ok(c.get("/api/state"))["auth"] is False


def test_login_and_logout(locked):
    c = locked.client()
    assert ok(c.get("/api/auth")) == {"required": True, "ok": False}
    login = c.post("/api/login", json={"password": PASSWORD})
    assert ok(login) == {"ok": True}

    morsel = set_cookie(login)
    assert morsel["path"] == "/" and morsel["httponly"] and morsel["samesite"].lower() == "lax"
    assert int(morsel["max-age"]) == MONTH_S and not morsel["domain"]
    assert not morsel["secure"]  # plain http: a Secure cookie would never come back
    assert re.fullmatch(r"\d+\.[0-9a-f]{40}", morsel.value)
    expires = int(morsel.value.split(".")[0])
    assert abs(expires - time.time() - MONTH_S) < 60
    assert morsel.value == TOKENS.session(expires - time.time() + 0.5)  # the very same scheme

    assert ok(c.get("/api/auth")) == {"required": True, "ok": True}
    assert ok(c.get("/api/state"))["auth"] is True
    logout = c.post("/api/logout")
    assert ok(logout) == {"ok": True}
    gone = set_cookie(logout)
    assert gone["path"] == "/" and int(gone["max-age"]) == 0 and gone.value == ""
    refused(c.get("/api/state"), 401, "Login required")
    assert ok(c.get("/api/auth")) == {"required": True, "ok": False}


def test_forwarded_headers_are_not_trusted(locked):
    login = locked.client().post("/api/login", json={"password": PASSWORD},
                                 headers={"X-Forwarded-Proto": "https"})
    assert not set_cookie(login)["secure"]


def test_wrong_password_is_slow_but_blocks_nobody_else(locked):
    result = {}

    def attempt():
        started = time.monotonic()
        response = locked.client().post("/api/login", json={"password": "nope"})
        result.update(response=response, seconds=time.monotonic() - started)

    c = locked.client()
    thread = threading.Thread(target=attempt)
    thread.start()
    time.sleep(0.2)
    started = time.monotonic()
    ok(c.get("/api/auth"))
    assert time.monotonic() - started < 0.6
    thread.join()
    refused(result["response"], 401, "Wrong password")
    assert "set-cookie" not in result["response"].headers
    assert 0.9 < result["seconds"] < 5


@pytest.mark.parametrize("body", [{}, {"password": None}, {"password": 5}, [], "x"])
def test_malformed_login(locked, body):
    invalid(locked.http.post("/api/login", json=body))


# ------------------------------------------------------------- what is guarded


@pytest.mark.parametrize(("method", "path"), PROTECTED)
def test_api_needs_a_session(locked, method, path):
    response = locked.http.request(method, path)
    assert response.status_code == 401  # before validation (422) and routing (404)
    if method != "HEAD":
        refused(response, 401, "Login required")


def test_the_page_itself_loads_without_a_session(locked):
    for path in ["/", "/static/app.js", "/static/app.css", "/static/manifest.webmanifest"]:
        assert locked.http.get(path).status_code == 200


# ------------------------------------------------------------- session tokens


def test_a_session_from_another_implementation_is_accepted(locked):
    assert locked.http.get("/api/state", headers=cookie(TOKENS.session())).status_code == 200


@pytest.mark.parametrize("token", [
    "", "x", ".", "abc.def", "99999999999", "99999999999.",
    pytest.param(TOKENS.session(-5), id="expired"),
    pytest.param(TOKENS.session()[:-1], id="cut"),
    pytest.param(TOKENS.session() + "0", id="longer"),
    pytest.param("9" + TOKENS.session(), id="later expiry"),
    pytest.param(TOKENS.link(1), id="a link token"),
    pytest.param(Tokens("x" * 64, PASSWORD).session(), id="other secret"),
    pytest.param(Tokens(SECRET, "old password").session(), id="old password"),
])
def test_bad_session_tokens(locked, token):
    refused(locked.http.get("/api/state", headers=cookie(token)), 401, "Login required")
    assert ok(locked.http.get("/api/auth", headers=cookie(token)))["ok"] is False


@python_bug("hmac.compare_digest raises TypeError on non-ASCII text -> 500")
def test_non_ascii_session_token(locked):
    token = "99999999999.é".encode().decode("latin-1")  # http.client sends latin-1
    status, _, _ = locked.raw("GET", "/api/state", cookie(token))
    assert status == 401


# ---------------------------------------------------------------- player links


@pytest.fixture(scope="module")
def item(member):
    return library(member)["ep 01.mp4"]


def test_a_player_link_opens_its_file_without_login(locked, item):
    token = item["file"].partition("?t=")[2]
    expires = int(token.split(".")[0])
    assert abs(expires - time.time() - 24 * 3600) < 60
    assert token == TOKENS.link(item["id"], expires - time.time() + 0.5)
    anon = locked.client()
    assert anon.get(item["file"]).status_code == 200
    assert anon.head(item["file"]).status_code == 200
    assert anon.get(item["file"] + "&download=1").status_code == 200
    ranged = anon.get(item["file"], headers={"Range": "bytes=0-1"})
    assert ranged.status_code == 206
    # The name is only decoration, and any token of the right scheme works.
    renamed = f"/api/media/{item['id']}/file/other.name?t={TOKENS.link(item['id'])}"
    assert anon.get(renamed).status_code == 200


def test_player_links_that_must_not_work(locked, member, item):
    path, _, token = item["file"].partition("?t=")
    other = next(i for i in library(member).values() if i["id"] != item["id"])
    expires, mac = token.split(".")
    bad = {
        "no token": path,
        "empty token": f"{path}?t=",
        "wrong item": other["file"].partition("?t=")[0] + f"?t={token}",
        "expired": f"{path}?t={TOKENS.link(item['id'], -5)}",
        "later expiry": f"{path}?t={int(expires) + 1}.{mac}",
        "changed mac": f"{path}?t={expires}.{'0' if mac[0] != '0' else '1'}{mac[1:]}",
        "session token": f"{path}?t={TOKENS.session()}",
        "old password": f"{path}?t={Tokens(SECRET, 'old').link(item['id'])}",
        "other secret": f"{path}?t={Tokens('y' * 64, PASSWORD).link(item['id'])}",
    }
    anon = locked.client()
    for why, url in bad.items():
        assert anon.get(url).status_code == 401, why
        assert anon.head(url).status_code == 401, why


def test_a_player_link_opens_nothing_but_its_file(locked, item):
    token = item["file"].partition("?t=")[2]
    anon = locked.client()
    for path in [f"/api/media/{item['id']}/thumb", "/api/state", f"/api/media/{item['id']}"]:
        assert anon.get(f"{path}?t={token}").status_code == 401
    assert anon.delete(f"/api/media/{item['id']}?t={token}").status_code == 401
    # Not even its own path accepts anything but reading (which error is an accident).
    assert anon.delete(item["file"]).status_code in (401, 404, 405)


def test_bad_tokens_do_not_matter_with_a_session(member, item):
    path = item["file"].partition("?t=")[0]
    assert member.get(path).status_code == 200
    assert member.get(f"{path}?t=1.x").status_code == 200


@python_bug("hmac.compare_digest raises TypeError on non-ASCII text -> 500")
def test_non_ascii_link_token(locked, item):
    path = item["file"].partition("?t=")[0]
    assert locked.client().get(f"{path}?t=99999999999.%C3%A9").status_code == 401


# ------------------------------------------------------------- the signing key


def test_secret_key_file(tmp_path, media):
    """secret.key is made once and reused; editors may add a newline; too short = replaced."""
    kept, short = "k" * 40, "short"
    for name, key in {"fresh": None, "kept": kept + "\r\n", "short": short}.items():
        (tmp_path / name).mkdir()
        if key:
            (tmp_path / name / "secret.key").write_bytes(key.encode())
    servers = {name: Server(tmp_path / name, media, password="pw", secret=None)
               for name in ("fresh", "kept", "short")}
    try:
        for name, server in servers.items():
            server.ready()
            key = (tmp_path / name / "secret.key").read_text("ascii").strip()
            if name == "kept":
                assert key == kept
            else:
                assert re.fullmatch(r"[0-9a-f]{64}", key)
                if not WINDOWS:
                    assert (tmp_path / name / "secret.key").stat().st_mode & 0o777 == 0o600
            session = cookie(Tokens(key, "pw").session())
            assert server.http.get("/api/state", headers=session).status_code == 200, name
    finally:
        for server in servers.values():
            server.stop()


def test_a_given_secret_leaves_no_key_file(locked):
    locked.ready()
    assert not (locked.config / "secret.key").exists()


@python_bug("UnicodeDecodeError is not an OSError: the server does not start")
def test_unreadable_secret_key_is_replaced(tmp_path, media):
    config = tmp_path / "config"
    config.mkdir()
    (config / "secret.key").write_bytes(b"\xef\xbb\xbf\xff" + b"k" * 64)
    server = Server(config, media, secret=None)
    try:
        assert ok(server.ready(attempts=1).http.get("/api/auth"))["ok"]
    finally:
        server.stop()


# ------------------------------------------------------------ cross-site guard


@pytest.mark.parametrize("origin", ["http://evil.example", "null", "http://127.0.0.1",
                                    "http://127.0.0.1:1", "https://evil.example:{port}"])
def test_writes_from_other_sites_are_refused(srv, origin):
    headers = {"Origin": origin.format(port=srv.ready().port)}
    c = srv.http
    for method, path in [("POST", "/api/count"), ("POST", "/api/login"),
                         ("DELETE", "/api/history"), ("POST", "/api/no-such-route")]:
        refused(c.request(method, path, json={}, headers=headers), 403,
                "Cross-site request refused")
    assert c.get("/api/auth", headers=headers).status_code == 200  # reading is harmless


@pytest.mark.parametrize(("headers", "status"), [
    ({"Origin": "http://evil.example"}, 403),
    ({"Content-Type": "application/json"}, 401),
])
def test_a_refusal_does_not_cut_the_connection(locked, headers, status):
    """The answer has to arrive when the request is refused before its body is there;
    otherwise the page takes an expired login for a lost connection."""
    connection = http.client.HTTPConnection("127.0.0.1", locked.ready().port, timeout=10)
    try:
        for _ in range(2):  # the second time on the same connection
            connection.putrequest("POST", "/api/count")
            for name, value in {**headers, "Content-Length": "2"}.items():
                connection.putheader(name, value)
            connection.endheaders()
            time.sleep(0.3)
            sock = connection.sock
            connection.send(b"{}")
            response = connection.getresponse()
            assert response.status == status
            response.read()
            assert connection.sock is sock  # not closed by the server
    finally:
        connection.close()


def test_the_guard_comes_before_the_login(locked):
    refused(locked.http.post("/api/scan", headers={"Origin": "http://evil.example"}), 403,
            "Cross-site request refused")


def test_own_origin_is_fine(srv):
    c = srv.client()
    for scheme in ("http", "https"):  # https: a TLS proxy in front
        headers = {"Origin": f"{scheme}://127.0.0.1:{srv.port}"}
        ok(c.post("/api/count", json={}, headers=headers))
    # The name the browser used counts, not the address the server listens on.
    named = {"Origin": "http://nas.local:8765", "Host": "nas.local:8765"}
    ok(c.post("/api/count", json={}, headers=named))


@python_bug("urlsplit raises ValueError on a broken IPv6 origin -> 500")
def test_broken_origin_is_refused(srv):
    response = srv.client().post("/api/count", json={}, headers={"Origin": "http://[bad"})
    assert response.status_code == 403


def test_reading_needs_no_body_or_origin(member):
    ok(feed(member))
