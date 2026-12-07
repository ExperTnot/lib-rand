import os

from PySide6.QtCore import QObject, QStandardPaths, Signal

from .core.store import SettingsStore


def data_dir():
    return QStandardPaths.writableLocation(QStandardPaths.StandardLocation.AppDataLocation)


def cache_dir():
    return QStandardPaths.writableLocation(QStandardPaths.StandardLocation.CacheLocation)


class Settings(QObject):
    """Qt wrapper around SettingsStore that emits `changed(key)`."""

    changed = Signal(str)

    def __init__(self):
        super().__init__()
        self._store = SettingsStore(os.path.join(data_dir(), "settings.json"))

    @property
    def path(self):
        return self._store.path

    def load(self):
        self._store.load()

    def save(self):
        self._store.save()

    def get(self, key, default=None):
        return self._store.get(key, default)

    def set(self, key, value):
        for changed in self._store.set(key, value):
            self.changed.emit(changed)

    def set_many(self, values):
        """Apply several keys with one disk write and one save."""
        for changed in self._store.set_many(values):
            self.changed.emit(changed)
