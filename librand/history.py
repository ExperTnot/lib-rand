from PySide6.QtCore import QObject, Signal

from .core.store import History


class HistoryModel(QObject):
    """Qt wrapper around core History that emits `changed` when rolls are added or cleared."""

    changed = Signal()

    def __init__(self, path):
        super().__init__()
        self._history = History(path)

    @property
    def path(self):
        return self._history.path

    def batches(self):
        return self._history.batches()

    def count(self):
        return self._history.count()

    def batch(self, index):
        return self._history.batch(index)

    def append(self, paths, rows, cols, info):
        index = self._history.append(paths, rows, cols, info)
        self.changed.emit()
        return index

    def set_batch_layout(self, index, rows, cols):
        self._history.set_batch_layout(index, rows, cols)

    def clear(self):
        if self._history.clear():
            self.changed.emit()

    def load(self):
        self._history.load()

    def save(self):
        self._history.save()
