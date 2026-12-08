"""FastAPI app: JSON API + static single-page front end."""

import logging
import math
import os
import re
import threading
import time
import unicodedata
from collections import OrderedDict
from contextlib import asynccontextmanager
from pathlib import Path
from urllib.parse import urlsplit

import anyio.to_thread
from fastapi import FastAPI, HTTPException, Request
from fastapi.responses import FileResponse, JSONResponse, Response
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, Field

from .. import __version__
from ..constants import DEFAULTS, GRID_PRESETS, RESCAN_INTERVALS, THUMB_QUALITY
from ..core import media
from ..core import roll as rolling
from .auth import LINK_TTL_S, SESSION_COOKIE, SESSION_TTL_S, Signer
from .state import AppState, PathError

logger = logging.getLogger(__name__)

STATIC_DIR = Path(__file__).parent / "static"
LOGIN_FAIL_DELAY_S = 1.0
SAFE_METHODS = ("GET", "HEAD", "OPTIONS")

# What iOS Safari plays natively; everything else goes to VLC/Infuse.
BROWSER_TYPES = {
    ".mp4": "video/mp4", ".m4v": "video/x-m4v", ".mov": "video/quicktime",
    ".3gp": "video/3gpp",
    ".mp3": "audio/mpeg", ".m4a": "audio/mp4", ".aac": "audio/aac",
    ".wav": "audio/wav", ".flac": "audio/flac",
}
OTHER_TYPES = {
    ".mkv": "video/x-matroska", ".webm": "video/webm", ".avi": "video/x-msvideo",
    ".wmv": "video/x-ms-wmv", ".ogg": "audio/ogg", ".opus": "audio/opus",
    ".ts": "video/mp2t",
}

WEB_DEFAULTS = {"tap_action": "browser", "thumb_prepare": False}
FEED_ORDERS_KEPT = 4   # shuffles cached (seed + filters), so paging never re-sorts the library
FEED_LOOKAHEAD = 60    # cards after a page whose thumbnails are made in advance

SETTING_CHOICES = {
    "layout_memory": ("sticky", "creation"),
    "karma_mode": ("pool", "time"),
    "pool_window_unit": ("percent", "count"),
    "theme": ("system", "dark", "light"),
    "card_details": ("hover", "always", "never"),
    "tap_action": ("browser", "vlc", "infuse", "menu"),
}
SETTING_BOOLS = ("ignore_case", "filter_audio", "filter_video", "rescan_on_start", "thumb_prepare")
CLIENT_KEYS = (
    *SETTING_BOOLS, *SETTING_CHOICES, "grid_rows", "grid_cols", "half_life_hours",
    "pool_window_value", "thumb_width", "rescan_interval_sec",
)


# ------------------------------------------------------------------ models

class Filters(BaseModel):
    query: str = ""
    ignore_case: bool = True
    video: bool = True
    audio: bool = True

    def kinds(self):
        return [k for k in rolling.KINDS if getattr(self, k)]


class FeedBody(Filters):
    seed: str = Field(min_length=1, max_length=32)
    cycle: int = Field(0, ge=0)
    after: str | None = Field(None, max_length=32)
    limit: int = Field(24, ge=1, le=60)


class IdsBody(BaseModel):
    ids: list[int] = Field(max_length=200)


class LoginBody(BaseModel):
    password: str


class FolderBody(BaseModel):
    path: str


class LayoutBody(BaseModel):
    rows: int
    cols: int
    batch: int = -1


# ----------------------------------------------------------------- helpers

def _setting(state, key):
    value = state.settings.get(key)
    if value is None:
        value = WEB_DEFAULTS.get(key, DEFAULTS.get(key))
    return value


def _validate_setting(key, value):  # noqa: PLR0911 (one early return per setting type)
    if key in SETTING_BOOLS:
        return bool(value)
    if key in SETTING_CHOICES:
        if value not in SETTING_CHOICES[key]:
            raise HTTPException(400, f"Invalid value for {key}")
        return value
    try:
        if key == "half_life_hours":
            number = float(value)
            if not math.isfinite(number):
                raise ValueError
            return min(24 * 365, max(0.05, number))
        number = int(value)
    except (TypeError, ValueError):
        raise HTTPException(400, f"Invalid value for {key}") from None
    if key == "pool_window_value":
        return min(100_000, max(1, number))
    if key == "thumb_width":
        allowed = [w for _, w in THUMB_QUALITY]
        return min(allowed, key=lambda w: abs(w - number))
    if key == "rescan_interval_sec":
        allowed = [s for _, s in RESCAN_INTERVALS]
        return number if number in allowed else 0
    if key in ("grid_rows", "grid_cols"):
        return number
    raise HTTPException(400, f"Unknown setting {key}")


def _ext(path):
    return os.path.splitext(path)[1].lower()


def _item_json(state, signer, item):
    ext = _ext(item.path)
    rel = state.root.relative(item.path)
    folder, _, name = rel.rpartition("/")
    return {
        "id": item.id,
        "title": item.title,
        "kind": item.kind,
        "size": item.size,
        "ext": ext.lstrip("."),
        "name": name or rel,
        "folder": folder,
        "playable": ext in BROWSER_TYPES,
        "v": f"{int(item.mtime)}-{item.size}-{media.THUMB_VERSION}",
        "file": _file_url(signer, item),
    }


def _link_name(path):
    """ASCII-only file name for player links.

    iOS players get the stream URL percent-encoded inside their own URL scheme, and
    some decode it twice: a name with spaces, '&', '#' or accents then breaks. The
    server ignores this part of the path (downloads still get the real name)."""
    stem, ext = os.path.splitext(os.path.basename(path))
    ascii_stem = unicodedata.normalize("NFKD", stem).encode("ascii", "ignore").decode()
    slug = re.sub(r"[^A-Za-z0-9._-]+", "-", ascii_stem).strip("-.")[:80] or "media"
    safe_ext = re.sub(r"[^A-Za-z0-9]", "", ext)[:8]
    return f"{slug}.{safe_ext.lower()}" if safe_ext else slug


def _file_url(signer, item):
    """Relative stream URL with a signed token, so VLC/Infuse can open it without a login."""
    name = _link_name(item.path)
    token = signer.sign(f"file:{item.id}", LINK_TTL_S)
    return f"/api/media/{item.id}/file/{name}?t={token}"


def _pool(state, filters):
    items = state.library.pool(filters.kinds())
    return rolling.filter_items(items, filters.query, filters.ignore_case)


def _norm(path):
    return os.path.normcase(os.path.realpath(path))


def _get_item(state, media_id):
    rows = state.library.items_by_ids([media_id])
    if not rows:
        raise HTTPException(404, "Not in the library")
    item = rows[0]
    if not state.root.contains(item.path):
        raise HTTPException(403, "Outside the media folder")
    return item


# --------------------------------------------------------------------- app

def create_app(config):  # noqa: PLR0915 (route registration)
    state = AppState(config)
    signer = Signer(config.secret, config.password)

    @asynccontextmanager
    async def lifespan(_app):
        state.start()
        yield
        state.shutdown()

    app = FastAPI(title="lib·rand", version=__version__, lifespan=lifespan,
                  docs_url=None, redoc_url=None, openapi_url=None)
    app.state.librand = state

    def authed(request):
        if not config.auth_required:
            return True
        return signer.verify("session", request.cookies.get(SESSION_COOKIE))

    @app.middleware("http")
    async def require_login(request: Request, call_next):
        path = request.url.path
        if request.method not in SAFE_METHODS:
            # Browsers send Origin on cross-site writes: refuse them (CSRF guard).
            origin = request.headers.get("origin")
            if origin and urlsplit(origin).netloc != request.headers.get("host"):
                return JSONResponse({"detail": "Cross-site request refused"}, status_code=403)
        if path.startswith("/api/") and path not in ("/api/auth", "/api/login"):
            link_ok = path.startswith("/api/media/") and "/file/" in path and signer.verify(
                f"file:{path.split('/')[3]}", request.query_params.get("t"))
            if not link_ok and not authed(request):
                return JSONResponse({"detail": "Login required"}, status_code=401)
        response = await call_next(request)
        if path == "/" or path.startswith("/static/"):
            response.headers["Cache-Control"] = "no-cache"
        return response

    # ---------------------------------------------------------------- auth

    @app.get("/api/auth")
    def auth_state(request: Request):
        return {"required": config.auth_required, "ok": authed(request)}

    @app.post("/api/login")
    def login(body: LoginBody, request: Request):
        if not config.auth_required:
            return {"ok": True}
        if not signer.check_password(body.password):
            logger.warning("Failed login from %s", request.client.host if request.client else "?")
            time.sleep(LOGIN_FAIL_DELAY_S)
            raise HTTPException(401, "Wrong password")
        response = JSONResponse({"ok": True})
        response.set_cookie(
            SESSION_COOKIE, signer.sign("session", SESSION_TTL_S), max_age=SESSION_TTL_S,
            httponly=True, samesite="lax", secure=request.url.scheme == "https",
        )
        logger.info("Login from %s", request.client.host if request.client else "?")
        return response

    @app.post("/api/logout")
    def logout():
        response = JSONResponse({"ok": True})
        response.delete_cookie(SESSION_COOKIE)
        return response

    # --------------------------------------------------------------- state

    @app.get("/api/state")
    def get_state():
        ffmpeg, _ = state.thumbs.tools()
        return {
            "version": __version__,
            "settings": {key: _setting(state, key) for key in CLIENT_KEYS},
            "folders": [{"path": state.root.relative(p), "exists": os.path.isdir(p)}
                        for p in state.roots()],
            "total": state.library.total_count(),
            "kinds": state.library.kind_counts(),
            "rolls": state.history.count(),
            "scan": state.scanner.status(),
            "ffmpeg": bool(ffmpeg),
            "auth": config.auth_required,
            "presets": GRID_PRESETS,
            "rescan_intervals": RESCAN_INTERVALS,
            "thumb_quality": THUMB_QUALITY,
        }

    @app.post("/api/settings")
    def set_settings(values: dict):
        clean = {}
        for key, value in values.items():
            if key not in CLIENT_KEYS:
                raise HTTPException(400, f"Unknown setting {key}")
            clean[key] = _validate_setting(key, value)
        if "grid_rows" in clean or "grid_cols" in clean:
            rows = clean.get("grid_rows", _setting(state, "grid_rows"))
            cols = clean.get("grid_cols", _setting(state, "grid_cols"))
            if (rows, cols) not in GRID_PRESETS:
                raise HTTPException(400, "Unknown layout")
        changed = state.settings.set_many(clean)
        if "thumb_width" in changed:
            state.thumbs.clear_failures()
        if "thumb_width" in changed or "thumb_prepare" in changed:
            state.preparer.poke()
        return {"changed": changed}

    @app.post("/api/count")
    def count(filters: Filters):
        total = state.library.total_count()
        kinds = filters.kinds()
        if not filters.query.strip():
            counts = state.library.kind_counts()
            matched = sum(counts.get(k, 0) for k in kinds)
        else:
            matched = len(_pool(state, filters))
        return {"matched": matched, "total": total}

    # --------------------------------------------------------------- rolls

    @app.post("/api/roll")
    def roll(filters: Filters):
        if not filters.kinds():
            raise HTTPException(400, "At least one media type must stay selected")
        pool = _pool(state, filters)
        if not pool:
            raise HTTPException(
                409,
                "No library items match the current search and filters."
                if state.library.total_count()
                else "The library is empty. Add a folder first.",
            )
        rows, cols = rolling.valid_preset(_setting(state, "grid_rows"),
                                          _setting(state, "grid_cols"))
        filters_info = {"query": filters.query, "ignore_case": filters.ignore_case,
                        "audio": filters.audio, "video": filters.video}
        with state.history_lock:
            picks, info, sampler = rolling.roll(
                state.library, lambda k: _setting(state, k), pool,
                rows=rows, cols=cols, filters=filters_info,
            )
            if not picks:
                raise HTTPException(409, "Nothing to roll")
            index = state.history.append([p.path for p in picks], rows, cols, info)
        logger.info("Roll %d: pool=%d picks=%d mode=%s", index + 1, len(pool), len(picks),
                    sampler.mode)
        return {"index": index, "count": len(picks)}

    @app.get("/api/history/{index}")
    def get_roll(index: int):
        with state.history_lock:
            n = state.history.count()
            if index < 0:
                index = n + index
            batch = state.history.batch(index)
            if batch is None:
                raise HTTPException(404, "No such roll")
            batch = {**batch, "paths": list(batch["paths"])}
        items = state.library.items_for_paths(batch["paths"])
        return {
            "index": index,
            "count": n,
            "rows": batch["rows"],
            "cols": batch["cols"],
            "info": batch["info"],
            "items": [_item_json(state, signer, it) for it in items],
            "missing": len(batch["paths"]) - len(items),
        }

    @app.delete("/api/history")
    def clear_history():
        with state.history_lock:
            state.history.clear()
        return {"ok": True}

    @app.post("/api/layout")
    def set_layout(body: LayoutBody):
        if (body.rows, body.cols) not in GRID_PRESETS:
            raise HTTPException(400, "Unknown layout")
        memory = _setting(state, "layout_memory")
        with state.history_lock:
            if memory != "creation" and 0 <= body.batch < state.history.count():
                state.history.set_batch_layout(body.batch, body.rows, body.cols)
            state.settings.set_many({"grid_rows": body.rows, "grid_cols": body.cols})
        return {"ok": True, "memory": memory}

    feed_orders = OrderedDict()
    feed_lock = threading.Lock()

    def feed_order(body):
        key = (body.seed, tuple(body.kinds()), body.query, body.ignore_case,
               state.library.version)
        order = feed_orders.get(key)
        if order is None:
            order = feed_orders[key] = rolling.FeedOrder(_pool(state, body), body.seed)
            while len(feed_orders) > FEED_ORDERS_KEPT:
                feed_orders.popitem(last=False)
        feed_orders.move_to_end(key)
        return order

    @app.post("/api/feed")
    def feed(body: FeedBody):
        """Endless shuffle of the matching items; read-only (no history, no karma).

        Each item carries its thumbnail's shape ("ar": width/height, 0 = none, null =
        not made yet) so the page can size cards at once; thumbnails of this page and
        the next FEED_LOOKAHEAD cards that don't exist yet are queued right away."""
        if not body.kinds():
            raise HTTPException(400, "At least one media type must stay selected")
        with feed_lock:
            order = feed_order(body)
            page, more = order.page(body.cycle, body.after, body.limit)
            ahead = order.page(body.cycle, page[-1][0], FEED_LOOKAHEAD)[0] if more else []
            pool_size = len(order.pool)
        upcoming = [it for _, it in page] + [it for _, it in ahead]
        shapes = state.thumbs.ratios_for(upcoming)
        state.thumbs.prefetch([it for it in upcoming if shapes[it.id] is None])
        items = [{**_item_json(state, signer, it), "key": key, "ar": shapes[it.id]}
                 for key, it in page]
        return {"items": items, "more": more, "pool": pool_size}

    @app.post("/api/items")
    def items_by_ids(body: IdsBody):
        """Current data (with fresh player links) for known ids, in the given order."""
        found = {it.id: it for it in state.library.items_by_ids(body.ids)}
        rows = [found[i] for i in body.ids if i in found]
        shapes = state.thumbs.ratios_for(rows)
        return {"items": [{**_item_json(state, signer, it), "ar": shapes[it.id]} for it in rows]}

    @app.post("/api/karma/reset")
    def reset_karma():
        state.library.reset_karma()
        return {"ok": True}

    # ------------------------------------------------------------- library

    @app.post("/api/scan")
    def scan():
        if not state.roots():
            raise HTTPException(409, "Add a folder first")
        state.scanner.start()
        return state.scanner.status()

    @app.get("/api/scan")
    def scan_status():
        return state.scanner.status()

    @app.get("/api/browse")
    def browse(path: str = ""):
        try:
            target = state.root.resolve(path)
        except PathError as exc:
            raise HTTPException(400, str(exc)) from None
        if not target.is_dir():
            raise HTTPException(404, "Folder not found")
        roots = {_norm(p) for p in state.roots()}
        dirs = []
        try:
            with os.scandir(target) as it:
                for entry in it:
                    try:
                        if entry.name.startswith(".") or not entry.is_dir():
                            continue
                    except OSError:
                        continue
                    full = os.path.join(target, entry.name)
                    dirs.append({
                        "name": entry.name,
                        "path": state.root.relative(full),
                        "in_library": _norm(full) in roots,
                    })
        except OSError as exc:
            raise HTTPException(403, f"Cannot read folder: {exc.strerror or exc}") from None
        dirs.sort(key=lambda d: d["name"].lower())
        rel = state.root.relative(target)
        return {
            "path": rel,
            "parent": None if not rel else rel.rpartition("/")[0],
            "in_library": _norm(target) in roots,
            "dirs": dirs,
        }

    @app.post("/api/folders")
    def add_folder(body: FolderBody):
        try:
            target = state.root.resolve(body.path)
        except PathError as exc:
            raise HTTPException(400, str(exc)) from None
        if not target.is_dir():
            raise HTTPException(404, "Folder not found")
        with state.settings.lock:
            paths = state.roots()
            if _norm(target) in {_norm(p) for p in paths}:
                raise HTTPException(409, "That folder is already in your library.")
            state.settings.set("paths", [*paths, str(target)])
        logger.info("Folder added: %s", target)
        state.scanner.start()
        return {"ok": True}

    @app.post("/api/folders/remove")
    def remove_folder(body: FolderBody):
        try:
            wanted = _norm(state.root.resolve(body.path))
        except PathError:
            wanted = None
        with state.settings.lock:
            paths = state.roots()
            keep = [p for p in paths
                    if _norm(p) != wanted and state.root.relative(p) != body.path]
            if len(keep) == len(paths):
                raise HTTPException(404, "Folder is not in the library")
            state.settings.set("paths", keep)
        logger.info("Folder removed: %s", body.path)
        state.scanner.start()
        return {"ok": True}

    @app.post("/api/thumbs/clear")
    def clear_thumbs():
        removed = state.thumbs.clear()
        state.preparer.poke()
        return {"removed": removed}

    @app.get("/api/thumbs/stats")
    def thumb_stats():
        return {**state.thumbs.stats(), "prepare": state.preparer.state}

    # --------------------------------------------------------------- media

    @app.delete("/api/media/{media_id}")
    def remove_media(media_id: int):
        item = _get_item(state, media_id)
        state.library.remove_paths([item.path])
        return {"ok": True}

    @app.get("/api/media/{media_id}/thumb")
    async def thumb(media_id: int):
        item = await anyio.to_thread.run_sync(_get_item, state, media_id)
        path = await state.thumbs.get(item)
        if path is None:
            return Response(status_code=204, headers={"Cache-Control": "private, max-age=600"})
        return FileResponse(path, media_type="image/jpeg",
                            headers={"Cache-Control": "private, max-age=604800"})

    @app.api_route("/api/media/{media_id}/file/{name}", methods=["GET", "HEAD"])
    def media_file(media_id: int, name: str, download: bool = False):  # noqa: ARG001
        item = _get_item(state, media_id)
        if not os.path.isfile(item.path):
            raise HTTPException(404, "File is gone — rescan the library")
        ext = _ext(item.path)
        media_type = BROWSER_TYPES.get(ext) or OTHER_TYPES.get(ext) or "application/octet-stream"
        return FileResponse(
            item.path, media_type=media_type,
            filename=os.path.basename(item.path),
            content_disposition_type="attachment" if download else "inline",
        )

    # -------------------------------------------------------------- static

    @app.get("/")
    def index():
        return FileResponse(STATIC_DIR / "index.html")

    app.mount("/static", StaticFiles(directory=STATIC_DIR), name="static")
    return app
