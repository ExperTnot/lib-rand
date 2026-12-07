from PySide6.QtCore import QThread, Signal

from .core.scan import run_scan


class ScanWorker(QThread):
    progressed = Signal(str)
    finished_scan = Signal(int, int, int, int)

    def __init__(self, library, roots, parent=None):
        super().__init__(parent)
        self._library = library
        self._roots = [str(r) for r in roots]
        self._stop = False

    def stop(self):
        self._stop = True

    def run(self):
        result = run_scan(
            self._library, self._roots,
            progress=self.progressed.emit,
            should_stop=lambda: self._stop,
        )
        self.finished_scan.emit(*result)
