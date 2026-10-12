import json
import logging
import os
import tempfile

from PySide6.QtCore import QObject, QStandardPaths, Signal

logger = logging.getLogger(__name__)


def data_dir():
    return QStandardPaths.writableLocation(QStandardPaths.StandardLocation.AppDataLocation)


def cache_dir():
    return QStandardPaths.writableLocation(QStandardPaths.StandardLocation.CacheLocation)


MAX_SHOWN = 200


def _show(key, value):
    if key == "win_geometry":
        return "<blob>"
    text = repr(value)
    return text if len(text) <= MAX_SHOWN else text[:MAX_SHOWN] + "..."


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
            logger.debug("Loaded %d stored settings from %s", len(stored), self._path)
        except FileNotFoundError:
            logger.info("No settings file at %s, using defaults", self._path)
        except (OSError, ValueError):
            logger.warning("Could not load settings from %s", self._path, exc_info=True)

    def save(self):
        os.makedirs(os.path.dirname(self._path), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(self._path), suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump(self._values, fh, indent=2, ensure_ascii=False)
            os.replace(tmp, self._path)
            logger.debug("Saved settings to %s", self._path)
        except OSError:
            logger.warning("Could not save settings to %s", self._path, exc_info=True)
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
        logger.info("Setting changed: %s = %s", key, _show(key, value))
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
        logger.info(
            "Settings changed: %s",
            ", ".join(f"{k}={_show(k, values[k])}" for k in changed_keys),
        )
        self._values.update(values)
        self.save()
        for key in changed_keys:
            self.changed.emit(key)
