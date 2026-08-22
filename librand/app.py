import sys

from PySide6.QtWidgets import QApplication

from .settings import Settings
from .theme import apply_theme, make_app_icon
from .ui.main_window import MainWindow


def main():
    QApplication.setApplicationName("lib-rand")
    QApplication.setOrganizationName("librand")
    QApplication.setApplicationDisplayName("lib·rand")

    app = QApplication(sys.argv)
    app.setStyle("Fusion")
    app.setWindowIcon(make_app_icon())
    apply_theme(app, Settings().get("theme"))

    window = MainWindow()
    window.show()
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
