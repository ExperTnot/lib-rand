import sys

from PySide6.QtWidgets import QApplication

from .theme import apply_theme, make_app_icon


def main():
    QApplication.setApplicationName("lib-rand")
    QApplication.setOrganizationName("librand")
    QApplication.setApplicationDisplayName("lib·rand")

    app = QApplication(sys.argv)
    app.setStyle("Fusion")
    app.setWindowIcon(make_app_icon())

    from .settings import Settings
    apply_theme(app, Settings().get("theme"))

    from .ui.main_window import MainWindow
    window = MainWindow()
    window.show()

    rc = app.exec()
    return rc


if __name__ == "__main__":
    sys.exit(main())
