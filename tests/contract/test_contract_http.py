"""Pages, static files, caching, unknown routes, wrong methods and malformed bodies."""

import json
import re

import pytest
from contract_harness import invalid, ok, refused

STATIC_TYPES = {
    "app.css": {"text/css"},
    # .js: Python asks the Windows registry, so either name is fine. Browsers accept both.
    "app.js": {"text/javascript", "application/javascript"},
    "icon.svg": {"image/svg+xml"},
    "apple-touch-icon.png": {"image/png"},
    "manifest.webmanifest": {"application/manifest+json"},
}


def media_type(response):
    return response.headers["content-type"].partition(";")[0].strip()


def test_index(srv):
    page = srv.http.get("/")
    assert page.status_code == 200 and page.headers["cache-control"] == "no-cache"
    assert page.headers["content-type"].replace(" ", "").lower() == "text/html;charset=utf-8"
    text = page.content.decode("utf-8")
    assert "<title>lib·rand</title>" in text
    links = re.findall(r'(?:src|href)="(/[^"]+)"', text)
    assert "/static/app.js" in {link.partition("?")[0] for link in links}
    for link in links:
        assert srv.http.get(link).status_code == 200, link


@pytest.mark.parametrize("name", STATIC_TYPES)
def test_static_files(srv, name):
    got = srv.http.get(f"/static/{name}")
    assert got.status_code == 200 and got.content
    assert media_type(got) in STATIC_TYPES[name]
    # "no-cache" = ask every time, so an update shows at once and costs one small 304.
    assert got.headers["cache-control"] == "no-cache"
    again = srv.http.get(f"/static/{name}", headers={"If-None-Match": got.headers["etag"]})
    assert again.status_code == 304 and again.content == b""
    assert srv.http.get(f"/static/{name}", headers={"If-None-Match": '"x"'}).status_code == 200
    head = srv.http.head(f"/static/{name}")
    assert head.status_code == 200 and head.headers["content-length"] == str(len(got.content))


def test_manifest(srv):
    manifest = json.loads(srv.http.get("/static/manifest.webmanifest").content.decode("utf-8"))
    assert manifest["name"] == "lib·rand" and manifest["start_url"] == "/"
    for icon in manifest["icons"]:
        assert media_type(srv.http.get(icon["src"])) == icon["type"]


@pytest.mark.parametrize("path", [
    "/nope", "/api/nope", "/static/nope.js", "/static/", "/docs", "/redoc", "/openapi.json",
    "/static/../app.py", "/static/%2e%2e/app.py", "/static/..%2fapp.py", "/static/..%5capp.py",
    "/static/%2e%2e/%2e%2e/%2e%2e/pyproject.toml", "/static/%00", "/static//etc/passwd",
    "/api/media/1/file/a/b", "/api/media/1/file/", "/api/media", "/api/media/1/nope",
])
def test_unknown_routes(srv, path):
    status, headers, body = srv.raw("GET", path)
    assert status == 404
    if path.startswith("/api/"):
        assert json.loads(body) == {"detail": "Not Found"}
        assert headers["content-type"].startswith("application/json")


@pytest.mark.parametrize(("method", "path"), [
    ("POST", "/api/state"), ("GET", "/api/settings"), ("GET", "/api/roll"),
    ("GET", "/api/login"), ("GET", "/api/feed"), ("PUT", "/api/scan"),
    ("POST", "/api/browse"), ("GET", "/api/media/1"), ("DELETE", "/api/folders"),
    ("POST", "/api/media/1/thumb"), ("POST", "/api/media/1/file/x"), ("GET", "/api/history"),
    ("POST", "/"), ("POST", "/static/app.js"),
])
def test_wrong_methods(srv, method, path):
    # HEAD on GET routes and paths with a trailing "/" are left out: FastAPI answers 405 and
    # 307, others may answer 200 and 404. Neither the page nor players use them.
    response = srv.http.request(method, path)
    assert response.status_code == 405
    if path.startswith("/api/"):
        refused(response, 405, "Method Not Allowed")


# -------------------------------------------------------------- request bodies

BODY_ROUTES = ["/api/settings", "/api/count", "/api/roll", "/api/layout", "/api/feed",
               "/api/items", "/api/folders", "/api/folders/remove", "/api/login"]


@pytest.mark.parametrize("path", BODY_ROUTES)
def test_malformed_bodies(srv, path):
    json_type = {"Content-Type": "application/json"}
    for raw in [b"{bad", b"", b"[]", b'"text"', b"null", b"5", b'{"a":1']:
        invalid(srv.http.post(path, content=raw, headers=json_type))


@pytest.mark.parametrize(("path", "body"), [
    ("/api/count", {"query": None}),
    ("/api/count", {"query": 5}),
    ("/api/count", {"video": "maybe"}),
    ("/api/count", {"audio": None}),
    ("/api/roll", {"query": ["x"]}),
    ("/api/roll", {"ignore_case": {}}),
    ("/api/layout", {}),
    ("/api/layout", {"rows": 1}),
    ("/api/layout", {"rows": 1.5, "cols": 1}),
    ("/api/layout", {"rows": "x", "cols": 1}),
    ("/api/layout", {"rows": 1, "cols": 1, "batch": None}),
    ("/api/items", {}),
    ("/api/items", {"ids": 1}),
    ("/api/items", {"ids": ["x"]}),
    ("/api/items", {"ids": [None]}),
    ("/api/items", {"ids": [1] * 201}),
    ("/api/folders", {}),
    ("/api/folders", {"path": None}),
    ("/api/folders", {"path": 5}),
    ("/api/folders/remove", {}),
    ("/api/folders/remove", {"path": ["shows"]}),
])
def test_wrong_fields(srv, path, body):
    invalid(srv.http.post(path, json=body))


@pytest.mark.parametrize(("method", "path"), [
    ("GET", "/api/history/abc"), ("GET", "/api/history/1.5"), ("GET", "/api/media/x/thumb"),
    ("DELETE", "/api/media/x"), ("GET", "/api/media/x/file/name.mp4"),
])
def test_ids_must_be_numbers(srv, method, path):
    invalid(srv.http.request(method, path))


def test_unknown_fields_and_missing_filters_are_fine(c):
    assert ok(c.post("/api/count", json={})) == {"matched": 3, "total": 3}
    assert ok(c.post("/api/count", json={"query": "ep", "view": "feed"}))["matched"] == 2
    assert ok(c.post("/api/roll", json={})) == {"index": 0, "count": 3}


def test_posts_without_a_body(c):
    """What app.js sends for these: no body and no Content-Type."""
    for path in ["/api/scan", "/api/karma/reset", "/api/thumbs/clear", "/api/logout"]:
        ok(c.post(path))


def test_non_ascii_json_is_plain_utf8(c):
    """Both spellings of a character in a request mean the same; answers decode as UTF-8."""
    for raw in ['{"path":"é—日"}'.encode(), b'{"path":"\\u00e9\\u2014\\u65e5"}']:
        response = c.post("/api/folders", content=raw, headers={"Content-Type": "application/json"})
        refused(response, 404, "Folder not found")
