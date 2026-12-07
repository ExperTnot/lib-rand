import logging
from pathlib import Path

from PySide6.QtCore import QSize, Qt, QUrl
from PySide6.QtGui import QDesktopServices, QFont
from PySide6.QtWidgets import (
    QAbstractItemView,
    QDialog,
    QGridLayout,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QToolButton,
    QVBoxLayout,
    QWidget,
)

from .. import __version__, icons, theme
from ..logging_setup import log_dir
from ..settings import data_dir
from ..theme import make_app_icon
from .settings_dialog import ElidedLabel

logger = logging.getLogger(__name__)

SHORTCUTS = [
    ("Ctrl+O", "Add folder"),
    ("Ctrl+,", "Settings"),
    ("Ctrl+Q", "Quit"),
    ("F5", "Rescan library"),
    ("Ctrl+R", "Randomize (in the feed: shuffle)"),
    ("Alt+Left", "Previous roll"),
    ("Alt+Right", "Next roll"),
    ("PgUp", "Previous page (in the feed: scroll)"),
    ("PgDn", "Next page (in the feed: scroll)"),
    ("Ctrl+I", "Roll details"),
    ("Ctrl+F", "Focus search"),
    ("Esc", "Clear search, filters, then selection"),
    ("F1", "Keyboard shortcuts"),
    ("Arrow keys", "Move selection"),
    ("Enter", "Play selected item"),
    ("Ctrl+C", "Copy path of selected item"),
    ("Menu / Shift+F10", "Open context menu"),
    ("Double-click", "Play"),
    ("Drag", "Drop an item into a player"),
]


def _open_folder(path):
    path = str(path)
    Path(path).mkdir(parents=True, exist_ok=True)
    QDesktopServices.openUrl(QUrl.fromLocalFile(path))


class AboutDialog(QDialog):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setWindowTitle("About lib·rand")
        self.setMinimumWidth(540)
        root = QVBoxLayout(self)
        root.setContentsMargins(24, 24, 24, 16)
        root.setSpacing(8)

        head = QHBoxLayout()
        head.setSpacing(16)
        icon_label = QLabel()
        icon_label.setFixedSize(64, 64)
        app_icon = make_app_icon()
        icon_label.setPixmap(app_icon.pixmap(QSize(64, 64)))
        head.addWidget(icon_label, 0, Qt.AlignmentFlag.AlignTop)
        text = QVBoxLayout()
        text.setSpacing(4)
        title = QLabel("lib·rand")
        title.setObjectName("PageTitle")
        version = QLabel(f"Version {__version__}")
        version.setObjectName("MutedLabel")
        tagline = QLabel("Roll the dice on your media library.")
        tagline.setWordWrap(True)
        text.addWidget(title)
        text.addWidget(version)
        text.addSpacing(4)
        text.addWidget(tagline)
        head.addLayout(text, 1)
        root.addLayout(head)
        root.addSpacing(16)

        root.addLayout(self._build_paths())
        root.addSpacing(16)
        row = QHBoxLayout()
        row.addStretch(1)
        close = QPushButton("Close")
        close.setObjectName("PrimaryButton")
        close.setDefault(True)
        close.clicked.connect(self.accept)
        row.addWidget(close)
        root.addLayout(row)

    def _build_paths(self):
        grid = QGridLayout()
        grid.setHorizontalSpacing(12)
        grid.setVerticalSpacing(8)
        grid.setColumnStretch(1, 1)
        self._buttons = []
        for row, (label, path) in enumerate((("Data folder", data_dir()),
                                             ("Log folder", log_dir()))):
            key = QLabel(label)
            key.setObjectName("MutedLabel")
            val = ElidedLabel(str(path))
            val.setToolTip(str(path))
            btn = QToolButton()
            btn.setObjectName("IconButton")
            btn.setToolTip(f"Open {label.lower()}")
            btn.setIcon(icons.icon("external", "muted", 16))
            btn.clicked.connect(lambda _=False, p=path: _open_folder(p))
            self._buttons.append(btn)
            grid.addWidget(key, row, 0, Qt.AlignmentFlag.AlignTop)
            grid.addWidget(val, row, 1)
            grid.addWidget(btn, row, 2, Qt.AlignmentFlag.AlignTop)
        return grid
        theme.notifier.changed.connect(self._refresh_icons)

    def _refresh_icons(self):
        for btn in self._buttons:
            btn.setIcon(icons.icon("external", "muted", 16))


class ShortcutsDialog(QDialog):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Keyboard shortcuts")
        self.resize(520, 600)
        self.setMinimumSize(380, 320)
        root = QVBoxLayout(self)
        root.setContentsMargins(24, 24, 24, 16)
        root.setSpacing(8)
        title = QLabel("Keyboard shortcuts")
        title.setObjectName("PageTitle")
        root.addWidget(title)
        root.addSpacing(8)

        table = QTableWidget(len(SHORTCUTS), 2)
        table.horizontalHeader().setVisible(False)
        table.verticalHeader().setVisible(False)
        table.setShowGrid(False)
        table.setEditTriggers(QAbstractItemView.EditTrigger.NoEditTriggers)
        table.setSelectionMode(QAbstractItemView.SelectionMode.NoSelection)
        table.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        table.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        table.horizontalHeader().setSectionResizeMode(0, QHeaderView.ResizeMode.ResizeToContents)
        table.horizontalHeader().setSectionResizeMode(1, QHeaderView.ResizeMode.Stretch)
        table.verticalHeader().setDefaultSectionSize(34)
        key_font = self.font()
        key_font.setWeight(QFont.Weight.DemiBold)
        for i, (keys, action) in enumerate(SHORTCUTS):
            cell = QWidget()
            lay = QHBoxLayout(cell)
            lay.setContentsMargins(8, 0, 12, 0)
            lay.setSpacing(4)
            for part in keys.split(" / "):
                badge = QLabel(part)
                badge.setObjectName("Badge")
                badge.setFont(key_font)
                lay.addWidget(badge)
            lay.addStretch(1)
            cell.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
            table.setCellWidget(i, 0, cell)
            table.setItem(i, 1, QTableWidgetItem(action))
        root.addWidget(table, 1)

        row = QHBoxLayout()
        row.addStretch(1)
        close = QPushButton("Close")
        close.setObjectName("PrimaryButton")
        close.setDefault(True)
        close.clicked.connect(self.accept)
        row.addWidget(close)
        root.addSpacing(8)
        root.addLayout(row)
