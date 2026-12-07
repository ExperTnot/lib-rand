import json
import logging
import os
import tempfile
import threading

from ..constants import DEFAULTS, GRID_PRESETS, MAX_HISTORY_BATCHES

logger = logging.getLogger(__name__)

MAX_SHOWN = 200


def _show(key, value):
    if key == "win_geometry":
        return "<blob>"
    text = repr(value)
    return text if len(text) <= MAX_SHOWN else text[:MAX_SHOWN] + "..."


def _atomic_write(path, write):
    """Write next to the destination via write(fh), then swap it in. Raises OSError."""
    folder = os.path.dirname(path)
    os.makedirs(folder, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=folder, suffix=".tmp")
    try:
        with os.fdopen(fd, "wb") as fh:
            write(fh)
        os.replace(tmp, path)
    finally:
        if os.path.exists(tmp):
            os.unlink(tmp)


def atomic_write_json(path, data, **dump_kwargs):
    text = json.dumps(data, **dump_kwargs)
    _atomic_write(path, lambda fh: fh.write(text.encode("utf-8")))


def atomic_write_bytes(path, data):
    _atomic_write(str(path), lambda fh: fh.write(data))


class SettingsStore:
    """JSON-backed key/value settings with defaults. Setters return the changed keys."""

    def __init__(self, path, defaults=None):
        self._path = str(path)
        self._defaults = dict(DEFAULTS if defaults is None else defaults)
        self._values = {}
        self._lock = threading.RLock()
        self.load()

    @property
    def lock(self):
        """Hold this to read-modify-write a value (e.g. a list) without losing updates."""
        return self._lock

    @property
    def path(self):
        return self._path

    def load(self):
        self._values = dict(self._defaults)
        try:
            with open(self._path, encoding="utf-8") as fh:
                stored = json.load(fh)
            if isinstance(stored, dict):
                self._values.update(stored)
                logger.debug("Loaded %d stored settings from %s", len(stored), self._path)
        except FileNotFoundError:
            logger.info("No settings file at %s, using defaults", self._path)
        except (OSError, ValueError):
            logger.warning("Could not load settings from %s", self._path, exc_info=True)

    def save(self):
        try:
            with self._lock:
                atomic_write_json(self._path, self._values, indent=2, ensure_ascii=False)
            logger.debug("Saved settings to %s", self._path)
        except OSError:
            logger.warning("Could not save settings to %s", self._path, exc_info=True)

    def get(self, key, default=None):
        if key not in self._values:
            return default
        return self._values[key]

    def set(self, key, value):
        return self.set_many({key: value})

    def set_many(self, values):
        """Apply several keys with one disk write. Returns the keys that changed."""
        with self._lock:
            changed = [key for key, value in values.items() if self._values.get(key) != value]
            if not changed:
                return []
            logger.info(
                "Settings changed: %s",
                ", ".join(f"{k}={_show(k, values[k])}" for k in changed),
            )
            self._values.update({k: values[k] for k in changed})
            self.save()
            return changed


class History:
    """Persistent list of rolls: each roll is {paths, rows, cols, info}."""

    def __init__(self, path):
        self._path = str(path)
        self._batches = []
        self.load()

    @property
    def path(self):
        return self._path

    def batches(self):
        return self._batches

    def count(self):
        return len(self._batches)

    def batch(self, index):
        if 0 <= index < len(self._batches):
            return self._batches[index]
        return None

    def append(self, paths, rows, cols, info):
        entry = {
            "paths": [str(p) for p in paths],
            "rows": int(rows),
            "cols": int(cols),
            "info": dict(info),
        }
        self._batches.append(entry)
        logger.info("History append: %d paths, layout %dx%d", len(entry["paths"]), rows, cols)
        if len(self._batches) > MAX_HISTORY_BATCHES:
            self._batches = self._batches[-MAX_HISTORY_BATCHES:]
        self.save()
        return len(self._batches) - 1

    def set_batch_layout(self, index, rows, cols):
        """Returns True when the stored layout changed."""
        batch = self.batch(index)
        if batch is None or (batch["rows"], batch["cols"]) == (int(rows), int(cols)):
            return False
        logger.debug("Batch %d layout %sx%s -> %sx%s", index, batch["rows"], batch["cols"],
                     rows, cols)
        batch["rows"] = int(rows)
        batch["cols"] = int(cols)
        self.save()
        return True

    def clear(self):
        """Returns True when there was something to clear."""
        if not self._batches:
            return False
        logger.info("History cleared (%d batches)", len(self._batches))
        self._batches = []
        self.save()
        return True

    @staticmethod
    def _parse_entry(raw):
        if not isinstance(raw, dict):
            return None
        paths = raw.get("paths")
        if not isinstance(paths, list) or not paths:
            return None
        try:
            rows = int(raw["rows"])
            cols = int(raw["cols"])
        except (KeyError, TypeError, ValueError):
            return None
        if (rows, cols) not in GRID_PRESETS:
            return None
        info = raw.get("info")
        if not isinstance(info, dict) or not info:
            return None
        return {"paths": [str(p) for p in paths], "rows": rows, "cols": cols, "info": dict(info)}

    def load(self):
        self._batches = []
        try:
            with open(self._path, encoding="utf-8") as fh:
                data = json.load(fh)
        except FileNotFoundError:
            logger.info("No history file at %s", self._path)
            return
        except (OSError, ValueError):
            logger.warning("Could not load history from %s", self._path, exc_info=True)
            return
        raw_batches = data.get("batches", []) if isinstance(data, dict) else []
        self._batches = [e for e in map(self._parse_entry, raw_batches) if e]
        if len(self._batches) != len(raw_batches):
            logger.warning("Dropped %d invalid history entries",
                           len(raw_batches) - len(self._batches))
        logger.debug("Loaded %d history batches", len(self._batches))

    def save(self):
        try:
            atomic_write_json(self._path, {"version": 2, "batches": self._batches})
            logger.debug("Saved %d history batches", len(self._batches))
        except OSError:
            logger.warning("Could not save history to %s", self._path, exc_info=True)
            raise
