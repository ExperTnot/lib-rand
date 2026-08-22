import json
import os
import tempfile

from PySide6.QtCore import QObject, QStandardPaths, Signal


def data_dir():
    base = QStandardPaths.writableLocation(QStandardPaths.StandardLocation.AppDataLocation)
    return base


def cache_dir():
    base = QStandardPaths.writableLocation(QStandardPaths.StandardLocation.CacheLocation)
    return base


class Settings(QObject):
    changed = Signal(str)

    def __init__(self):
        super().__init__()
        self._path = os.path.join(data_dir(), "settings.json")
        self._values = {}
        self.load()

    @property
    def path(self):
        return self._path

    def load(self):
        from .constants import DEFAULTS
        self._values = dict(DEFAULTS)
        try:
            with open(self._path, "r", encoding="utf-8") as fh:
                stored = json.load(fh)
            if isinstance(stored, dict):
                for key, value in stored.items():
                    self._values[key] = value
        except (OSError, ValueError):
            pass
        for key, default in DEFAULTS.items():
            if key not in self._values:
                self._values[key] = default

    def save(self):
        os.makedirs(os.path.dirname(self._path), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(self._path), suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump(self._values, fh, indent=2, ensure_ascii=False)
            os.replace(tmp, self._path)
        except OSError:
            try:
                os.unlink(tmp)
            except OSError:
                pass

    def get(self, key, default=None):
        if key not in self._values:
            return default
        return self._values[key]

    def set(self, key, value):
        if self._values.get(key) == value:
            return
        self._values[key] = value
        self.save()
        self.changed.emit(key)

    def set_many(self, values):
        """Apply several keys with one disk write and one save."""
        changed_keys = [
            key for key, value in values.items()
            if self._values.get(key) != value
        ]
        if not changed_keys:
            return
        self._values.update(values)
        self.save()
        for key in changed_keys:
            self.changed.emit(key)
