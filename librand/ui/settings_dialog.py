import logging
import os
import re
import shutil
from pathlib import Path

from PySide6.QtCore import QSize, Qt, QTimer, Signal
from PySide6.QtGui import QPainter
from PySide6.QtWidgets import (
    QAbstractItemView,
    QButtonGroup,
    QCheckBox,
    QComboBox,
    QDialog,
    QFileDialog,
    QFormLayout,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QMessageBox,
    QPushButton,
    QRadioButton,
    QSlider,
    QSpinBox,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from .. import icons, theme
from ..constants import RESCAN_INTERVALS, THUMB_QUALITY
from ..players import detect_players, merge_custom_players
from ..settings import cache_dir
from ..thumbs import resolve_tool

logger = logging.getLogger(__name__)

HALF_LIFE_CHOICES = [0.25, 0.5, 1.0, 3.0, 6.0, 12.0, 24.0, 48.0, 72.0, 168.0]
PAGES = ["library", "players", "randomness", "appearance", "thumbnails"]
HOURS_PER_DAY = 24
BYTES_PER_KB = 1024
_ARG_RE = re.compile(r'"[^"]*"|\S+')


def humanize_hours(h):
    if h < 1:
        return f"{int(h * 60)} min"
    if h < HOURS_PER_DAY:
        return f"{h:g} h"
    return f"{h / HOURS_PER_DAY:g} days"


def human_size(n):
    size = float(n)
    for unit in ("B", "KB", "MB", "GB"):
        if size < BYTES_PER_KB or unit == "GB":
            return f"{size:.0f} {unit}" if unit == "B" else f"{size:.1f} {unit}"
        size /= BYTES_PER_KB


def split_args(text):
    return [tok[1:-1] if len(tok) > 1 and tok[0] == '"' and tok[-1] == '"' else tok
            for tok in _ARG_RE.findall(text)]


def join_args(args):
    return " ".join(f'"{a}"' if (" " in a or not a) else a for a in args)


def _label(text, name=None, wrap=False):
    lab = QLabel(text)
    if name:
        lab.setObjectName(name)
    if wrap:
        lab.setWordWrap(True)
    return lab


def _program_exists(program):
    return bool(program) and (Path(program).is_file() or shutil.which(program) is not None)


class ElidedLabel(QLabel):
    """Single-line label that ellipsizes in the middle instead of clipping."""

    def paintEvent(self, _event):
        p = QPainter(self)
        p.setPen(self.palette().color(self.foregroundRole()))
        text = self.fontMetrics().elidedText(self.text(), Qt.TextElideMode.ElideMiddle,
                                             self.width())
        p.drawText(self.rect(), int(Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft),
                   text)


class StatusLine(QWidget):
    """Icon + wrapped text line used for ok/warning feedback."""

    def __init__(self):
        super().__init__()
        lay = QHBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(6)
        self._icon = QLabel()
        self._icon.setFixedSize(14, 14)
        self._text = _label("", "HelpText", wrap=True)
        lay.addWidget(self._icon, 0, Qt.AlignmentFlag.AlignTop)
        lay.addWidget(self._text, 1)

    def set_status(self, ok, text):
        role = "success" if ok else "warning"
        self._icon.setPixmap(icons.pixmap("check" if ok else "warning", role, 14,
                                          self.devicePixelRatioF()))
        self._text.setText(text)


class CommandDialog(QDialog):
    def __init__(self, parent=None, name="", cmd=None):
        super().__init__(parent)
        self.setWindowTitle("Custom player")
        self.setMinimumWidth(480)
        cmd = list(cmd or [])

        root = QVBoxLayout(self)
        root.setContentsMargins(16, 16, 16, 16)
        root.setSpacing(12)

        form = QFormLayout()
        form.setHorizontalSpacing(12)
        form.setVerticalSpacing(8)
        form.setFieldGrowthPolicy(QFormLayout.FieldGrowthPolicy.ExpandingFieldsGrow)
        self.name_edit = QLineEdit(name)
        self.name_edit.setPlaceholderText("e.g. VLC (fullscreen)")
        form.addRow("Name", self.name_edit)

        prog_row = QHBoxLayout()
        prog_row.setSpacing(8)
        self.program_edit = QLineEdit(cmd[0] if cmd else "")
        self.program_edit.setPlaceholderText("C:\\Program Files\\VideoLAN\\VLC\\vlc.exe")
        browse = QPushButton("Browse…")
        browse.clicked.connect(self._browse)
        prog_row.addWidget(self.program_edit, 1)
        prog_row.addWidget(browse)
        form.addRow("Program", prog_row)

        self.args_edit = QLineEdit(join_args(cmd[1:]))
        self.args_edit.setPlaceholderText("Optional, e.g. --fullscreen --play-and-exit")
        form.addRow("Arguments", self.args_edit)
        root.addLayout(form)

        self.warn_label = StatusLine()
        self.warn_label.setVisible(False)
        root.addWidget(self.warn_label)
        root.addWidget(_label(
            "The media file path is appended after the arguments.", "HelpText", wrap=True))

        buttons = QHBoxLayout()
        buttons.setSpacing(8)
        buttons.addStretch(1)
        cancel = QPushButton("Cancel")
        cancel.clicked.connect(self.reject)
        self.save_btn = QPushButton("Save")
        self.save_btn.setObjectName("PrimaryButton")
        self.save_btn.setDefault(True)
        self.save_btn.clicked.connect(self.accept)
        buttons.addWidget(cancel)
        buttons.addWidget(self.save_btn)
        root.addLayout(buttons)

        for edit in (self.name_edit, self.program_edit):
            edit.textChanged.connect(self._validate)
        self._validate()

    def _browse(self):
        current = self.program_edit.text().strip()
        start = str(Path(current).parent) if current else ""
        exe, _filter = QFileDialog.getOpenFileName(self, "Choose program", start)
        if exe:
            self.program_edit.setText(os.path.normpath(exe))

    def _validate(self, *_):
        program = self.program_edit.text().strip().strip('"')
        ok = bool(self.name_edit.text().strip() and program)
        self.save_btn.setEnabled(ok)
        if program and not _program_exists(program):
            self.warn_label.set_status(False, "This program was not found. "
                                       "The player may fail to start.")
            self.warn_label.setVisible(True)
        else:
            self.warn_label.setVisible(False)

    def values(self):
        name = self.name_edit.text().strip()
        program = self.program_edit.text().strip().strip('"')
        if not program:
            return name, []
        return name, [program, *split_args(self.args_edit.text())]


class SettingsDialog(QDialog):
    rescan_requested = Signal()

    def __init__(self, settings, parent=None, page=None, library_count=None):
        super().__init__(parent)
        self.settings = settings
        self._library_count = library_count
        logger.info("Settings dialog opened")
        self.accepted.connect(lambda: logger.info("Settings dialog accepted"))
        self.rejected.connect(lambda: logger.info("Settings dialog cancelled"))
        self.setWindowTitle("Settings")
        self.resize(780, 560)
        self.setMinimumSize(640, 480)

        self._detected = detect_players()
        self._custom = [
            {"name": str(e.get("name", "")), "cmd": [str(c) for c in e.get("cmd", [])]}
            for e in (settings.get("custom_players") or [])
        ]
        self._default_name = str(settings.get("default_player") or "")

        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)

        body = QHBoxLayout()
        body.setContentsMargins(12, 12, 0, 0)
        body.setSpacing(0)
        self.nav = QListWidget()
        self.nav.setObjectName("SettingsNav")
        self.nav.setFixedWidth(170)
        self.nav.setIconSize(QSize(18, 18))
        self.nav.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.nav.setSpacing(2)
        self.stack = QStackedWidget()
        body.addWidget(self.nav)
        body.addWidget(self.stack, 1)
        root.addLayout(body, 1)

        self._nav_icons = []
        for label, icon_name, builder in (
            ("Library", "folder", self._build_library_page),
            ("Players", "play", self._build_players_page),
            ("Randomness", "dice", self._build_randomness_page),
            ("Appearance", "sliders", self._build_appearance_page),
            ("Thumbnails", "image", self._build_thumbnails_page),
        ):
            self.nav.addItem(QListWidgetItem(label))
            self._nav_icons.append(icon_name)
            self.stack.addWidget(self._wrap_page(builder()))
        self._refresh_nav_icons()
        theme.notifier.changed.connect(self._on_theme_changed)
        self.nav.currentRowChanged.connect(self.stack.setCurrentIndex)
        self.nav.setCurrentRow(PAGES.index(page) if page in PAGES else 0)

        root.addWidget(self._build_footer())

        self._reload_players()
        self._update_default_combo()
        self._update_folder_state()
        self._update_tool_status()

    def _build_footer(self):
        footer = QFrame()
        footer.setObjectName("BottomBar")
        flay = QHBoxLayout(footer)
        flay.setContentsMargins(16, 10, 16, 10)
        flay.setSpacing(8)
        flay.addStretch(1)
        cancel = QPushButton("Cancel")
        cancel.clicked.connect(self.reject)
        save = QPushButton("Save")
        save.setObjectName("PrimaryButton")
        save.setDefault(True)
        save.clicked.connect(self.accept)
        flay.addWidget(cancel)
        flay.addWidget(save)
        return footer

    # ---- helpers -------------------------------------------------------
    def _refresh_nav_icons(self):
        for i, name in enumerate(self._nav_icons):
            self.nav.item(i).setIcon(icons.icon(name, "muted", 18))

    def _on_theme_changed(self):
        self._refresh_nav_icons()
        self._update_tool_status()

    def _wrap_page(self, page):
        wrapper = QWidget()
        lay = QVBoxLayout(wrapper)
        lay.setContentsMargins(24, 4, 24, 16)
        lay.addWidget(page)
        return wrapper

    def _new_page(self, title, help_text):
        page = QWidget()
        lay = QVBoxLayout(page)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(8)
        lay.addWidget(_label(title, "PageTitle"))
        lay.addWidget(_label(help_text, "HelpText", wrap=True))
        lay.addSpacing(8)
        return page, lay

    def _section(self, lay, title, top=12):
        if top:
            lay.addSpacing(top)
        lay.addWidget(_label(title, "SectionTitle"))

    # ---- library -------------------------------------------------------
    def _build_library_page(self):
        page, lay = self._new_page(
            "Library", "Folders are scanned recursively for audio and video files.")
        self._section(lay, "Folders", top=0)

        self.path_list = QListWidget()
        self.path_list.setSelectionMode(QAbstractItemView.SelectionMode.ExtendedSelection)
        self.path_list.addItems(self.settings.get("paths") or [])
        self.path_list.itemSelectionChanged.connect(self._update_folder_state)
        self.path_list.keyPressEvent = self._path_key
        self.empty_hint = _label("No folders yet. Add a folder to build your library.",
                                 "HelpText", wrap=True)
        self.empty_hint.setAlignment(Qt.AlignmentFlag.AlignCenter)
        hint_lay = QVBoxLayout(self.path_list)
        hint_lay.addWidget(self.empty_hint)
        hint_lay.setContentsMargins(16, 16, 16, 16)
        self.empty_hint.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        lay.addWidget(self.path_list, 1)

        row = QHBoxLayout()
        row.setSpacing(8)
        self.add_btn = QPushButton("Add folder…")
        self.add_btn.clicked.connect(self._add_folder)
        self.remove_btn = QPushButton("Remove")
        self.remove_btn.clicked.connect(self._remove_selected)
        self.count_label = _label("", "MutedLabel")
        row.addWidget(self.add_btn)
        row.addWidget(self.remove_btn)
        row.addStretch(1)
        row.addWidget(self.count_label)
        lay.addLayout(row)

        self._section(lay, "Scanning")
        self.startup_check = QCheckBox("Scan when lib·rand starts")
        self.startup_check.setChecked(bool(self.settings.get("rescan_on_start")))
        lay.addWidget(self.startup_check)

        interval_row = QHBoxLayout()
        interval_row.setSpacing(8)
        interval_row.addWidget(QLabel("Rescan automatically"))
        self.interval_combo = QComboBox()
        for label, seconds in RESCAN_INTERVALS:
            self.interval_combo.addItem(label, seconds)
        current = int(self.settings.get("rescan_interval_sec") or 0)
        self.interval_combo.setCurrentIndex(max(self.interval_combo.findData(current), 0))
        interval_row.addWidget(self.interval_combo)
        interval_row.addStretch(1)
        scan_btn = QPushButton("Rescan now")
        scan_btn.setToolTip("Rescan the folders that are currently saved")
        scan_btn.clicked.connect(self.rescan_requested.emit)
        interval_row.addWidget(scan_btn)
        lay.addLayout(interval_row)
        return page

    def _path_key(self, event):
        if event.key() == Qt.Key.Key_Delete:
            self._remove_selected()
        else:
            QListWidget.keyPressEvent(self.path_list, event)

    def _update_folder_state(self):
        self.remove_btn.setEnabled(bool(self.path_list.selectedItems()))
        self.empty_hint.setVisible(self.path_list.count() == 0)
        if self._library_count is None:
            self.count_label.setText("")
        else:
            self.count_label.setText(f"{self._library_count:,} items indexed")

    def _add_folder(self):
        logger.debug("Settings: add folder clicked")
        start = (self.path_list.item(0).text() if self.path_list.count() else "")
        folder = QFileDialog.getExistingDirectory(self, "Add media folder", start)
        if folder:
            folder = os.path.normpath(folder)
            if not self._list_contains(self.path_list, folder):
                self.path_list.addItem(folder)
                logger.info("Settings: folder added %s", folder)
            self._update_folder_state()

    @staticmethod
    def _list_contains(listw, text):
        return any(listw.item(i).text() == text for i in range(listw.count()))

    def _remove_selected(self):
        logger.debug("Settings: remove %d folder(s)", len(self.path_list.selectedItems()))
        for item in self.path_list.selectedItems():
            self.path_list.takeItem(self.path_list.row(item))
        self._update_folder_state()

    # ---- players -------------------------------------------------------
    def _build_players_page(self):
        page, lay = self._new_page(
            "Players", "Choose which player opens your media. Custom players are added by you.")
        self._section(lay, "Double-click opens with", top=0)
        self.default_combo = QComboBox()
        self.default_combo.setMinimumWidth(240)
        self.default_combo.activated.connect(self._on_default_activated)
        combo_row = QHBoxLayout()
        combo_row.addWidget(self.default_combo)
        combo_row.addStretch(1)
        lay.addLayout(combo_row)

        self._section(lay, "Players")
        self.player_list = QListWidget()
        self.player_list.setSelectionMode(QAbstractItemView.SelectionMode.SingleSelection)
        self.player_list.currentRowChanged.connect(self._update_player_buttons)
        self.player_list.itemDoubleClicked.connect(lambda _i: self._edit_custom())
        lay.addWidget(self.player_list, 1)

        row = QHBoxLayout()
        row.setSpacing(8)
        self.add_player_btn = QPushButton("Add…")
        self.add_player_btn.clicked.connect(self._add_custom)
        self.edit_player_btn = QPushButton("Edit…")
        self.edit_player_btn.clicked.connect(self._edit_custom)
        self.remove_player_btn = QPushButton("Remove")
        self.remove_player_btn.clicked.connect(self._remove_custom)
        redetect = QPushButton("Re-detect")
        redetect.clicked.connect(self._redetect)
        for b in (self.add_player_btn, self.edit_player_btn, self.remove_player_btn):
            row.addWidget(b)
        row.addStretch(1)
        row.addWidget(redetect)
        lay.addLayout(row)
        return page

    def _player_row(self, name, path, detected):
        w = QWidget()
        w.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        w.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        h = QHBoxLayout(w)
        h.setContentsMargins(8, 0, 8, 0)
        h.setSpacing(8)
        title = QLabel(name)
        title.setMinimumWidth(96)
        path_lab = ElidedLabel(path)
        path_lab.setObjectName("MutedLabel")
        path_lab.setTextInteractionFlags(Qt.TextInteractionFlag.NoTextInteraction)
        path_lab.setMinimumWidth(40)
        path_lab.setToolTip(path)
        h.addWidget(title)
        h.addWidget(path_lab, 1)
        if detected:
            h.addWidget(_label("Detected", "Badge"))
        return w

    def _reload_players(self, select_row=None):
        self.player_list.blockSignals(True)
        self.player_list.clear()
        for p in self._detected:
            self._add_player_item(p.name, p.cmd[0], True)
        for entry in self._custom:
            cmd = entry["cmd"]
            self._add_player_item(entry["name"], join_args(cmd), False)
        self.player_list.blockSignals(False)
        if select_row is not None and 0 <= select_row < self.player_list.count():
            self.player_list.setCurrentRow(select_row)
        self._update_player_buttons()

    def _add_player_item(self, name, path, detected):
        item = QListWidgetItem()
        item.setSizeHint(QSize(0, 36))
        self.player_list.addItem(item)
        self.player_list.setItemWidget(item, self._player_row(name, path, detected))

    def _custom_index(self):
        row = self.player_list.currentRow() - len(self._detected)
        return row if 0 <= row < len(self._custom) else -1

    def _update_player_buttons(self, *_):
        custom = self._custom_index() >= 0
        self.edit_player_btn.setEnabled(custom)
        self.remove_player_btn.setEnabled(custom)

    def _all_players(self):
        return merge_custom_players(self._detected, self._custom)

    def _update_default_combo(self):
        self.default_combo.clear()
        self.default_combo.addItem("System default", "")
        for p in self._all_players():
            self.default_combo.addItem(p.name, p.name)
        idx = self.default_combo.findData(self._default_name)
        self.default_combo.setCurrentIndex(idx if idx >= 0 else 0)

    def _on_default_activated(self, index):
        self._default_name = str(self.default_combo.itemData(index) or "")

    def _add_custom(self):
        dlg = CommandDialog(self)
        if dlg.exec() == QDialog.DialogCode.Accepted:
            name, cmd = dlg.values()
            if name and cmd:
                self._custom.append({"name": name, "cmd": list(cmd)})
                self._reload_players(len(self._detected) + len(self._custom) - 1)
                self._update_default_combo()

    def _edit_custom(self):
        idx = self._custom_index()
        if idx < 0:
            return
        entry = self._custom[idx]
        dlg = CommandDialog(self, entry["name"], entry["cmd"])
        if dlg.exec() == QDialog.DialogCode.Accepted:
            name, cmd = dlg.values()
            if name and cmd:
                if self._default_name == entry["name"]:
                    self._default_name = name
                entry["name"] = name
                entry["cmd"] = list(cmd)
                self._reload_players(len(self._detected) + idx)
                self._update_default_combo()

    def _remove_custom(self):
        idx = self._custom_index()
        if idx < 0:
            return
        self._custom.pop(idx)
        self._reload_players()
        self._update_default_combo()

    def _redetect(self):
        logger.info("Settings: re-detect players clicked")
        self._detected = detect_players()
        self._reload_players()
        self._update_default_combo()

    # ---- randomness ----------------------------------------------------
    def _option(self, lay, group, text, desc):
        radio = QRadioButton(text)
        font = radio.font()
        font.setBold(True)
        radio.setFont(font)
        group.addButton(radio)
        lay.addWidget(radio)
        d = _label(desc, "HelpText", wrap=True)
        d.setContentsMargins(26, 0, 0, 0)
        lay.addWidget(d)
        return radio

    def _indented(self, lay):
        w = QWidget()
        h = QHBoxLayout(w)
        h.setContentsMargins(26, 4, 0, 0)
        h.setSpacing(8)
        lay.addWidget(w)
        return w, h

    def _build_randomness_page(self):
        page, lay = self._new_page(
            "Randomness",
            "Karmic dice: media you have seen recently is less likely to be rolled again.")
        group = QButtonGroup(page)

        self.pool_radio = self._option(
            lay, group, "Pool window (recommended)",
            "The most recently rolled items get almost no chance. Their chance ramps back up "
            "to 100% at the edge of the window; items outside it are fully back in the pool.")
        self.pool_box, h = self._indented(lay)
        h.addWidget(QLabel("Remember the last"))
        self.pool_spin = QSpinBox()
        self.pool_spin.setRange(1, 100000)
        self.pool_spin.setValue(int(self.settings.get("pool_window_value") or 20))
        self.pool_spin.setFixedWidth(88)
        h.addWidget(self.pool_spin)
        self.pool_unit_combo = QComboBox()
        self.pool_unit_combo.addItem("% of library", "percent")
        self.pool_unit_combo.addItem("rolls", "count")
        unit = str(self.settings.get("pool_window_unit") or "percent")
        self.pool_unit_combo.setCurrentIndex(0 if unit != "count" else 1)
        h.addWidget(self.pool_unit_combo)
        h.addStretch(1)

        lay.addSpacing(16)
        self.time_radio = self._option(
            lay, group, "Time-based cooldown",
            "Each item's chance recovers smoothly over time after it is rolled.")
        self.time_box, h2 = self._indented(lay)
        self.hl_slider = QSlider(Qt.Orientation.Horizontal)
        self.hl_slider.setRange(0, len(HALF_LIFE_CHOICES) - 1)
        self.hl_slider.setMinimumWidth(180)
        self.hl_slider.setMaximumWidth(360)
        try:
            cur = float(self.settings.get("half_life_hours") or 6.0)
            idx = min(range(len(HALF_LIFE_CHOICES)), key=lambda i: abs(HALF_LIFE_CHOICES[i] - cur))
        except (TypeError, ValueError):
            idx = HALF_LIFE_CHOICES.index(6.0)
        self.hl_slider.setValue(idx)
        self.hl_label = QLabel()
        col = QVBoxLayout()
        col.setSpacing(4)
        col.addWidget(self.hl_slider, 0, Qt.AlignmentFlag.AlignLeft)
        h2.addLayout(col, 1)
        self._update_hl_label()
        col.addWidget(self.hl_label)
        self.hl_slider.valueChanged.connect(self._update_hl_label)

        mode = str(self.settings.get("karma_mode") or "pool")
        (self.time_radio if mode == "time" else self.pool_radio).setChecked(True)
        self.pool_radio.toggled.connect(self._update_mode_state)
        self._update_mode_state()
        lay.addStretch(1)
        return page

    def _update_mode_state(self, *_):
        pool = self.pool_radio.isChecked()
        self.pool_box.setEnabled(pool)
        self.time_box.setEnabled(not pool)

    def _update_hl_label(self, *_):
        h = HALF_LIFE_CHOICES[self.hl_slider.value()]
        self.hl_label.setText(f"Items regain half their chance after ≈ {humanize_hours(h)}")

    # ---- appearance ----------------------------------------------------
    def _build_appearance_page(self):
        page, lay = self._new_page("Appearance", "Theme, layouts and card details.")
        self._section(lay, "Theme", top=0)
        self.theme_radios = {}
        tgroup = QButtonGroup(page)
        current = str(self.settings.get("theme") or "system")
        for key, label in (("system", "System"), ("dark", "Dark"), ("light", "Light")):
            r = QRadioButton(label)
            tgroup.addButton(r)
            lay.addWidget(r)
            self.theme_radios[key] = r
        self.theme_radios.get(current, self.theme_radios["system"]).setChecked(True)
        lay.addWidget(_label("System follows the Windows light or dark setting.", "HelpText",
                             wrap=True))

        self._section(lay, "Layout per roll", top=16)
        lgroup = QButtonGroup(page)
        self.sticky_radio = self._option(
            lay, lgroup, "Sticky",
            "Changing the layout also updates the roll you're viewing.")
        lay.addSpacing(4)
        self.fixed_radio = self._option(
            lay, lgroup, "Fixed",
            "Each roll keeps the layout it was created with; changes apply to new rolls.")
        if (self.settings.get("layout_memory") or "sticky") == "creation":
            self.fixed_radio.setChecked(True)
        else:
            self.sticky_radio.setChecked(True)

        self._section(lay, "Cards", top=16)
        form = QFormLayout()
        form.setHorizontalSpacing(16)
        form.setLabelAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter)
        self.details_combo = QComboBox()
        for label, key in (("Show on hover", "hover"), ("Always show", "always"),
                           ("Hide", "never")):
            self.details_combo.addItem(label, key)
        pos = self.details_combo.findData(str(self.settings.get("card_details") or "hover"))
        self.details_combo.setCurrentIndex(max(0, pos))
        self.details_combo.setMinimumWidth(200)
        drow = QHBoxLayout()
        drow.addWidget(self.details_combo)
        drow.addStretch(1)
        form.addRow("File type and size", drow)
        lay.addLayout(form)
        lay.addStretch(1)
        return page

    # ---- thumbnails ----------------------------------------------------
    def _build_thumbnails_page(self):
        page, lay = self._new_page(
            "Thumbnails", "Thumbnails are cached on disk and generated as you browse.")
        form = QFormLayout()
        form.setHorizontalSpacing(16)
        form.setVerticalSpacing(8)
        form.setLabelAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter)
        self.width_combo = QComboBox()
        for label, w in THUMB_QUALITY:
            self.width_combo.addItem(f"{label} ({w} px)", w)
        cw = int(self.settings.get("thumb_width") or 512)
        pos = self.width_combo.findData(cw)
        if pos < 0:
            self.width_combo.addItem(f"Custom ({cw} px)", cw)
            pos = self.width_combo.count() - 1
        self.width_combo.setCurrentIndex(pos)
        self.width_combo.setMinimumWidth(200)
        qrow = QHBoxLayout()
        qrow.addWidget(self.width_combo)
        qrow.addStretch(1)
        form.addRow("Quality", qrow)
        lay.addLayout(form)
        lay.addWidget(_label("Higher quality looks sharper in large layouts but uses more disk "
                             "space and takes longer to generate. Changing it creates new "
                             "thumbnails.", "HelpText", wrap=True))

        self._section(lay, "Video tools")
        self.ffmpeg_edit, self.ffmpeg_status = self._tool_row(
            lay, "ffmpeg", self.settings.get("ffmpeg_path"),
            "Generates video thumbnails quickly.")
        lay.addSpacing(4)
        self.ffprobe_edit, self.ffprobe_status = self._tool_row(
            lay, "ffprobe", self.settings.get("ffprobe_path"),
            "Picks a good moment of each video to show.")
        lay.addSpacing(4)
        self.native_check = QCheckBox("Use built-in decoder when ffmpeg is unavailable")
        self.native_check.setChecked(bool(self.settings.get("native_video_thumbs")))
        lay.addWidget(self.native_check)

        self._section(lay, "Cache")
        crow = QHBoxLayout()
        crow.setSpacing(12)
        self.clear_btn = QPushButton("Clear thumbnail cache")
        self.clear_btn.clicked.connect(self._clear_cache)
        self.cache_label = _label("", "MutedLabel")
        crow.addWidget(self.clear_btn)
        crow.addWidget(self.cache_label, 1)
        lay.addLayout(crow)
        lay.addStretch(1)
        QTimer.singleShot(0, self._update_cache_info)
        return page

    def _tool_row(self, lay, name, value, help_text):
        lay.addWidget(QLabel(name))
        row = QHBoxLayout()
        row.setSpacing(8)
        edit = QLineEdit(value or "")
        edit.setPlaceholderText("Auto-detect")
        edit.setToolTip(help_text)
        browse = QPushButton("Browse…")
        browse.clicked.connect(lambda: self._pick_tool(edit))
        row.addWidget(edit, 1)
        row.addWidget(browse)
        lay.addLayout(row)
        status = StatusLine()
        lay.addWidget(status)
        edit.textChanged.connect(self._update_tool_status)
        return edit, status

    def _pick_tool(self, line_edit):
        exe, _ = QFileDialog.getOpenFileName(self, "Choose executable", "")
        if exe:
            line_edit.setText(os.path.normpath(exe))

    def _update_tool_status(self, *_):
        if not hasattr(self, "ffprobe_status"):
            return
        for edit, status, name, missing in (
            (self.ffmpeg_edit, self.ffmpeg_status, "ffmpeg",
             "Not found. Video thumbnails use the slower built-in decoder."),
            (self.ffprobe_edit, self.ffprobe_status, "ffprobe",
             "Not found. Video thumbnails use a fixed position."),
        ):
            found = resolve_tool(edit.text().strip(), name)
            status.set_status(bool(found), f"Using {found}" if found else missing)

    def _thumbs_dir(self):
        return Path(cache_dir()) / "thumbs"

    def _update_cache_info(self):
        total = count = 0
        try:
            with os.scandir(self._thumbs_dir()) as it:
                for entry in it:
                    if entry.name.lower().endswith(".jpg") and entry.is_file():
                        count += 1
                        total += entry.stat().st_size
        except OSError:
            pass
        self.cache_label.setText(
            f"{count:,} thumbnails, {human_size(total)}" if count else "Cache is empty")
        self.clear_btn.setEnabled(count > 0)

    def _clear_cache(self):
        box = QMessageBox(self)
        box.setIcon(QMessageBox.Icon.Question)
        box.setWindowTitle("Clear thumbnail cache")
        box.setText("Delete all cached thumbnails?")
        box.setInformativeText("They are regenerated as you browse, which can be slow for videos.")
        clear = box.addButton("Clear cache", QMessageBox.ButtonRole.DestructiveRole)
        cancel = box.addButton("Cancel", QMessageBox.ButtonRole.RejectRole)
        box.setDefaultButton(cancel)
        box.exec()
        if box.clickedButton() is not clear:
            return
        freed = removed = 0
        try:
            with os.scandir(self._thumbs_dir()) as it:
                for entry in it:
                    if entry.name.lower().endswith(".jpg") and entry.is_file():
                        try:
                            size = entry.stat().st_size
                            Path(entry.path).unlink()
                            freed += size
                            removed += 1
                        except OSError:
                            logger.warning("Could not remove %s", entry.path)
        except OSError:
            pass
        logger.info("Thumbnail cache cleared: %d files, %d bytes", removed, freed)
        self._update_cache_info()
        self.cache_label.setText(f"Freed {human_size(freed)} ({removed:,} thumbnails)")

    # ---- apply ---------------------------------------------------------
    def apply(self):
        """Push all dialog state into settings. Returns True if indexed paths changed."""
        old_paths = set(self.settings.get("paths") or [])
        new_paths = [self.path_list.item(i).text() for i in range(self.path_list.count())]
        logger.debug("Applying settings dialog state (%d folders)", len(new_paths))
        theme_key = next((k for k, r in self.theme_radios.items() if r.isChecked()), "system")
        self.settings.set_many({
            "paths": new_paths,
            "rescan_on_start": self.startup_check.isChecked(),
            "rescan_interval_sec": int(self.interval_combo.currentData()),
            "karma_mode": "pool" if self.pool_radio.isChecked() else "time",
            "pool_window_value": int(self.pool_spin.value()),
            "pool_window_unit": str(self.pool_unit_combo.currentData()),
            "half_life_hours": HALF_LIFE_CHOICES[self.hl_slider.value()],
            "theme": theme_key,
            "card_details": str(self.details_combo.currentData()),
            "layout_memory": "creation" if self.fixed_radio.isChecked() else "sticky",
            "thumb_width": int(self.width_combo.currentData()),
            "native_video_thumbs": self.native_check.isChecked(),
            "ffmpeg_path": self.ffmpeg_edit.text().strip(),
            "ffprobe_path": self.ffprobe_edit.text().strip(),
            "custom_players": [{"name": e["name"], "cmd": list(e["cmd"])} for e in self._custom],
            "default_player": self._default_name,
        })
        return set(new_paths) != old_paths
