import math
import os
import time

from PySide6.QtCore import QByteArray, QMimeData, Qt, QTimer, QUrl
from PySide6.QtGui import QAction, QDesktopServices, QKeySequence, QShortcut
from PySide6.QtWidgets import (
    QApplication, QCheckBox, QComboBox, QHBoxLayout, QLabel, QLineEdit,
    QMainWindow, QMenu, QMessageBox, QProgressBar, QPushButton, QVBoxLayout,
    QWidget,
)

from ..constants import GRID_PRESETS
from ..database import Library
from ..history import HistoryModel
from ..karma import KarmicSampler
from ..players import detect_players, launch, merge_custom_players, reveal_in_file_manager
from ..scanner import ScanWorker
from ..search import matches_query, parse_query
from ..settings import Settings, data_dir
from ..thumbs import ThumbManager, resolve_tool
from ..theme import info_icon as make_info_icon
from ..theme import status_icon as make_status_icon
from .batch_info_dialog import BatchInfoDialog
from .grid_view import GridView
from .settings_dialog import SettingsDialog


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("lib·rand")
        self.resize(1180, 760)
        self.setMinimumSize(560, 380)

        self.settings = Settings()
        self.library = Library(os.path.join(data_dir(), "library.db"))
        self.history = HistoryModel(os.path.join(data_dir(), "history.json"))
        self.thumbs = ThumbManager(self.settings, self)

        self.scan_worker = None
        self._players_cache = None
        self.batch_idx = -1
        self.chunk_idx = 0
        self._current_info = None

        self._build_menus()
        top_bar = self._build_top_bar()
        bottom_bar = self._build_bottom_bar()

        self.grid = GridView(self.thumbs, self)
        self.grid.card_menu_requested.connect(self._show_card_menu)
        self.grid.card_activated.connect(self._open_default)
        self.grid.card_picked.connect(self._mark_card)

        central = QWidget()
        v = QVBoxLayout(central)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(0)
        v.addWidget(top_bar)
        v.addWidget(self.grid, 1)
        v.addWidget(bottom_bar)
        self.setCentralWidget(central)

        self.scan_progress = QProgressBar()
        self.scan_progress.setRange(0, 0)
        self.scan_progress.setFixedWidth(140)
        self.scan_progress.setVisible(False)
        self.scan_label = QLabel("")
        self.codec_label = QLabel()
        self.statusBar().addPermanentWidget(self.codec_label)
        self.statusBar().addPermanentWidget(self.scan_progress)
        self.statusBar().addPermanentWidget(self.scan_label)
        self._refresh_codec_indicator()

        self._debounce = QTimer(self)
        self._debounce.setSingleShot(True)
        self._debounce.setInterval(250)
        self._debounce.timeout.connect(self.update_pool_label)

        self._rescan_timer = QTimer(self)
        self._rescan_timer.timeout.connect(self.start_scan)
        self._setup_rescan_timer()

        self._install_shortcuts()
        self._restore_geometry()

        self.batch_idx = self.history.count() - 1
        self.render_current()
        self.update_pool_label()

        self.settings.changed.connect(self._on_setting_changed)
        if self.settings.get("rescan_on_start") and self.settings.get("paths"):
            QTimer.singleShot(150, self.start_scan)

    # ----------------------------------------------------------------- UI

    def _build_menus(self):
        file_m = self.menuBar().addMenu("&File")

        act_settings = QAction("&Settings…", self)
        act_settings.setShortcut(QKeySequence("Ctrl+,"))
        act_settings.triggered.connect(self.open_settings)
        file_m.addAction(act_settings)

        act_data = QAction("Open &data folder", self)
        act_data.setToolTip("Opens the folder holding settings.json, library.db and history.json")
        act_data.triggered.connect(self._open_data_folder)
        file_m.addAction(act_data)

        act_scan = QAction("Rescan &Library", self)
        act_scan.setShortcut(QKeySequence("F5"))
        act_scan.triggered.connect(self.start_scan)
        file_m.addAction(act_scan)

        act_clear = QAction("Clear &Results", self)
        act_clear.triggered.connect(self.clear_results)
        file_m.addAction(act_clear)

        act_reset_karma = QAction("Reset &karmic dice", self)
        act_reset_karma.setToolTip("Forget all past rolls — every item returns to full pool weight")
        act_reset_karma.triggered.connect(self.reset_karma)
        file_m.addAction(act_reset_karma)

        file_m.addSeparator()
        act_quit = QAction("&Quit", self)
        act_quit.setShortcut(QKeySequence("Ctrl+Q"))
        act_quit.triggered.connect(self.close)
        file_m.addAction(act_quit)

        help_m = self.menuBar().addMenu("&Help")
        act_about = QAction("&About", self)
        act_about.triggered.connect(self._about)
        help_m.addAction(act_about)

    def _build_top_bar(self):
        bar = QWidget()
        lay = QHBoxLayout(bar)
        lay.setContentsMargins(10, 8, 10, 4)
        lay.setSpacing(8)

        self.search = QLineEdit()
        self.search.setPlaceholderText("Filter media…   space = AND,  | = OR   (Ctrl+F)")
        self.search.setToolTip(
            "All terms in a group must match (AND).\n"
            "Separate groups with | to match ANY group (OR).\n"
            "Example:  summer 2023 | winter"
        )
        self.search.setClearButtonEnabled(True)
        self.search.textChanged.connect(lambda _: self._debounce.start())
        lay.addWidget(self.search, 3)

        self.case_check = QCheckBox("Ignore case")
        self.case_check.setChecked(bool(self.settings.get("ignore_case")))
        self.case_check.toggled.connect(lambda _: self.update_pool_label())
        lay.addWidget(self.case_check)

        self.audio_check = QCheckBox("Audio")
        self.audio_check.setChecked(bool(self.settings.get("filter_audio", True)))
        self.audio_check.toggled.connect(lambda _: self.update_pool_label())
        lay.addWidget(self.audio_check)

        self.video_check = QCheckBox("Video")
        self.video_check.setChecked(bool(self.settings.get("filter_video", True)))
        self.video_check.toggled.connect(lambda _: self.update_pool_label())
        lay.addWidget(self.video_check)

        reset_btn = QPushButton("Reset")
        reset_btn.setToolTip("Clear the search field and all filters")
        reset_btn.clicked.connect(self.reset_filters)
        lay.addWidget(reset_btn)

        lay.addStretch(1)

        lay.addWidget(QLabel("Layout"))
        self.grid_combo = QComboBox()
        for r, c in GRID_PRESETS:
            self.grid_combo.addItem(f"{r * c}  ({r}\u00d7{c})", (r, c))
        self.grid_combo.setCurrentIndex(GRID_PRESETS.index(self._stored_preset()))
        self.grid_combo.currentIndexChanged.connect(self._on_grid_changed)
        lay.addWidget(self.grid_combo)

        self.rand_btn = QPushButton("Randomize")
        self.rand_btn.setObjectName("PrimaryButton")
        self.rand_btn.clicked.connect(self.randomize)
        lay.addWidget(self.rand_btn)
        return bar

    def _build_bottom_bar(self):
        bar = QWidget()
        lay = QHBoxLayout(bar)
        lay.setContentsMargins(12, 4, 12, 8)
        lay.setSpacing(8)

        self.prev_btn = QPushButton("\u25c0 Prev")
        self.prev_btn.clicked.connect(self.prev_batch)
        lay.addWidget(self.prev_btn)

        self.batch_label = QLabel("")
        self.batch_label.setStyleSheet("color: #9a9daa;")
        lay.addWidget(self.batch_label, 0, Qt.AlignmentFlag.AlignCenter)

        self.info_btn = QPushButton()
        self.info_btn.setFlat(True)
        self.info_btn.setIcon(make_info_icon())
        self.info_btn.setFixedSize(22, 22)
        self.info_btn.setToolTip("Show how this batch was generated")
        self.info_btn.setStyleSheet("border: none; padding: 0;")
        self.info_btn.clicked.connect(self._show_batch_info)
        self.info_btn.setVisible(False)
        lay.addWidget(self.info_btn)

        self.next_btn = QPushButton("Next \u25b6")
        self.next_btn.clicked.connect(self.next_batch)
        lay.addWidget(self.next_btn)

        lay.addStretch(2)

        self.chunk_prev = QPushButton("\u25c0")
        self.chunk_prev.setFixedWidth(36)
        self.chunk_prev.setToolTip("Previous view within this batch")
        self.chunk_prev.clicked.connect(lambda: self._shift_chunk(-1))
        self.chunk_prev.setVisible(False)
        lay.addWidget(self.chunk_prev)

        self.view_label = QLabel("")
        self.view_label.setStyleSheet("color: #9a9daa;")
        self.view_label.setVisible(False)
        lay.addWidget(self.view_label, 0, Qt.AlignmentFlag.AlignCenter)

        self.chunk_next = QPushButton("\u25b6")
        self.chunk_next.setFixedWidth(36)
        self.chunk_next.setToolTip("Next view within this batch")
        self.chunk_next.clicked.connect(lambda: self._shift_chunk(1))
        self.chunk_next.setVisible(False)
        lay.addWidget(self.chunk_next)

        lay.addStretch(2)

        self.pool_label = QLabel("")
        self.pool_label.setStyleSheet("color: #9a9daa;")
        lay.addWidget(self.pool_label, 1, Qt.AlignmentFlag.AlignRight)
        return bar

    def _install_shortcuts(self):
        QShortcut(QKeySequence("Ctrl+F"), self, activated=self._focus_search)
        QShortcut(QKeySequence("Ctrl+R"), self, activated=self.randomize)
        QShortcut(QKeySequence("F5"), self, activated=self.start_scan)
        QShortcut(QKeySequence("Alt+Left"), self, activated=self.prev_batch)
        QShortcut(QKeySequence("Alt+Right"), self, activated=self.next_batch)
        QShortcut(QKeySequence("Esc"), self, activated=self._escape)

    # ------------------------------------------------------------ filters

    def _stored_preset(self):
        """The user-selected layout preset, validated against the known list."""
        try:
            preset = (int(self.settings.get("grid_rows")), int(self.settings.get("grid_cols")))
        except (TypeError, ValueError):
            preset = None
        return preset if preset in GRID_PRESETS else GRID_PRESETS[3]

    def _active_kinds(self):
        kinds = []
        if self.audio_check.isChecked():
            kinds.append("audio")
        if self.video_check.isChecked():
            kinds.append("video")
        return kinds

    def _search_terms(self):
        return parse_query(self.search.text())

    def _filtered_pool(self):
        items = self.library.pool(self._active_kinds())
        groups = self._search_terms()
        if groups:
            ignore_case = self.case_check.isChecked()
            items = [it for it in items if matches_query(it.title, it.path, groups, ignore_case)]
        return items

    # ---------------------------------------------------------- randomize

    def _make_sampler(self):
        mode = self.settings.get("karma_mode") or "pool"
        sampler = KarmicSampler(
            mode=mode,
            half_life_hours=max(0.05, float(self.settings.get("half_life_hours") or 6.0)),
            pool_window=self._pool_window_size(),
        )
        if sampler.mode == "pool":
            sampler.set_recent_ranks(self.library.recent_pick_ranks(sampler.pool_window))
        return sampler

    def _pool_window_size(self):
        value = int(self.settings.get("pool_window_value") or 20)
        unit = self.settings.get("pool_window_unit") or "percent"
        if unit == "percent":
            total = max(1, self.library.total_count())
            value = int(round(total * min(100, max(1, value)) / 100))
        return max(1, value)

    def randomize(self):
        if not self._active_kinds():
            self.statusBar().showMessage("Select at least one of Audio / Video.", 4000)
            return
        pool = self._filtered_pool()
        if not pool:
            self.statusBar().showMessage(
                "No media matches the current filters." if self.library.total_count()
                else "Library is empty — add folders under File ▸ Settings.",
                5000,
            )
            return
        rows, cols = self._stored_preset()
        capacity = rows * cols
        sampler = self._make_sampler()
        now = time.time()
        picks = sampler.sample(pool, capacity, now)
        if not picks:
            return
        self.library.record_picks([p.id for p in picks], now)
        if sampler.mode == "pool":
            unit = str(self.settings.get("pool_window_unit") or "percent")
            raw_value = int(self.settings.get("pool_window_value") or 20)
            unit_txt = "% of library" if unit == "percent" else "picks"
            randomness_desc = (
                f"Pool window — last {raw_value} {unit_txt} "
                f"(\u2248{sampler.pool_window} items)"
            )
        else:
            hl = float(self.settings.get("half_life_hours") or 6.0)
            randomness_desc = f"Time cooldown — half-life {hl:g} h"
        info = {
            "query": self.search.text(),
            "ignore_case": self.case_check.isChecked(),
            "audio": self.audio_check.isChecked(),
            "video": self.video_check.isChecked(),
            "randomness": randomness_desc,
            "layout": f"{rows}\u00d7{cols}",
            "rolled": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(now)),
            "pool_size": len(pool),
        }
        self.batch_idx = self.history.append([p.path for p in picks], rows, cols, info)
        self.chunk_idx = 0
        self.render_current()
        mode_txt = "pool window" if sampler.mode == "pool" else "time decay"
        self.statusBar().showMessage(f"Rolled {len(picks)} item(s) ({mode_txt}).", 3000)

    # --------------------------------------------------------- navigation

    def _apply_batch_layout(self, batch):
        rows, cols = batch["rows"], batch["cols"]
        if (rows, cols) == self.grid.layout_size():
            return
        self.settings.set("grid_rows", rows)
        self.settings.set("grid_cols", cols)
        self.grid.set_layout(rows, cols)
        self.grid_combo.blockSignals(True)
        self.grid_combo.setCurrentIndex(GRID_PRESETS.index((rows, cols)))
        self.grid_combo.blockSignals(False)

    def render_current(self):
        batches = self.history.batches()
        n = len(batches)
        if n == 0:
            self.grid.show_items([])
            self.grid.set_empty_message(self._empty_message())
            self.batch_label.setText("")
            self.info_btn.setVisible(False)
            self._current_info = None
            self._set_nav_enabled(False, False, False)
            return

        self.batch_idx = min(max(0, self.batch_idx), n - 1)
        batch = batches[self.batch_idx]
        self._apply_batch_layout(batch)
        self._current_info = batch.get("info")
        rolled = (self._current_info or {}).get("rolled")
        tip = "How this batch was generated — click for details"
        if rolled:
            tip += f"\nRolled {rolled}"
        self.info_btn.setToolTip(tip)
        self.info_btn.setVisible(True)

        paths = batch["paths"]
        items = self.library.items_for_paths(paths)

        cap = self.grid.capacity()
        chunks = max(1, math.ceil(len(items) / cap)) if cap else 1
        self.chunk_idx = min(max(0, self.chunk_idx), chunks - 1)
        view = items[self.chunk_idx * cap:(self.chunk_idx + 1) * cap]

        self.grid.show_items(view)
        if view:
            self.grid.set_empty_message("")

        self.batch_label.setText(f"Batch {self.batch_idx + 1}/{n}")
        multi_chunk = chunks > 1
        if multi_chunk:
            self.view_label.setText(
                f"view {self.chunk_idx + 1}/{chunks}"
            )

        has_prev = self.batch_idx > 0
        has_next = self.batch_idx < n - 1
        self._set_nav_enabled(has_prev, has_next, multi_chunk)

    def _show_batch_info(self):
        info = getattr(self, "_current_info", None)
        dlg = BatchInfoDialog(info, self)
        dlg.apply_requested.connect(self._apply_batch_info)
        dlg.exec()

    def _apply_batch_info(self, values):
        self.search.setText(str(values.get("query") or ""))
        self.case_check.setChecked(bool(values.get("ignore_case", True)))
        self.audio_check.setChecked(bool(values.get("audio", True)))
        self.video_check.setChecked(bool(values.get("video", True)))
        self.statusBar().showMessage(
            "Applied the search term and filters from that batch to the toolbar.", 4000
        )

    def _set_nav_enabled(self, prev_on, next_on, chunk_on):
        self.prev_btn.setEnabled(prev_on)
        self.next_btn.setEnabled(next_on)
        self.chunk_prev.setVisible(chunk_on)
        self.chunk_next.setVisible(chunk_on)
        self.view_label.setVisible(chunk_on)

    def prev_batch(self):
        if self.batch_idx > 0:
            self.batch_idx -= 1
            self.chunk_idx = 0
            self.render_current()

    def next_batch(self):
        if self.batch_idx < self.history.count() - 1:
            self.batch_idx += 1
            self.chunk_idx = 0
            self.render_current()

    def _shift_chunk(self, delta):
        self.chunk_idx += delta
        self.render_current()

    def _on_grid_changed(self, index):
        data = self.grid_combo.itemData(index)
        if not data:
            return
        rows, cols = int(data[0]), int(data[1])
        mode = self.settings.get("layout_memory") or "sticky"
        if mode == "creation":
            self.settings.set("grid_rows", rows)
            self.settings.set("grid_cols", cols)
            return
        old_cap = self.grid.capacity()
        anchor_item = self.chunk_idx * old_cap
        self.settings.set("grid_rows", rows)
        self.settings.set("grid_cols", cols)
        self.grid.set_layout(rows, cols)
        if 0 <= self.batch_idx < self.history.count():
            self.history.set_batch_layout(self.batch_idx, rows, cols)
        new_cap = rows * cols
        self.chunk_idx = anchor_item // new_cap if new_cap else 0
        self.render_current()

    def reset_filters(self):
        self.search.blockSignals(True)
        self.search.clear()
        self.search.blockSignals(False)
        self.case_check.setChecked(True)
        self.audio_check.setChecked(True)
        self.video_check.setChecked(True)
        self.update_pool_label()
        self.statusBar().showMessage("Search and filters reset.", 3000)

    def clear_results(self):
        if not self.history.count():
            return
        confirm = QMessageBox.question(
            self, "Clear results",
            "Discard all randomized result pages?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
        )
        if confirm == QMessageBox.StandardButton.Yes:
            self.history.clear()
            self.batch_idx = -1
            self.chunk_idx = 0
            self.render_current()

    def reset_karma(self):
        confirm = QMessageBox.question(
            self, "Reset karmic dice",
            "Forget all past rolls?\n\nEvery item returns to full weight in the pool.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
        )
        if confirm == QMessageBox.StandardButton.Yes:
            self.library.reset_karma()
            self.statusBar().showMessage(
                "Karmic dice reset — full pool weight restored.", 4000
            )

    # -------------------------------------------------------------- pools

    def update_pool_label(self):
        total = self.library.total_count()
        kinds = self._active_kinds()
        groups = self._search_terms()
        if not groups and len(kinds) == 2:
            matched = total
        elif not groups:
            counts = self.library.kind_counts()
            matched = sum(counts.get(k, 0) for k in kinds)
        else:
            matched = len(self._filtered_pool())
        self.pool_label.setText(f"Pool: {matched:,} of {total:,}")

    # -------------------------------------------------------- context menu

    def _get_players(self):
        if self._players_cache is None:
            detected = detect_players()
            self._players_cache = merge_custom_players(detected, self.settings.get("custom_players") or [])
        return self._players_cache

    def _show_card_menu(self, item, global_pos):
        menu = QMenu(self)
        act_play = menu.addAction("Play (system default)")
        with_menu = menu.addMenu("Open with…")
        players = self._get_players()
        if players:
            for player in players:
                act = with_menu.addAction(player.name)
                cmd = player.cmd
                act.triggered.connect(lambda _, c=cmd, p=item.path: launch(c, p))
        else:
            with_menu.addAction("(none found — configure in Settings)").setEnabled(False)
        menu.addSeparator()
        act_copy_path = menu.addAction("Copy path")
        act_copy_name = menu.addAction("Copy file name")
        act_copy_file = menu.addAction("Copy file")
        act_reveal = menu.addAction("Show in folder")
        menu.addSeparator()
        act_remove = menu.addAction("Remove from library")
        act_remove.setToolTip("Removes this entry from the index; the file itself stays untouched.")

        chosen = menu.exec(global_pos)
        if chosen is None:
            return
        if chosen is act_play:
            self._open_default(item)
        elif chosen is act_copy_path:
            QApplication.clipboard().setText(item.path)
            self.statusBar().showMessage("Path copied.", 2500)
        elif chosen is act_copy_name:
            QApplication.clipboard().setText(item.title)
            self.statusBar().showMessage("File name copied.", 2500)
        elif chosen is act_copy_file:
            mime = QMimeData()
            mime.setUrls([QUrl.fromLocalFile(item.path)])
            QApplication.clipboard().setMimeData(mime)
            self.statusBar().showMessage("File copied to clipboard.", 2500)
        elif chosen is act_reveal:
            reveal_in_file_manager(item.path)
        elif chosen is act_remove:
            self.library.remove_paths([item.path])
            self.render_current()
            self.update_pool_label()
            self.statusBar().showMessage("Removed from library index.", 3000)

    def _open_default(self, item):
        QDesktopServices.openUrl(QUrl.fromLocalFile(item.path))

    def _mark_card(self, item):
        for card in self.grid.cards():
            card.set_marked(card.item is item)

    # ------------------------------------------------------------- scans

    def start_scan(self):
        if self.scan_worker is not None:
            return
        roots = [str(p) for p in (self.settings.get("paths") or [])]
        worker = ScanWorker(self.library, roots)
        worker.progressed.connect(self._on_scan_progress)
        worker.finished_scan.connect(self._on_scan_done)
        self.scan_worker = worker
        self.scan_progress.setVisible(True)
        self.scan_label.setText("Starting scan…")
        worker.start()

    def _on_scan_progress(self, text):
        self.scan_label.setText(text)

    def _on_scan_done(self, processed, changed, removed, total):
        self.scan_progress.setVisible(False)
        self.scan_worker = None
        sender = self.sender()
        if sender is not None:
            sender.deleteLater()
        self.update_pool_label()
        self.render_current()

    def _refresh_codec_indicator(self):
        ffmpeg = resolve_tool(self.settings.get("ffmpeg_path") or "", "ffmpeg")
        if ffmpeg:
            self.codec_label.setPixmap(make_status_icon(True).pixmap(14, 14))
            self.codec_label.setToolTip(f"ffmpeg found — fast video thumbnails\n{ffmpeg}")
        else:
            self.codec_label.setPixmap(make_status_icon(False).pixmap(14, 14))
            self.codec_label.setToolTip(
                "ffmpeg not found — using the slower built-in decoder for video thumbnails.\n"
                "Install ffmpeg or set its path under Settings ▸ Interface."
            )

    def _setup_rescan_timer(self):
        seconds = int(self.settings.get("rescan_interval_sec") or 0)
        if seconds > 0:
            self._rescan_timer.start(seconds * 1000)
        else:
            self._rescan_timer.stop()

    # ----------------------------------------------------------- settings

    def open_settings(self):
        dlg = SettingsDialog(self.settings, self)
        dlg.rescan_requested.connect(self.start_scan)
        if dlg.exec() == SettingsDialog.DialogCode.Accepted:
            paths_changed = dlg.apply()
            self._players_cache = None
            if paths_changed:
                self.start_scan()

    def _open_data_folder(self):
        folder = data_dir()
        try:
            os.makedirs(folder, exist_ok=True)
        except OSError as exc:
            self.statusBar().showMessage(f"Cannot create {folder}: {exc}", 6000)
            return
        QDesktopServices.openUrl(QUrl.fromLocalFile(folder))
        self.statusBar().showMessage(f"Opened {folder}", 4000)

    def _on_setting_changed(self, key):
        if key == "theme":
            app = QApplication.instance()
            if app is not None:
                from ..theme import apply_theme
                apply_theme(app, self.settings.get("theme"))
        elif key == "rescan_interval_sec":
            self._setup_rescan_timer()
        elif key == "custom_players":
            self._players_cache = None
        elif key in ("ffmpeg_path", "ffprobe_path"):
            self._refresh_codec_indicator()

    # ------------------------------------------------------------ helpers

    def _empty_message(self):
        if not self.settings.get("paths"):
            return "Welcome to lib·rand\n\nAdd media folders under File ▸ Settings,\nthen hit Randomize."
        if self.scan_worker is not None:
            return "Indexing your library…"
        if self.library.total_count() == 0:
            return "Nothing indexed yet.\nCheck your folders and rescan (F5)."
        return "Press Randomize to roll."

    def _focus_search(self):
        self.search.setFocus()
        self.search.selectAll()

    def _escape(self):
        if self.search.text():
            self.search.clear()
        else:
            self.setFocus()

    def _about(self):
        QMessageBox.about(
            self, "About lib·rand",
            "<b>lib·rand</b><br>Random media roulette for your local library.<br><br>"
            "Index folders, filter, roll the karmic dice, and play in your favorite player."
        )

    # ----------------------------------------------------------- geometry

    def _restore_geometry(self):
        raw = self.settings.get("win_geometry")
        if raw:
            geo = QByteArray.fromBase64(str(raw).encode("ascii"))
            self.restoreGeometry(geo)

    def closeEvent(self, event):
        self.settings.set("win_geometry", bytes(self.saveGeometry().toBase64()).decode("ascii"))
        if self.scan_worker is not None:
            self.scan_worker.stop()
            self.scan_worker.wait(2000)
        self.thumbs.shutdown()
        super().closeEvent(event)
