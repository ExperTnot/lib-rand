import os

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QCheckBox, QComboBox, QDialog, QDialogButtonBox, QFileDialog, QHBoxLayout,
    QLabel, QLineEdit, QListWidget, QPushButton, QSlider, QSpinBox,
    QTabWidget, QVBoxLayout, QWidget,
)

from ..constants import RESCAN_INTERVAL_CHOICES, THUMB_WIDTH_CHOICES
from ..players import detect_players

HALF_LIFE_CHOICES = [0.25, 0.5, 1.0, 3.0, 6.0, 12.0, 24.0, 48.0, 72.0, 168.0]

INTERVAL_LABELS = ["Off", "Every minute", "Every 5 minutes", "Every 15 minutes", "Every hour"]


def humanize_hours(h):
    if h < 1:
        return f"{int(h * 60)} min"
    if h < 24:
        return f"{h:g} h"
    return f"{h / 24:g} days"


def parse_command(text):
    text = text.strip()
    if not text:
        return []
    parts = []
    if text.startswith('"'):
        end = text.find('"', 1)
        if end > 0:
            parts.append(text[1:end])
            rest = text[end + 1:].strip()
            parts.extend(rest.split())
            return parts
    return text.split()


class CommandDialog(QDialog):
    def __init__(self, parent=None, name="", command=""):
        super().__init__(parent)
        self.setWindowTitle("Custom player")
        self.setMinimumWidth(420)
        layout = QVBoxLayout(self)
        layout.addWidget(QLabel("Display name"))
        self.name_edit = QLineEdit(name)
        layout.addWidget(self.name_edit)
        layout.addWidget(QLabel("Command (quote the executable if it contains spaces)"))
        self.cmd_edit = QLineEdit(command)
        self.cmd_edit.setPlaceholderText('"C:\\Program Files\\VideoLAN\\VLC\\vlc.exe" --play-and-exit')
        layout.addWidget(self.cmd_edit)
        row = QHBoxLayout()
        browse = QPushButton("Browse…")
        browse.clicked.connect(self._browse)
        row.addWidget(browse)
        row.addStretch(1)
        buttons = QDialogButtonBox(QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel)
        buttons.accepted.connect(self.accept)
        buttons.rejected.connect(self.reject)
        row.addWidget(buttons)
        layout.addLayout(row)

    def _browse(self):
        start = os.path.dirname(self.cmd_edit.text().strip().strip('"')) or ""
        exe, _filter = QFileDialog.getOpenFileName(self, "Choose executable", start)
        if exe:
            existing_args = ""
            raw = self.cmd_edit.text().strip()
            if raw.startswith('"'):
                end = raw.find('"', 1)
                if end > 0 and end + 1 < len(raw):
                    existing_args = raw[end + 1:].strip()
            self.cmd_edit.setText(f'"{exe}"' + ((" " + existing_args) if existing_args else ""))

    def values(self):
        name = self.name_edit.text().strip()
        cmd = parse_command(self.cmd_edit.text())
        return name, cmd


class SettingsDialog(QDialog):
    rescan_requested = Signal()
    paths_edited = Signal()

    def __init__(self, settings, parent=None):
        super().__init__(parent)
        self.settings = settings
        self.setWindowTitle("Settings")
        self.resize(640, 520)

        root = QVBoxLayout(self)
        tabs = QTabWidget()
        root.addWidget(tabs, 1)
        buttons = QDialogButtonBox(
            QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel
        )
        buttons.accepted.connect(self.accept)
        buttons.rejected.connect(self.reject)
        root.addWidget(buttons)

        tabs.addTab(self._build_library_tab(), "Library")
        tabs.addTab(self._build_players_tab(), "Players")
        tabs.addTab(self._build_randomness_tab(), "Randomness")
        tabs.addTab(self._build_interface_tab(), "Interface")

        self._detected = detect_players()
        self._reload_detected()
        self._reload_custom()

    def _build_library_tab(self):
        page = QWidget()
        lay = QVBoxLayout(page)
        lay.addWidget(QLabel("Folders to index (scanned recursively):"))
        self.path_list = QListWidget()
        self.path_list.addItems(self.settings.get("paths") or [])
        lay.addWidget(self.path_list, 1)

        row = QHBoxLayout()
        add_btn = QPushButton("Add Folder…")
        add_btn.clicked.connect(self._add_folder)
        rm_btn = QPushButton("Remove Selected")
        rm_btn.clicked.connect(self._remove_selected)
        scan_btn = QPushButton("Rescan Now")
        scan_btn.clicked.connect(self.rescan_requested.emit)
        row.addWidget(add_btn)
        row.addWidget(rm_btn)
        row.addStretch(1)
        row.addWidget(scan_btn)
        lay.addLayout(row)

        self.startup_check = QCheckBox("Scan on startup")
        self.startup_check.setChecked(bool(self.settings.get("rescan_on_start")))
        lay.addWidget(self.startup_check)

        interval_row = QHBoxLayout()
        interval_row.addWidget(QLabel("Automatic rescan:"))
        self.interval_combo = QComboBox()
        for label in INTERVAL_LABELS:
            self.interval_combo.addItem(label)
        current = int(self.settings.get("rescan_interval_sec") or 0)
        try:
            idx = RESCAN_INTERVAL_CHOICES.index(current)
        except ValueError:
            idx = 0
        self.interval_combo.setCurrentIndex(idx)
        interval_row.addWidget(self.interval_combo, 1)
        lay.addLayout(interval_row)
        return page

    def _build_players_tab(self):
        page = QWidget()
        lay = QVBoxLayout(page)
        lay.addWidget(QLabel("Detected players:"))
        self.detected_list = QListWidget()
        lay.addWidget(self.detected_list, 2)

        lay.addWidget(QLabel("Custom players:"))
        self.custom_list = QListWidget()
        lay.addWidget(self.custom_list, 2)

        row = QHBoxLayout()
        add_b = QPushButton("Add…")
        add_b.clicked.connect(self._add_custom)
        edit_b = QPushButton("Edit…")
        edit_b.clicked.connect(self._edit_custom)
        rm_b = QPushButton("Remove")
        rm_b.clicked.connect(self._remove_custom)
        detect_b = QPushButton("Re-detect")
        detect_b.clicked.connect(self._redetect)
        for b in (add_b, edit_b, rm_b):
            row.addWidget(b)
        row.addStretch(1)
        row.addWidget(detect_b)
        lay.addLayout(row)
        return page

    def _build_randomness_tab(self):
        page = QWidget()
        lay = QVBoxLayout(page)
        info = QLabel(
            "Karmic dice: media you have seen recently is less likely to be rolled again."
        )
        info.setWordWrap(True)
        lay.addWidget(info)

        mode_row = QHBoxLayout()
        mode_row.addWidget(QLabel("Strategy:"))
        self.mode_combo = QComboBox()
        self.mode_combo.addItem("Pool window (recommended)", "pool")
        self.mode_combo.addItem("Time-based cooldown", "time")
        current_mode = str(self.settings.get("karma_mode") or "pool")
        self.mode_combo.setCurrentIndex(0 if current_mode != "time" else 1)
        mode_row.addWidget(self.mode_combo, 1)
        lay.addLayout(mode_row)

        from PySide6.QtWidgets import QStackedWidget
        self.mode_stack = QStackedWidget()

        pool_page = QWidget()
        pool_lay = QVBoxLayout(pool_page)
        pool_lay.setContentsMargins(0, 4, 0, 0)
        pool_lay.addWidget(QLabel(
            "The most recently picked items get almost 0% chance; the chance ramps\n"
            "back up to 100% at the edge of this window. Items outside it are fully\n"
            "back in the generic pool."
        ))
        win_row = QHBoxLayout()
        win_row.addWidget(QLabel("Remember last"))
        self.pool_spin = QSpinBox()
        self.pool_spin.setRange(1, 100000)
        self.pool_spin.setValue(int(self.settings.get("pool_window_value") or 20))
        win_row.addWidget(self.pool_spin)
        self.pool_unit_combo = QComboBox()
        self.pool_unit_combo.addItem("% of library", "percent")
        self.pool_unit_combo.addItem("picks", "count")
        unit = str(self.settings.get("pool_window_unit") or "percent")
        self.pool_unit_combo.setCurrentIndex(0 if unit != "count" else 1)
        win_row.addWidget(self.pool_unit_combo, 1)
        pool_lay.addLayout(win_row)
        self.mode_stack.addWidget(pool_page)

        time_page = QWidget()
        time_lay = QVBoxLayout(time_page)
        time_lay.setContentsMargins(0, 4, 0, 0)
        time_lay.addWidget(QLabel(
            "An item regains roughly half of its normal chance after this time:"
        ))
        self.hl_slider = QSlider()
        self.hl_slider.setRange(0, len(HALF_LIFE_CHOICES) - 1)
        self.hl_slider.setOrientation(Qt.Orientation.Horizontal)
        try:
            cur = float(self.settings.get("half_life_hours") or 6.0)
            idx = min(range(len(HALF_LIFE_CHOICES)), key=lambda i: abs(HALF_LIFE_CHOICES[i] - cur))
        except (TypeError, ValueError):
            idx = HALF_LIFE_CHOICES.index(6.0)
        self.hl_slider.setValue(idx)
        self.hl_label = QLabel()
        self._update_hl_label()
        self.hl_slider.valueChanged.connect(self._update_hl_label)
        time_lay.addWidget(self.hl_slider)
        time_lay.addWidget(self.hl_label)
        self.mode_stack.addWidget(time_page)

        self.mode_stack.setCurrentIndex(self.mode_combo.currentIndex())
        self.mode_combo.currentIndexChanged.connect(self.mode_stack.setCurrentIndex)
        lay.addWidget(self.mode_stack)
        lay.addStretch(1)
        return page

    def _build_interface_tab(self):
        page = QWidget()
        lay = QVBoxLayout(page)

        theme_row = QHBoxLayout()
        theme_row.addWidget(QLabel("Theme:"))
        self.theme_combo = QComboBox()
        self.theme_combo.addItem("Dark", "dark")
        self.theme_combo.addItem("Light", "light")
        self.theme_combo.setCurrentIndex(0 if self.settings.get("theme") != "light" else 1)
        theme_row.addWidget(self.theme_combo, 1)
        lay.addLayout(theme_row)

        lay.addWidget(QLabel("Grid layout memory:"))
        self.layout_memory_combo = QComboBox()
        self.layout_memory_combo.addItem(
            "Sticky — layout changes also apply to the page you are viewing", "sticky"
        )
        self.layout_memory_combo.addItem(
            "Per-page — pages keep the layout they were created with", "creation"
        )
        self.layout_memory_combo.setCurrentIndex(
            0 if (self.settings.get("layout_memory") or "sticky") != "creation" else 1
        )
        self.layout_memory_combo.setToolTip(
            "Sticky: switching layouts re-saves them on the current batch, even after restart.\n"
            "Per-page: each batch keeps its original layout; layout changes only affect new rolls."
        )
        lay.addWidget(self.layout_memory_combo)

        width_row = QHBoxLayout()
        width_row.addWidget(QLabel("Thumbnail quality:"))
        self.width_combo = QComboBox()
        for w in THUMB_WIDTH_CHOICES:
            self.width_combo.addItem(f"{w} px", w)
        cw = int(self.settings.get("thumb_width") or 512)
        pos = self.width_combo.findData(cw)
        self.width_combo.setCurrentIndex(pos if pos >= 0 else self.width_combo.count() - 1)
        width_row.addWidget(self.width_combo, 1)
        lay.addLayout(width_row)

        self.native_check = QCheckBox(
            "Generate video thumbnails without ffmpeg using built-in decoder (slower)"
        )
        self.native_check.setChecked(bool(self.settings.get("native_video_thumbs")))
        lay.addWidget(self.native_check)

        lay.addWidget(QLabel("ffmpeg executable (optional, recommended for fast thumbnails):"))
        ffmpeg_row = QHBoxLayout()
        self.ffmpeg_edit = QLineEdit(self.settings.get("ffmpeg_path") or "")
        ffmpeg_row.addWidget(self.ffmpeg_edit, 1)
        fb = QPushButton("Browse…")
        fb.clicked.connect(lambda: self._pick_tool(self.ffmpeg_edit))
        ffmpeg_row.addWidget(fb)
        lay.addLayout(ffmpeg_row)

        lay.addWidget(QLabel("ffprobe executable (used to pick a good seek position):"))
        ffprobe_row = QHBoxLayout()
        self.ffprobe_edit = QLineEdit(self.settings.get("ffprobe_path") or "")
        ffprobe_row.addWidget(self.ffprobe_edit, 1)
        fpb = QPushButton("Browse…")
        fpb.clicked.connect(lambda: self._pick_tool(self.ffprobe_edit))
        ffprobe_row.addWidget(fpb)
        lay.addLayout(ffprobe_row)

        lay.addStretch(1)
        return page

    def _pick_tool(self, line_edit):
        exe, _ = QFileDialog.getOpenFileName(self, "Choose executable", "")
        if exe:
            line_edit.setText(exe)

    def _update_hl_label(self, *_):
        h = HALF_LIFE_CHOICES[self.hl_slider.value()]
        self.hl_label.setText(f"≈ {humanize_hours(h)}")

    def _add_folder(self):
        start = (self.path_list.item(0).text() if self.path_list.count() else "")
        folder = QFileDialog.getExistingDirectory(self, "Add media folder", start)
        if folder:
            folder = os.path.normpath(folder)
            if not self._list_contains(self.path_list, folder):
                self.path_list.addItem(folder)

    @staticmethod
    def _list_contains(listw, text):
        return any(listw.item(i).text() == text for i in range(listw.count()))

    def _remove_selected(self):
        for item in self.path_list.selectedItems():
            self.path_list.takeItem(self.path_list.row(item))

    def _reload_detected(self):
        self.detected_list.clear()
        for p in self._detected:
            self.detected_list.addItem(f"{p.name}  —  {' '.join(p.cmd)}")

    def _reload_custom(self):
        self.custom_list.clear()
        for entry in self.settings.get("custom_players") or []:
            cmd = " ".join(entry.get("cmd", []))
            self.custom_list.addItem(f"{entry.get('name', '')}  ⇒  {cmd}")

    def _custom_entries_from_ui(self):
        entries = []
        for entry in self.settings.get("custom_players") or []:
            entries.append(dict(entry))
        return entries

    def _add_custom(self):
        dlg = CommandDialog(self)
        if dlg.exec() == QDialog.DialogCode.Accepted:
            name, cmd = dlg.values()
            if name and cmd:
                customs = self.settings.get("custom_players") or []
                customs.append({"name": name, "cmd": list(cmd)})
                self.settings.set("custom_players", customs)
                self._reload_custom()

    def _edit_custom(self):
        row = self.custom_list.currentRow()
        customs = self.settings.get("custom_players") or []
        if row < 0 or row >= len(customs):
            return
        entry = customs[row]
        dlg = CommandDialog(self, entry.get("name", ""), " ".join(entry.get("cmd", [])))
        if dlg.exec() == QDialog.DialogCode.Accepted:
            name, cmd = dlg.values()
            if name and cmd:
                entry["name"] = name
                entry["cmd"] = list(cmd)
                self.settings.set("custom_players", customs)
                self._reload_custom()

    def _remove_custom(self):
        row = self.custom_list.currentRow()
        customs = self.settings.get("custom_players") or []
        if row < 0 or row >= len(customs):
            return
        customs.pop(row)
        self.settings.set("custom_players", customs)
        self._reload_custom()

    def _redetect(self):
        self._detected = detect_players()
        self._reload_detected()

    def apply(self):
        old_paths = set(self.settings.get("paths") or [])
        new_paths = [self.path_list.item(i).text() for i in range(self.path_list.count())]
        self.settings.set("paths", new_paths)
        self.settings.set("rescan_on_start", self.startup_check.isChecked())
        self.settings.set("rescan_interval_sec", RESCAN_INTERVAL_CHOICES[self.interval_combo.currentIndex()])
        self.settings.set("karma_mode", self.mode_combo.currentData())
        self.settings.set("pool_window_value", int(self.pool_spin.value()))
        self.settings.set("pool_window_unit", str(self.pool_unit_combo.currentData()))
        self.settings.set("half_life_hours", HALF_LIFE_CHOICES[self.hl_slider.value()])
        self.settings.set("theme", self.theme_combo.currentData())
        self.settings.set("layout_memory", str(self.layout_memory_combo.currentData()))
        self.settings.set("thumb_width", int(self.width_combo.currentData()))
        self.settings.set("native_video_thumbs", self.native_check.isChecked())
        self.settings.set("ffmpeg_path", self.ffmpeg_edit.text().strip())
        self.settings.set("ffprobe_path", self.ffprobe_edit.text().strip())
        self.paths_edited.emit()
        return set(new_paths) != old_paths
