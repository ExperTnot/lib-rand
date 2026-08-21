import json
import os
import tempfile

from PySide6.QtCore import QObject, Signal

from .constants import MAX_HISTORY_BATCHES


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

    def append(self, paths):
        batch = [str(p) for p in paths]
        self._batches.append(batch)
        if len(self._batches) > MAX_HISTORY_BATCHES:
            self._batches = self._batches[-MAX_HISTORY_BATCHES:]
        self.save()
        self.changed.emit()
        return len(self._batches) - 1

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
            batches = data.get("batches", [])
            self._batches = [
                [str(p) for p in batch]
                for batch in batches
                if isinstance(batch, list) and batch
            ]
        except (OSError, ValueError, AttributeError):
            self._batches = []

    def save(self):
        os.makedirs(os.path.dirname(self._path), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(self._path), suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump({"version": 1, "batches": self._batches}, fh)
            os.replace(tmp, self._path)
        except OSError:
            try:
                os.unlink(tmp)
            except OSError:
                pass
