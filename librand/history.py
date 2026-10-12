import json
import logging
import os
import tempfile

from PySide6.QtCore import QObject, Signal

from .constants import GRID_PRESETS, MAX_HISTORY_BATCHES

logger = logging.getLogger(__name__)


class HistoryModel(QObject):
    changed = Signal()

    def __init__(self, path):
        super().__init__()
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
        self.changed.emit()
        return len(self._batches) - 1

    def set_batch_layout(self, index, rows, cols):
        batch = self.batch(index)
        if batch is None or (batch["rows"], batch["cols"]) == (int(rows), int(cols)):
            return
        logger.debug("Batch %d layout %sx%s -> %sx%s", index, batch["rows"], batch["cols"],
                     rows, cols)
        batch["rows"] = int(rows)
        batch["cols"] = int(cols)
        self.save()

    def clear(self):
        if not self._batches:
            return
        logger.info("History cleared (%d batches)", len(self._batches))
        self._batches = []
        self.save()
        self.changed.emit()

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
        return {
            "paths": [str(p) for p in paths],
            "rows": rows,
            "cols": cols,
            "info": dict(info),
        }

    def load(self):
        self._batches = []
        try:
            with open(self._path, "r", encoding="utf-8") as fh:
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
        os.makedirs(os.path.dirname(self._path), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(self._path), suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump({"version": 2, "batches": self._batches}, fh)
            os.replace(tmp, self._path)
            logger.debug("Saved %d history batches", len(self._batches))
        except OSError:
            logger.warning("Could not save history to %s", self._path, exc_info=True)
            raise
        finally:
            if os.path.exists(tmp):
                os.unlink(tmp)
