import logging
import sys

from PySide6.QtGui import QFont, QFontDatabase
from PySide6.QtWidgets import QApplication

from .logging_setup import log_exit, setup_logging
from .settings import Settings
from .theme import apply_theme, make_app_icon
from .ui.event_trace import EventTracer
from .ui.main_window import MainWindow

logger = logging.getLogger(__name__)


def _setup_font(app):
    if sys.platform != "win32":
        return
    families = set(QFontDatabase.families())
    for family in ("Segoe UI Variable Text", "Segoe UI"):
        if family in families:
            font = QFont(family)
            font.setPixelSize(13)
            app.setFont(font)
            return


def main():
    QApplication.setApplicationName("lib-rand")
    QApplication.setOrganizationName("librand")
    QApplication.setApplicationDisplayName("lib·rand")
    setup_logging()

    app = QApplication(sys.argv)
    app.setStyle("Fusion")
    _setup_font(app)
    app.setWindowIcon(make_app_icon())
    tracer = EventTracer(app)
    app.installEventFilter(tracer)
    apply_theme(app, Settings().get("theme"))

    window = MainWindow()
    window.show()
    code = app.exec()
    log_exit(code)
    return code


if __name__ == "__main__":
    sys.exit(main())
