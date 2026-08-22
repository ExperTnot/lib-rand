import json
import os
import tempfile

from PySide6.QtCore import QObject, Signal

from .constants import MAX_HISTORY_BATCHES


def _normalize(entry):
    if isinstance(entry, dict):
        paths = [str(p) for p in entry.get("paths", [])]
        try:
            rows = int(entry.get("rows") or 0)
        except (TypeError, ValueError):
            rows = 0
        try:
            cols = int(entry.get("cols") or 0)
        except (TypeError, ValueError):
            cols = 0
        info = entry.get("info")
        if not isinstance(info, dict):
            info = None
    elif isinstance(entry, list):
        paths = [str(p) for p in entry]
        rows = 0
        cols = 0
        info = None
    else:
        return None
    if not paths:
        return None
    return {"paths": paths, "rows": rows, "cols": cols, "info": info}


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

    def append(self, paths, rows=0, cols=0, info=None):
        batch = {
            "paths": [str(p) for p in paths],
            "rows": int(rows),
            "cols": int(cols),
            "info": dict(info) if isinstance(info, dict) else None,
        }
        self._batches.append(batch)
        if len(self._batches) > MAX_HISTORY_BATCHES:
            self._batches = self._batches[-MAX_HISTORY_BATCHES:]
        self.save()
        self.changed.emit()
        return len(self._batches) - 1

    def set_batch_layout(self, index, rows, cols):
        batch = self.batch(index)
        if batch is None:
            return
        if batch["rows"] == int(rows) and batch["cols"] == int(cols):
            return
        batch["rows"] = int(rows)
        batch["cols"] = int(cols)
        self.save()

    def clear(self):
        if not self._batches:
            return
        self._batches = []
        self.save()
        self.changed.emit()

    def load(self):
        try:
            with open(self._path, "r", encoding="utf-8") as fh:
                data = json.load(fh)
            raw = data.get("batches", [])
            self._batches = [
                entry for entry in (_normalize(e) for e in raw) if entry is not None
            ]
        except (OSError, ValueError, AttributeError):
            self._batches = []

    def save(self):
        os.makedirs(os.path.dirname(self._path), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(self._path), suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump({"version": 2, "batches": self._batches}, fh)
            os.replace(tmp, self._path)
        except OSError:
            try:
                os.unlink(tmp)
            except OSError:
                pass
