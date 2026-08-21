DARK_QSS = """
QWidget { background-color: #17181c; color: #e6e7ea; font-size: 13px; }
QMainWindow, QDialog { background-color: #17181c; }
QFrame#MediaCard {
    background-color: #20222a;
    border: 2px solid transparent;
    border-radius: 10px;
}
QFrame#MediaCard:hover { background-color: #262933; }
QFrame#MediaCard[selected="true"] { border: 2px solid #4f8cff; background-color: #262b38; }
QLabel#CardTitle {
    color: #cfd2da; background: transparent; padding: 0px 2px;
}
QLineEdit {
    background-color: #20222a; border: 1px solid #33363f; border-radius: 6px;
    padding: 6px 10px; selection-background-color: #4f8cff;
}
QLineEdit:focus { border: 1px solid #4f8cff; }
QCheckBox { spacing: 6px; background: transparent; }
QCheckBox::indicator {
    width: 16px; height: 16px; border-radius: 4px;
    border: 1px solid #444752; background: #20222a;
}
QCheckBox::indicator:checked { background: #4f8cff; border-color: #4f8cff; }
QPushButton {
    background-color: #262933; color: #e6e7ea; border: 1px solid #33363f;
    border-radius: 6px; padding: 6px 14px;
}
QPushButton:hover { background-color: #2d313d; border-color: #3f4450; }
QPushButton:pressed { background-color: #22242c; }
QPushButton:disabled { color: #6a6d78; background-color: #20222a; }
QPushButton#PrimaryButton {
    background-color: #4f8cff; border: none; color: white; font-weight: 600; padding: 8px 20px;
}
QPushButton#PrimaryButton:hover { background-color: #639aff; }
QPushButton#PrimaryButton:pressed { background-color: #3f76dd; }
QPushButton#DangerButton { color: #ff7b72; }
QComboBox {
    background-color: #20222a; border: 1px solid #33363f; border-radius: 6px; padding: 5px 10px;
}
QComboBox:hover { border-color: #3f4450; }
QComboBox::drop-down { border: none; width: 18px; }
QComboBox::down-arrow {
    image: none; border-left: 4px solid transparent; border-right: 4px solid transparent;
    border-top: 5px solid #9a9daa; margin-right: 6px;
}
QComboBox QAbstractItemView {
    background-color: #20222a; border: 1px solid #33363f;
    selection-background-color: #31405c; outline: none;
}
QListWidget {
    background-color: #1c1e24; border: 1px solid #2b2e37; border-radius: 6px; padding: 4px;
}
QListWidget::item { padding: 6px 8px; border-radius: 4px; }
QListWidget::item:selected { background-color: #31405c; color: white; }
QMenu { background-color: #20222a; border: 1px solid #343845; padding: 4px; }
QMenu::item { padding: 6px 22px 6px 12px; border-radius: 4px; }
QMenu::item:selected { background-color: #31405c; color: white; }
QMenu::separator { height: 1px; background: #343845; margin: 4px 6px; }
QToolTip {
    background-color: #101116; color: #dfe1e6; border: 1px solid #3a3e49;
    padding: 5px 8px; border-radius: 4px;
}
QStatusBar { background: #1b1d23; border-top: 1px solid #26282f; color: #9a9daa; }
QStatusBar QLabel { color: #9a9daa; background: transparent; }
QProgressBar {
    background: #20222a; border: 1px solid #33363f; border-radius: 5px;
    text-align: center; color: #cfd2da; max-height: 14px;
}
QProgressBar::chunk { background: #4f8cff; border-radius: 4px; }
QTabWidget::pane { border: 1px solid #2b2e37; border-radius: 6px; top: -1px; }
QTabBar::tab {
    background: transparent; color: #9a9daa; padding: 8px 16px;
    border-bottom: 2px solid transparent;
}
QTabBar::tab:selected { color: white; border-bottom: 2px solid #4f8cff; }
QSlider::groove:horizontal { height: 4px; background: #33363f; border-radius: 2px; }
QSlider::handle:horizontal {
    width: 14px; height: 14px; margin: -6px 0; border-radius: 7px; background: #4f8cff;
}
QScrollBar:vertical { background: transparent; width: 10px; margin: 2px; }
QScrollBar::handle:vertical { background: #33363f; border-radius: 4px; min-height: 30px; }
QScrollBar::handle:vertical:hover { background: #414552; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QScrollBar:horizontal { background: transparent; height: 10px; margin: 2px; }
QScrollBar::handle:horizontal { background: #33363f; border-radius: 4px; min-width: 30px; }
QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal { width: 0; }
QScrollArea { border: none; background: transparent; }
QSplitter::handle { background: #26282f; }
"""

LIGHT_QSS = """
QWidget { background-color: #f4f5f7; color: #23262e; font-size: 13px; }
QMainWindow, QDialog { background-color: #f4f5f7; }
QFrame#MediaCard {
    background-color: #ffffff; border: 2px solid transparent; border-radius: 10px;
}
QFrame#MediaCard:hover { background-color: #f0f4ff; }
QFrame#MediaCard[selected="true"] { border: 2px solid #3574f0; background-color: #eef4ff; }
QLabel#CardTitle { color: #33384a; background: transparent; padding: 0px 2px; }
QLineEdit {
    background-color: #ffffff; border: 1px solid #ccd0da; border-radius: 6px; padding: 6px 10px;
}
QLineEdit:focus { border: 1px solid #3574f0; }
QCheckBox { spacing: 6px; background: transparent; }
QCheckBox::indicator {
    width: 16px; height: 16px; border-radius: 4px; border: 1px solid #b6bcc9; background: #ffffff;
}
QCheckBox::indicator:checked { background: #3574f0; border-color: #3574f0; }
QPushButton {
    background-color: #ffffff; border: 1px solid #ccd0da; border-radius: 6px; padding: 6px 14px;
}
QPushButton:hover { background-color: #eef1f6; }
QPushButton:disabled { color: #a5abb8; }
QPushButton#PrimaryButton { background-color: #3574f0; border: none; color: white; font-weight: 600; padding: 8px 20px; }
QPushButton#PrimaryButton:hover { background-color: #4c85f2; }
QPushButton#DangerButton { color: #cc3f3f; }
QComboBox {
    background-color: #ffffff; border: 1px solid #ccd0da; border-radius: 6px; padding: 5px 10px;
}
QComboBox::drop-down { border: none; width: 18px; }
QComboBox::down-arrow {
    image: none; border-left: 4px solid transparent; border-right: 4px solid transparent;
    border-top: 5px solid #6a7080; margin-right: 6px;
}
QComboBox QAbstractItemView {
    background-color: #ffffff; border: 1px solid #ccd0da; selection-background-color: #dbe7ff;
    selection-color: #23262e; outline: none;
}
QListWidget { background-color: #ffffff; border: 1px solid #dde0e7; border-radius: 6px; padding: 4px; }
QListWidget::item { padding: 6px 8px; border-radius: 4px; }
QListWidget::item:selected { background-color: #dbe7ff; color: #23262e; }
QMenu { background-color: #ffffff; border: 1px solid #d4d8e0; padding: 4px; }
QMenu::item { padding: 6px 22px 6px 12px; border-radius: 4px; }
QMenu::item:selected { background-color: #dbe7ff; color: #23262e; }
QMenu::separator { height: 1px; background: #e2e5ea; margin: 4px 6px; }
QToolTip { background-color: #ffffff; color: #23262e; border: 1px solid #ccd0da; padding: 5px 8px; }
QStatusBar { background: #eceef2; border-top: 1px solid #dde0e7; color: #6a7080; }
QStatusBar QLabel { color: #6a7080; background: transparent; }
QProgressBar { background: #ffffff; border: 1px solid #ccd0da; border-radius: 5px; text-align: center; max-height: 14px; }
QProgressBar::chunk { background: #3574f0; border-radius: 4px; }
QTabWidget::pane { border: 1px solid #dde0e7; border-radius: 6px; }
QTabBar::tab { background: transparent; color: #6a7080; padding: 8px 16px; border-bottom: 2px solid transparent; }
QTabBar::tab:selected { color: #23262e; border-bottom: 2px solid #3574f0; }
QSlider::groove:horizontal { height: 4px; background: #ccd0da; border-radius: 2px; }
QSlider::handle:horizontal { width: 14px; margin: -6px 0; border-radius: 7px; background: #3574f0; }
QScrollBar:vertical { background: transparent; width: 10px; margin: 2px; }
QScrollBar::handle:vertical { background: #c3c8d2; border-radius: 4px; min-height: 30px; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QScrollBar:horizontal { background: transparent; height: 10px; margin: 2px; }
QScrollBar::handle:horizontal { background: #c3c8d2; border-radius: 4px; min-width: 30px; }
QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal { width: 0; }
QScrollArea { border: none; background: transparent; }
"""


def apply_theme(app, theme):
    app.setStyleSheet(DARK_QSS if theme != "light" else LIGHT_QSS)


def make_app_icon():
    from PySide6.QtGui import QColor, QIcon, QPainter, QPixmap, QFont
    pm = QPixmap(64, 64)
    pm.fill(QColor(0, 0, 0, 0))
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.setBrush(QColor("#4f8cff"))
    p.setPen(QColor("#3f76dd"))
    p.drawRoundedRect(2, 2, 60, 60, 14, 14)
    p.setPen(QColor("white"))
    font = QFont()
    font.setPixelSize(34)
    font.setBold(True)
    p.setFont(font)
    p.drawText(pm.rect().adjusted(0, -2, 0, 0), 0x0084, "?")
    p.end()
    return QIcon(pm)
