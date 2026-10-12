import logging
import math
import os
import time

from PySide6.QtCore import QByteArray, QSize, Qt, QTimer, QUrl
from PySide6.QtGui import QAction, QActionGroup, QDesktopServices, QKeySequence
from PySide6.QtWidgets import (
    QApplication,
    QFileDialog,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMenu,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QSizePolicy,
    QToolButton,
    QVBoxLayout,
    QWidget,
)

from .. import icons, theme
from ..constants import DEFAULTS, GRID_PRESETS
from ..database import Library
from ..history import HistoryModel
from ..karma import KarmicSampler
from ..logging_setup import log_dir
from ..players import detect_players, launch, merge_custom_players, reveal_in_file_manager
from ..scanner import ScanWorker
from ..search import matches_query, parse_query
from ..settings import Settings, data_dir
from ..theme import apply_theme
from ..thumbs import ThumbManager, resolve_tool
from ..winshell import copy_file_to_clipboard
from .about_dialog import AboutDialog, ShortcutsDialog
from .batch_info_dialog import BatchInfoDialog
from .elided_label import ElidedLabel
from .grid_view import GridView
from .media_card import file_mime_data
from .settings_dialog import SettingsDialog

logger = logging.getLogger(__name__)

NARROW_CHIPS = 860
NARROW_COUNT = 720
NARROW_LAYOUT = 640
TIMES = "\u00d7"
KINDS = ("video", "audio")
THEME_CHOICES = [("system", "System"), ("dark", "Dark"), ("light", "Light")]


def _preset_text(rows, cols):
    return f"{rows}{TIMES}{cols}"


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        logger.info("Creating main window")
        self.setWindowTitle("lib·rand")
        self.resize(1180, 760)
        self.setMinimumSize(560, 380)

        self.settings = Settings()
        self.library = Library(os.path.join(data_dir(), "library.db"))
        self.history = HistoryModel(os.path.join(data_dir(), "history.json"))
        self.thumbs = ThumbManager(self.settings, self)

        self.scan_worker = None
        self._pool_cache = {}
        self._players_cache = None
        self.batch_idx = -1
        self.chunk_idx = 0
        self._current_info = None
        self._chunk_count = 1
        self._empty_kind = None

        self._build_menus()
        top_bar = self._build_top_bar()
        self._bottom_bar = self._build_bottom_bar()

        self.grid = GridView(self.thumbs, self)
        self.grid.card_menu_requested.connect(self._show_card_menu)
        self.grid.card_activated.connect(self._open_default)
        self.grid.copy_requested.connect(self._copy_path)
        self.grid.empty_action.connect(self._on_empty_action)
        self.grid.set_card_details(self.settings.get("card_details"))
        self.grid.set_layout(*self._stored_preset())

        central = QWidget()
        v = QVBoxLayout(central)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(0)
        v.addWidget(top_bar)
        v.addWidget(self.grid, 1)
        v.addWidget(self._bottom_bar)
        self.setCentralWidget(central)

        self._build_status_bar()

        self._setup_timers()
        self._restore_geometry()
        self._sync_layout_actions()
        self._refresh_icons()
        theme.notifier.changed.connect(self._refresh_icons)

        self.batch_idx = self.history.count() - 1
        self.render_current()
        self.update_pool_label()

        self.settings.changed.connect(self._on_setting_changed)
        logger.info(
            "Main window ready: %d history batches, library %d items",
            self.history.count(), self.library.total_count(),
        )
        if self.settings.get("rescan_on_start") and self.settings.get("paths"):
            QTimer.singleShot(150, self.start_scan)

    # ----------------------------------------------------------------- UI

    def _setup_timers(self):
        self._debounce = QTimer(self)
        self._debounce.setSingleShot(True)
        self._debounce.setInterval(250)
        self._debounce.timeout.connect(self.update_pool_label)

        self._rescan_timer = QTimer(self)
        self._rescan_timer.timeout.connect(self.start_scan)
        self._setup_rescan_timer()

    def _action(self, text, slot, shortcut=None, checkable=False):
        act = QAction(text, self)
        if shortcut:
            act.setShortcut(QKeySequence(shortcut))
            act.setShortcutContext(Qt.ShortcutContext.WindowShortcut)
        act.setCheckable(checkable)
        act.triggered.connect(lambda _=False, a=act: logger.info("Menu action: %s", a.text()))
        act.triggered.connect(slot)
        self.addAction(act)
        return act

    def _build_menus(self):
        bar = self.menuBar()
        self._build_file_menu(bar.addMenu("&File"))
        self._build_library_menu(bar.addMenu("&Library"))
        self._build_roll_menu(bar.addMenu("&Roll"))
        self._build_view_menu(bar.addMenu("&View"))
        self._build_help_menu(bar.addMenu("&Help"))
        self.act_escape = self._action("Escape", self._escape, "Esc")

    def _build_file_menu(self, file_m):
        self.act_add_folder = self._action("Add folder…", self.add_folder, "Ctrl+O")
        self.act_settings = self._action("&Settings…", self.open_settings, "Ctrl+,")
        self.act_data = self._action("Open &data folder", self._open_data_folder)
        self.act_data.setToolTip(
            "Opens the folder holding settings.json, library.db and history.json"
        )
        self.act_logs = self._action("Open &log folder", self._open_log_folder)
        self.act_logs.setToolTip("Opens the folder holding librand.log")
        self.act_quit = self._action("&Quit", self.close, "Ctrl+Q")
        file_m.addAction(self.act_add_folder)
        file_m.addAction(self.act_settings)
        file_m.addSeparator()
        file_m.addAction(self.act_data)
        file_m.addAction(self.act_logs)
        file_m.addSeparator()
        file_m.addAction(self.act_quit)

    def _build_library_menu(self, lib_m):
        self.act_rescan = self._action("&Rescan library", self.start_scan, "F5")
        self.act_reset_karma = self._action("Reset &karmic dice…", self.reset_karma)
        self.act_reset_karma.setToolTip(
            "Forget all past rolls: every item returns to full pool weight"
        )
        lib_m.addAction(self.act_rescan)
        lib_m.addSeparator()
        lib_m.addAction(self.act_reset_karma)

    def _build_roll_menu(self, roll_m):
        self.act_randomize = self._action("&Randomize", self.randomize, "Ctrl+R")
        self.act_prev_roll = self._action("&Previous roll", self.prev_batch, "Alt+Left")
        self.act_next_roll = self._action("&Next roll", self.next_batch, "Alt+Right")
        self.act_prev_page = self._action("Pre&vious page", lambda: self._shift_chunk(-1), "PgUp")
        self.act_next_page = self._action("Ne&xt page", lambda: self._shift_chunk(1), "PgDown")
        self.act_details = self._action("Roll &details…", self._show_batch_info, "Ctrl+I")
        self.act_clear_history = self._action("&Clear roll history…", self.clear_results)
        roll_m.addAction(self.act_randomize)
        roll_m.addSeparator()
        roll_m.addAction(self.act_prev_roll)
        roll_m.addAction(self.act_next_roll)
        roll_m.addAction(self.act_prev_page)
        roll_m.addAction(self.act_next_page)
        roll_m.addSeparator()
        roll_m.addAction(self.act_details)
        roll_m.addSeparator()
        roll_m.addAction(self.act_clear_history)

    def _build_view_menu(self, view_m):
        self._layout_group = QActionGroup(self)
        self._layout_group.setExclusive(True)
        self._layout_actions = {}
        for rows, cols in GRID_PRESETS:
            act = QAction(f"{rows} {TIMES} {cols}  ({rows * cols})", self)
            act.setCheckable(True)
            act.setActionGroup(self._layout_group)
            act.triggered.connect(
                lambda _=False, r=rows, c=cols: self._on_grid_changed(r, c)
            )
            self._layout_actions[(rows, cols)] = act
        self._layout_menu = QMenu("&Layout", self)
        self._layout_menu.addActions(list(self._layout_actions.values()))
        view_m.addMenu(self._layout_menu)

        theme_m = view_m.addMenu("&Theme")
        theme_group = QActionGroup(self)
        theme_group.setExclusive(True)
        self._theme_actions = {}
        for key, label in THEME_CHOICES:
            act = QAction(label, self)
            act.setCheckable(True)
            act.setActionGroup(theme_group)
            act.triggered.connect(lambda _=False, k=key: self._on_theme_chosen(k))
            theme_m.addAction(act)
            self._theme_actions[key] = act
        self._sync_theme_actions()
        view_m.addSeparator()
        self.act_focus_search = self._action("&Focus search", self._focus_search, "Ctrl+F")
        view_m.addAction(self.act_focus_search)

    def _build_help_menu(self, help_m):
        self.act_shortcuts = self._action("&Keyboard shortcuts", self._show_shortcuts, "F1")
        self.act_about = self._action("&About lib·rand", self._about)
        help_m.addAction(self.act_shortcuts)
        help_m.addAction(self.act_about)

    def _build_top_bar(self):
        top_bar = QWidget()
        top_bar.setObjectName("TopBar")
        top_bar.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        lay = QHBoxLayout(top_bar)
        lay.setContentsMargins(12, 8, 12, 8)
        lay.setSpacing(8)
        lay.addWidget(self._build_search_field(), 1)
        self._build_top_bar_controls(lay)
        return top_bar

    def _build_search_field(self):
        self.search = QLineEdit()
        self.search.setObjectName("SearchField")
        self.search.setPlaceholderText("Search library…")
        self.search.setMinimumWidth(140)
        self.search.setToolTip(
            "Search titles and paths (Ctrl+F)\n"
            "Space = AND, | = OR. Example: summer 2023 | winter"
        )
        self.search.setClearButtonEnabled(True)
        self._search_icon_action = self.search.addAction(
            icons.icon("search", "muted"), QLineEdit.ActionPosition.LeadingPosition
        )
        self.case_action = QAction(self)
        self.case_action.setCheckable(True)
        self.case_action.setChecked(not bool(self.settings.get("ignore_case", True)))
        self.case_action.setToolTip("Match case")
        self.case_action.toggled.connect(self._on_case_toggled)
        self.search.addAction(self.case_action, QLineEdit.ActionPosition.TrailingPosition)
        self.search.textChanged.connect(self._on_search_text)
        return self.search

    def _build_top_bar_controls(self, lay):
        self.video_chip = self._make_chip("Video", "video", "filter_video")
        self.audio_chip = self._make_chip("Audio", "audio", "filter_audio")
        self.video_chip.toggled.connect(lambda on: self._on_chip_toggled("video", on))
        self.audio_chip.toggled.connect(lambda on: self._on_chip_toggled("audio", on))
        lay.addWidget(self.video_chip)
        lay.addWidget(self.audio_chip)

        self.count_label = QLabel("")
        self.count_label.setObjectName("CountLabel")
        self.count_label.setToolTip("Library items matching the search and type filters")
        lay.addWidget(self.count_label)

        self.clear_btn = QToolButton()
        self.clear_btn.setObjectName("IconButton")
        self.clear_btn.setToolTip("Clear search and filters (Esc)")
        self.clear_btn.clicked.connect(lambda: logger.info("Button: Clear filters"))
        self.clear_btn.clicked.connect(self.reset_filters)
        self.clear_btn.setVisible(False)
        lay.addWidget(self.clear_btn)

        lay.addSpacing(4)

        self.layout_btn = QToolButton()
        self.layout_btn.setObjectName("IconButton")
        self.layout_btn.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        self.layout_btn.setPopupMode(QToolButton.ToolButtonPopupMode.InstantPopup)
        self.layout_btn.setMenu(self._layout_menu)
        self.layout_btn.setToolTip("Roll size: how many items each roll shows")
        lay.addWidget(self.layout_btn)

        self.rand_btn = QPushButton("Randomize")
        self.rand_btn.setObjectName("PrimaryButton")
        self.rand_btn.setMinimumWidth(124)
        self.rand_btn.setIconSize(QSize(16, 16))
        self.rand_btn.clicked.connect(lambda: logger.info("Button: Randomize"))
        self.rand_btn.clicked.connect(self.randomize)
        lay.addWidget(self.rand_btn)

    def _make_chip(self, text, icon_name, setting):
        chip = QToolButton()
        chip.setObjectName("Chip")
        chip.setCheckable(True)
        chip.setText(text)
        chip.setProperty("icon_name", icon_name)
        chip.setProperty("full_text", text)
        chip.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        chip.setIconSize(QSize(16, 16))
        chip.setChecked(bool(self.settings.get(setting, True)))
        chip.setToolTip(f"Include {text.lower()} files")
        chip.setCursor(Qt.CursorShape.PointingHandCursor)
        return chip

    def _build_bottom_bar(self):
        bar = QWidget()
        bar.setObjectName("BottomBar")
        bar.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        lay = QHBoxLayout(bar)
        lay.setContentsMargins(12, 6, 12, 6)
        lay.setSpacing(4)

        def icon_button(tip):
            btn = QToolButton()
            btn.setObjectName("IconButton")
            btn.setToolTip(tip)
            return btn

        self.prev_btn = icon_button("Previous roll (Alt+←)")
        self.prev_btn.clicked.connect(lambda: logger.info("Button: Prev roll"))
        self.prev_btn.clicked.connect(self.prev_batch)
        self.batch_label = QLabel("")
        self.batch_label.setObjectName("MutedLabel")
        self.next_btn = icon_button("Next roll (Alt+→)")
        self.next_btn.clicked.connect(lambda: logger.info("Button: Next roll"))
        self.next_btn.clicked.connect(self.next_batch)
        self.info_btn = icon_button("Roll details (Ctrl+I)")
        self.info_btn.clicked.connect(lambda: logger.info("Button: roll details"))
        self.info_btn.clicked.connect(self._show_batch_info)
        for w in (self.prev_btn, self.batch_label, self.next_btn):
            lay.addWidget(w)
        lay.addSpacing(4)
        lay.addWidget(self.info_btn)
        lay.addStretch(1)

        self.chunk_prev = icon_button("Previous page (PgUp)")
        self.chunk_prev.clicked.connect(lambda: self._shift_chunk(-1))
        self.view_label = QLabel("")
        self.view_label.setObjectName("MutedLabel")
        self.chunk_next = icon_button("Next page (PgDn)")
        self.chunk_next.clicked.connect(lambda: self._shift_chunk(1))
        self._page_widgets = (self.chunk_prev, self.view_label, self.chunk_next)
        for w in self._page_widgets:
            lay.addWidget(w)
        bar.setVisible(False)
        return bar

    def _build_status_bar(self):
        status = self.statusBar()
        status.setSizeGripEnabled(False)
        self.scan_progress = QProgressBar()
        self.scan_progress.setRange(0, 0)
        self.scan_progress.setTextVisible(False)
        self.scan_progress.setFixedWidth(100)
        self.scan_progress.setVisible(False)
        self.scan_label = ElidedLabel("")
        self.scan_label.setFixedWidth(220)
        self.scan_label.setVisible(False)
        self.codec_btn = QToolButton()
        self.codec_btn.setObjectName("IconButton")
        self.codec_btn.setText("Slow thumbnails")
        self.codec_btn.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        self.codec_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self.codec_btn.clicked.connect(lambda: self.open_settings("thumbnails"))
        # one always-visible container: QStatusBar does not re-layout when a permanent widget
        # is shown or hidden later, but a container whose layout collapses does resize properly
        box = QWidget()
        box.setSizePolicy(QSizePolicy.Policy.Maximum, QSizePolicy.Policy.Preferred)
        box_lay = QHBoxLayout(box)
        box_lay.setContentsMargins(0, 0, 4, 0)
        box_lay.setSpacing(8)
        box_lay.addWidget(self.codec_btn)
        box_lay.addWidget(self.scan_progress)
        box_lay.addWidget(self.scan_label)
        status.addPermanentWidget(box)
        self._refresh_codec_indicator()

    def _refresh_icons(self):
        self._search_icon_action.setIcon(icons.icon("search", "muted"))
        self._sync_case_icon()
        for chip in (self.video_chip, self.audio_chip):
            self._style_chip(chip)
        self.clear_btn.setIcon(icons.icon("close", "muted"))
        self.layout_btn.setIcon(icons.icon("grid", "text"))
        self.rand_btn.setIcon(icons.icon("dice", "onAccent"))
        self.prev_btn.setIcon(icons.icon("chevron-left", "text"))
        self.next_btn.setIcon(icons.icon("chevron-right", "text"))
        self.chunk_prev.setIcon(icons.icon("chevron-left", "text"))
        self.chunk_next.setIcon(icons.icon("chevron-right", "text"))
        self.info_btn.setIcon(icons.icon("info", "muted"))
        self.codec_btn.setIcon(icons.icon("warning", "warning", 14))
        self.act_add_folder.setIcon(icons.icon("folder-plus", "text"))
        self.act_settings.setIcon(icons.icon("settings", "text"))
        self.act_rescan.setIcon(icons.icon("refresh", "text"))
        self.act_randomize.setIcon(icons.icon("dice", "text"))
        self.act_details.setIcon(icons.icon("info", "text"))
        self.act_shortcuts.setIcon(icons.icon("keyboard", "text"))

    def _style_chip(self, chip):
        role = "accent" if chip.isChecked() else "muted"
        chip.setIcon(icons.icon(chip.property("icon_name"), role))

    def _sync_case_icon(self):
        role = "accent" if self.case_action.isChecked() else "muted"
        self.case_action.setIcon(icons.icon("case", role))

    # --------------------------------------------------------- responsive

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._apply_responsive(self.width())

    def _apply_responsive(self, width):
        icon_only = width < NARROW_CHIPS
        style = (Qt.ToolButtonStyle.ToolButtonIconOnly if icon_only
                 else Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        for chip in (self.video_chip, self.audio_chip):
            if chip.toolButtonStyle() != style:
                chip.setToolButtonStyle(style)
        self._count_fits = width >= NARROW_COUNT
        self.count_label.setVisible(self._count_fits and self.library_known())
        style = (Qt.ToolButtonStyle.ToolButtonIconOnly if width < NARROW_LAYOUT
                 else Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        if self.layout_btn.toolButtonStyle() != style:
            self.layout_btn.setToolButtonStyle(style)

    def library_known(self):
        return getattr(self, "_library_total", 0) > 0

    # ------------------------------------------------------------- events

    def _on_search_text(self, text):
        logger.debug("Search text changed: %r", text)
        self._debounce.start()
        self._update_clear_visibility()

    def _on_case_toggled(self, on):
        logger.info("Filter match_case -> %s", on)
        self._sync_case_icon()
        self.settings.set("ignore_case", not on)
        self.update_pool_label()

    def _on_chip_toggled(self, which, on):
        chip = self.video_chip if which == "video" else self.audio_chip
        other = self.audio_chip if which == "video" else self.video_chip
        if not on and not other.isChecked():
            chip.blockSignals(True)
            chip.setChecked(True)
            chip.blockSignals(False)
            self.statusBar().showMessage("At least one media type must stay selected", 3000)
            return
        logger.info("Filter %s -> %s", which, on)
        self._style_chip(chip)
        self.settings.set(f"filter_{which}", bool(on))
        self.update_pool_label()

    def _filters_dirty(self):
        return bool(
            self.search.text()
            or not self.video_chip.isChecked()
            or not self.audio_chip.isChecked()
            or self.case_action.isChecked() == bool(DEFAULTS["ignore_case"])
        )

    def _update_clear_visibility(self):
        self.clear_btn.setVisible(self._filters_dirty())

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
        if self.audio_chip.isChecked():
            kinds.append("audio")
        if self.video_chip.isChecked():
            kinds.append("video")
        return kinds

    def _ignore_case(self):
        return not self.case_action.isChecked()

    def _search_terms(self):
        return parse_query(self.search.text())

    def _invalidate_pool(self):
        self._pool_cache.clear()

    def _kind_pool(self, kinds):
        if self.scan_worker is not None:
            return self.library.pool(kinds)
        key = tuple(sorted(kinds))
        items = self._pool_cache.get(key)
        if items is None:
            items = self.library.pool(kinds)
            self._pool_cache[key] = items
        return items

    def _filtered_pool(self):
        items = self._kind_pool(self._active_kinds())
        groups = self._search_terms()
        if groups:
            ignore_case = self._ignore_case()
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
            value = round(total * min(100, max(1, value)) / 100)
        return max(1, value)

    def _randomness_description(self, sampler):
        if sampler.mode != "pool":
            hl = float(self.settings.get("half_life_hours") or 6.0)
            return f"Time cooldown — half-life {hl:g} h"
        unit = str(self.settings.get("pool_window_unit") or "percent")
        raw_value = int(self.settings.get("pool_window_value") or 20)
        unit_txt = "% of library" if unit == "percent" else "rolls"
        return f"Pool window — last {raw_value} {unit_txt} (≈{sampler.pool_window} items)"

    def randomize(self):
        logger.info("Randomize requested: query=%r kinds=%s", self.search.text(),
                    self._active_kinds())
        if not self.rand_btn.isEnabled():
            logger.info("Randomize ignored: library is empty")
            return
        if not self._active_kinds():
            logger.info("Randomize aborted: no media kind selected")
            self.statusBar().showMessage("At least one media type must stay selected", 4000)
            return
        pool = self._filtered_pool()
        if not pool:
            logger.info("Randomize aborted: empty pool (library has %d items)",
                        self.library.total_count())
            self.statusBar().showMessage(
                "No library items match the current search and filters."
                if self.library.total_count()
                else "The library is empty. Add a folder first (Ctrl+O).",
                5000,
            )
            return
        rows, cols = self._stored_preset()
        sampler = self._make_sampler()
        now = time.time()
        picks = sampler.sample(pool, rows * cols, now)
        logger.info("Randomize: pool=%d wanted=%d picks=%d mode=%s", len(pool), rows * cols,
                    len(picks), sampler.mode)
        if not picks:
            return
        self.library.record_picks([p.id for p in picks], now)
        self._invalidate_pool()
        info = {
            "query": self.search.text(),
            "ignore_case": self._ignore_case(),
            "audio": self.audio_chip.isChecked(),
            "video": self.video_chip.isChecked(),
            "randomness": self._randomness_description(sampler),
            "layout": _preset_text(rows, cols),
            "rolled": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(now)),
            "pool_size": len(pool),
        }
        self.batch_idx = self.history.append([p.path for p in picks], rows, cols, info)
        self.chunk_idx = 0
        self.render_current()
        mode_txt = "pool window" if sampler.mode == "pool" else "time decay"
        noun = "item" if len(picks) == 1 else "items"
        self.statusBar().showMessage(f"Rolled {len(picks)} {noun} ({mode_txt}).", 3000)

    # --------------------------------------------------------- navigation

    def _apply_batch_layout(self, batch):
        rows, cols = batch["rows"], batch["cols"]
        if (rows, cols) == self.grid.layout_size():
            return
        logger.debug("Roll layout %dx%d differs from grid, switching", rows, cols)
        self._set_grid_preset(rows, cols)

    def _set_grid_preset(self, rows, cols):
        self.settings.set_many({"grid_rows": int(rows), "grid_cols": int(cols)})
        self.grid.set_layout(rows, cols)
        self.grid.trim_pool()
        self._sync_layout_actions()

    def _sync_layout_actions(self):
        preset = self._stored_preset()
        grid_preset = self.grid.layout_size() if hasattr(self, "grid") else preset
        shown = grid_preset if grid_preset in self._layout_actions else preset
        act = self._layout_actions.get(shown)
        if act is not None:
            act.setChecked(True)
        self.layout_btn.setText(_preset_text(*shown))

    def render_current(self):
        started = time.perf_counter()
        batches = self.history.batches()
        n = len(batches)
        if n == 0:
            self._show_empty_state()
            self._bottom_bar.setVisible(False)
            self._current_info = None
            self._chunk_count = 1
            self._update_actions()
            return

        self.batch_idx = min(max(0, self.batch_idx), n - 1)
        batch = batches[self.batch_idx]
        self._apply_batch_layout(batch)
        self._current_info = batch.get("info")
        rolled = (self._current_info or {}).get("rolled")
        tip = "Roll details (Ctrl+I)"
        if rolled:
            tip += f"\nRolled {rolled}"
        self.info_btn.setToolTip(tip)

        paths = batch["paths"]
        items = self.library.items_for_paths(paths)

        cap = self.grid.capacity()
        chunks = max(1, math.ceil(len(items) / cap)) if cap else 1
        self.chunk_idx = min(max(0, self.chunk_idx), chunks - 1)
        self._chunk_count = chunks
        view = items[self.chunk_idx * cap:(self.chunk_idx + 1) * cap]

        if view:
            self.grid.show_items(view)
        else:
            self.grid.show_empty(
                "history", "This roll is empty",
                "None of its items are in your library any more.",
            )
            self._empty_kind = None

        logger.debug("Rendering roll %d/%d page %d/%d: %d of %d items",
                     self.batch_idx + 1, n, self.chunk_idx + 1, chunks, len(view), len(paths))
        self._bottom_bar.setVisible(True)
        self.batch_label.setText(f"Roll {self.batch_idx + 1} of {n}")
        for widget in self._page_widgets:
            widget.setVisible(chunks > 1)
        self.view_label.setText(f"Page {self.chunk_idx + 1} of {chunks}")
        self._update_actions()
        logger.debug("render_current took %.1f ms", (time.perf_counter() - started) * 1000)

    def _update_actions(self):
        n = self.history.count()
        has_prev = n > 0 and self.batch_idx > 0
        has_next = n > 0 and self.batch_idx < n - 1
        self.prev_btn.setEnabled(has_prev)
        self.next_btn.setEnabled(has_next)
        self.chunk_prev.setEnabled(self.chunk_idx > 0)
        self.chunk_next.setEnabled(self.chunk_idx < self._chunk_count - 1)
        self.act_prev_roll.setEnabled(has_prev)
        self.act_next_roll.setEnabled(has_next)
        self.act_prev_page.setEnabled(self.chunk_idx > 0)
        self.act_next_page.setEnabled(self.chunk_idx < self._chunk_count - 1)
        self.act_details.setEnabled(n > 0)
        self.info_btn.setEnabled(n > 0)
        self.act_clear_history.setEnabled(n > 0)
        total = getattr(self, "_library_total", self.library.total_count())
        can_roll = total > 0
        self.rand_btn.setEnabled(can_roll)
        self.act_randomize.setEnabled(can_roll)
        if can_roll:
            self.rand_btn.setToolTip("Roll a new set (Ctrl+R)")
        elif self.scan_worker is not None:
            self.rand_btn.setToolTip("Waiting for the library to finish indexing")
        else:
            self.rand_btn.setToolTip("The library is empty. Add a folder first (Ctrl+O)")
        scanning = self.scan_worker is not None
        self.act_rescan.setEnabled(not scanning and bool(self.settings.get("paths")))
        self.act_rescan.setText("&Rescan library" if not scanning else "Rescanning…")

    def _show_batch_info(self):
        if not self.history.count():
            return
        logger.debug("Showing roll details for roll %d", self.batch_idx)
        title = f"Roll {self.batch_idx + 1} of {self.history.count()}"
        dlg = BatchInfoDialog(self._current_info, self, title=title)
        dlg.apply_requested.connect(self._apply_batch_info)
        dlg.exec()

    def _apply_batch_info(self, values):
        logger.info("Applying roll details to the filters: %s", values)
        self.search.setText(str(values.get("query") or ""))
        self.case_action.setChecked(not bool(values.get("ignore_case", True)))
        video = bool(values.get("video", True))
        audio = bool(values.get("audio", True))
        if not (video or audio):
            video = audio = True
        self.video_chip.setChecked(video)
        self.audio_chip.setChecked(audio)
        self.statusBar().showMessage("Applied the search and filters from that roll.", 4000)

    def _change_batch(self, delta):
        target = self.batch_idx + delta
        logger.info("Roll navigation %+d: %d -> %d of %d", delta, self.batch_idx, target,
                    self.history.count())
        if 0 <= target < self.history.count():
            self.batch_idx = target
            self.chunk_idx = 0
            self.render_current()

    def prev_batch(self):
        self._change_batch(-1)

    def next_batch(self):
        self._change_batch(1)

    def _shift_chunk(self, delta):
        target = self.chunk_idx + delta
        if not 0 <= target < self._chunk_count:
            return
        logger.info("Page shift %+d (from page %d)", delta, self.chunk_idx + 1)
        self.chunk_idx = target
        self.render_current()

    def _on_grid_changed(self, rows, cols):
        logger.info("Grid layout changed to %dx%d", rows, cols)
        if (self.settings.get("layout_memory") or "sticky") == "creation":
            self.settings.set_many({"grid_rows": rows, "grid_cols": cols})
            self._sync_layout_actions_to(rows, cols)
            return
        anchor_item = self.chunk_idx * self.grid.capacity()
        if 0 <= self.batch_idx < self.history.count():
            self.history.set_batch_layout(self.batch_idx, rows, cols)
        self._set_grid_preset(rows, cols)
        new_cap = rows * cols
        self.chunk_idx = anchor_item // new_cap if new_cap else 0
        self.render_current()

    def _sync_layout_actions_to(self, rows, cols):
        self._layout_actions[(rows, cols)].setChecked(True)
        self.layout_btn.setText(_preset_text(rows, cols))

    def reset_filters(self):
        self.search.clear()
        self.case_action.setChecked(not bool(DEFAULTS["ignore_case"]))
        self.video_chip.setChecked(bool(DEFAULTS["filter_video"]))
        self.audio_chip.setChecked(bool(DEFAULTS["filter_audio"]))
        self.update_pool_label()
        logger.info("Search and filters reset")
        self.statusBar().showMessage("Search and filters cleared.", 3000)

    def _confirm(self, title, text, info, ok_text):
        box = QMessageBox(self)
        box.setIcon(QMessageBox.Icon.Question)
        box.setWindowTitle(title)
        box.setText(text)
        box.setInformativeText(info)
        ok = box.addButton(ok_text, QMessageBox.ButtonRole.AcceptRole)
        cancel = box.addButton("Cancel", QMessageBox.ButtonRole.RejectRole)
        box.setDefaultButton(cancel)
        box.setEscapeButton(cancel)
        box.exec()
        accepted = box.clickedButton() is ok
        logger.info("%s answered %s", title, "confirm" if accepted else "cancel")
        return accepted

    def clear_results(self):
        if not self.history.count():
            return
        logger.info("Clear roll history: confirm dialog (%d rolls)", self.history.count())
        if self._confirm(
            "Clear roll history", "Clear all roll history?",
            "Every past roll is removed. Your library is not affected.", "Clear history",
        ):
            self.history.clear()
            self.batch_idx = -1
            self.chunk_idx = 0
            self.render_current()

    def reset_karma(self):
        if self._confirm(
            "Reset karmic dice", "Reset the karmic dice?",
            "Every item returns to full weight in the pool.", "Reset",
        ):
            self.library.reset_karma()
            self._invalidate_pool()
            self.statusBar().showMessage(
                "Karmic dice reset. Every item has full weight again.", 4000
            )

    # -------------------------------------------------------------- pools

    def update_pool_label(self):
        total = self.library.total_count()
        self._library_total = total
        kinds = self._active_kinds()
        groups = self._search_terms()
        if not groups and len(kinds) == len(KINDS):
            matched = total
        elif not groups:
            counts = self.library.kind_counts()
            matched = sum(counts.get(k, 0) for k in kinds)
        else:
            matched = len(self._filtered_pool())
        self.count_label.setText(f"{matched:,} of {total:,}")
        self.count_label.setVisible(getattr(self, "_count_fits", True) and total > 0)
        self._update_clear_visibility()
        self._update_actions()
        logger.debug("Count label: %d of %d (kinds=%s, groups=%d)", matched, total, kinds,
                     len(groups))

    # -------------------------------------------------------- context menu

    def _get_players(self):
        if self._players_cache is None:
            detected = detect_players()
            custom = self.settings.get("custom_players") or []
            self._players_cache = merge_custom_players(detected, custom)
        return self._players_cache

    def _default_player(self):
        name = self.settings.get("default_player") or ""
        if not name:
            return None
        for player in self._get_players():
            if player.name == name:
                return player
        return None

    def _show_card_menu(self, item, global_pos):
        menu = QMenu(self)
        default = self._default_player()
        play_text = f"Play with {default.name}" if default else "Play"
        act_play = menu.addAction(icons.icon("play", "text"), play_text)
        bold = act_play.font()
        bold.setBold(True)
        act_play.setFont(bold)
        with_menu = menu.addMenu(icons.icon("external", "text"), "Open with")
        players = self._get_players()
        for player in players:
            act = with_menu.addAction(player.name)
            act.triggered.connect(
                lambda _, c=player.cmd, p=item.path, n=player.name: self._launch_player(n, c, p)
            )
        if players:
            with_menu.addSeparator()
        act_system = with_menu.addAction("System default")
        act_system.triggered.connect(lambda _, i=item: self._open_system(i))
        menu.addSeparator()
        act_reveal = menu.addAction(icons.icon("folder", "text"), "Show in folder")
        copy_menu = menu.addMenu(icons.icon("copy", "text"), "Copy")
        act_copy_path = copy_menu.addAction("Path\tCtrl+C")
        act_copy_name = copy_menu.addAction("File name")
        act_copy_file = copy_menu.addAction("File")
        menu.addSeparator()
        act_remove = menu.addAction(icons.icon("trash", "danger"), "Remove from library")
        act_remove.setToolTip("Removes this entry from the index; the file itself stays untouched.")

        chosen = menu.exec(global_pos)
        menu.deleteLater()
        if chosen is None:
            logger.info("Card menu dismissed: %s", item.path)
            return
        logger.info("Card menu choice %r for %s", chosen.text(), item.path)
        if chosen is act_play:
            self._open_default(item)
        elif chosen is act_copy_path:
            self._copy_path(item)
        elif chosen is act_copy_name:
            QApplication.clipboard().setText(item.title)
            self.statusBar().showMessage("File name copied.", 2500)
        elif chosen is act_copy_file:
            if not copy_file_to_clipboard(item.path):
                QApplication.clipboard().setMimeData(file_mime_data(item.path))
            self.statusBar().showMessage("File copied to the clipboard.", 2500)
        elif chosen is act_reveal:
            reveal_in_file_manager(item.path)
        elif chosen is act_remove:
            self.library.remove_paths([item.path])
            self._invalidate_pool()
            self.render_current()
            self.update_pool_label()
            self.statusBar().showMessage(
                "Removed from the library index. Rescan (F5) to bring it back.", 5000
            )

    def _copy_path(self, item):
        QApplication.clipboard().setText(item.path)
        self.statusBar().showMessage("Path copied.", 2500)

    def _launch_player(self, name, cmd, path):
        if not launch(cmd, path):
            self.statusBar().showMessage(f"Could not start {name}. See the log for details.", 6000)

    def _open_system(self, item):
        logger.info("Open with system default: %s", item.path)
        if not QDesktopServices.openUrl(QUrl.fromLocalFile(item.path)):
            logger.warning("QDesktopServices.openUrl failed for %s", item.path)
            self.statusBar().showMessage("No application could open that file.", 6000)

    def _open_default(self, item):
        wanted = self.settings.get("default_player") or ""
        player = self._default_player()
        if player is not None:
            self._launch_player(player.name, player.cmd, item.path)
            return
        if wanted:
            logger.warning("Default player %r not found, using system default", wanted)
            self.statusBar().showMessage(
                f"Default player “{wanted}” was not found. Using the system default.", 5000
            )
        self._open_system(item)

    # ------------------------------------------------------------- scans

    def add_folder(self):
        folder = QFileDialog.getExistingDirectory(self, "Add folder")
        logger.info("Add folder chosen: %r", folder)
        if not folder:
            return
        paths = [str(p) for p in (self.settings.get("paths") or [])]
        norm = [os.path.normcase(os.path.normpath(p)) for p in paths]
        if os.path.normcase(os.path.normpath(folder)) in norm:
            self.statusBar().showMessage("That folder is already in your library.", 4000)
            return
        self.settings.set("paths", [*paths, folder])
        self.start_scan()

    def start_scan(self):
        if self.scan_worker is not None:
            logger.info("Scan requested but one is already running")
            return
        roots = [str(p) for p in (self.settings.get("paths") or [])]
        worker = ScanWorker(self.library, roots)
        worker.progressed.connect(self._on_scan_progress)
        worker.finished_scan.connect(self._on_scan_done)
        self.scan_worker = worker
        self.scan_progress.setVisible(True)
        self.scan_label.set_full_text("Starting scan…")
        self.scan_label.setVisible(True)
        logger.info("Starting scan of %d root(s)", len(roots))
        self._update_actions()
        if self.history.count() == 0:
            self._show_empty_state()
        worker.start()

    def _on_scan_progress(self, text):
        logger.debug("Scan progress: %s", text)
        self.scan_label.set_full_text(text)
        if self._empty_kind == "scanning":
            self.grid.set_empty_text(text)

    def _on_scan_done(self, processed, changed, removed, total):
        logger.info("Scan done: %d files, %d updated, %d removed, total %d",
                    processed, changed, removed, total)
        self.scan_progress.setVisible(False)
        self.scan_label.setVisible(False)
        self.scan_worker = None
        self._invalidate_pool()
        sender = self.sender()
        if sender is not None:
            sender.deleteLater()
        self.update_pool_label()
        if self.history.count() == 0 or changed or removed:
            self.render_current()
        self.statusBar().showMessage(f"Library updated: {total:,} items.", 4000)

    def _refresh_codec_indicator(self):
        ffmpeg = resolve_tool(self.settings.get("ffmpeg_path") or "", "ffmpeg")
        self.codec_btn.setVisible(not ffmpeg)
        self.codec_btn.setToolTip(
            "ffmpeg was not found, so video thumbnails use the slower built-in decoder.\n"
            "Click to set it up under Settings ▸ Thumbnails."
        )

    def _setup_rescan_timer(self):
        seconds = int(self.settings.get("rescan_interval_sec") or 0)
        if seconds > 0:
            self._rescan_timer.start(seconds * 1000)
        else:
            self._rescan_timer.stop()

    # ------------------------------------------------------- empty states

    def _show_empty_state(self):
        total = self.library.total_count()
        if not self.settings.get("paths"):
            self._empty_kind = "no_folders"
            self.grid.show_empty(
                "folder-plus", "Build your library",
                "Add a folder with videos or music to get started.", "Add folder…",
            )
        elif self.scan_worker is not None and total == 0:
            self._empty_kind = "scanning"
            self.grid.show_empty(
                "refresh", "Indexing your library…", self.scan_label.full_text() or "Starting scan…"
            )
        elif total == 0:
            self._empty_kind = "no_media"
            self.grid.show_empty(
                "folder", "No media found",
                "None of your folders contain supported audio or video files.", "Open settings",
            )
        else:
            self._empty_kind = "no_rolls"
            noun = "item" if total == 1 else "items"
            self.grid.show_empty(
                "dice", "Ready when you are",
                f"{total:,} {noun} in your library. Press Randomize or Ctrl+R.", "Randomize",
            )

    def _on_empty_action(self):
        logger.info("Empty state action: %s", self._empty_kind)
        if self._empty_kind == "no_folders":
            self.add_folder()
        elif self._empty_kind == "no_media":
            self.open_settings("library")
        elif self._empty_kind == "no_rolls":
            self.randomize()

    # ----------------------------------------------------------- settings

    def open_settings(self, page=None):
        dlg = SettingsDialog(
            self.settings, self, page=page, library_count=self.library.total_count()
        )
        dlg.rescan_requested.connect(self.start_scan)
        if dlg.exec() == SettingsDialog.DialogCode.Accepted:
            paths_changed = dlg.apply()
            logger.info("Settings applied, paths changed: %s", paths_changed)
            self._players_cache = None
            if paths_changed:
                self.start_scan()
        self._update_actions()
        if self.history.count() == 0 and not self.scan_worker:
            self._show_empty_state()

    def _open_data_folder(self):
        self._open_folder(data_dir())

    def _open_log_folder(self):
        self._open_folder(str(log_dir()))

    def _open_folder(self, folder):
        try:
            os.makedirs(folder, exist_ok=True)
        except OSError as exc:
            logger.warning("Cannot create %s", folder, exc_info=True)
            self.statusBar().showMessage(f"Cannot create {folder}: {exc}", 6000)
            return
        if not QDesktopServices.openUrl(QUrl.fromLocalFile(folder)):
            logger.warning("QDesktopServices.openUrl failed for folder %s", folder)
        self.statusBar().showMessage(f"Opened {folder}", 4000)

    def _on_theme_chosen(self, key):
        logger.info("Theme chosen: %s", key)
        self.settings.set("theme", key)

    def _sync_theme_actions(self):
        current = self.settings.get("theme") or "system"
        act = self._theme_actions.get(current)
        if act is not None:
            act.setChecked(True)

    def _on_setting_changed(self, key):
        logger.debug("Setting changed signal: %s", key)
        if key == "theme":
            app = QApplication.instance()
            if app is not None:
                apply_theme(app, self.settings.get("theme"))
            self._sync_theme_actions()
        elif key == "card_details":
            self.grid.set_card_details(self.settings.get("card_details"))
        elif key == "rescan_interval_sec":
            self._setup_rescan_timer()
        elif key in ("custom_players", "default_player"):
            self._players_cache = None
        elif key in ("ffmpeg_path", "ffprobe_path"):
            self._refresh_codec_indicator()
        elif key == "paths":
            self._update_actions()

    # ------------------------------------------------------------ helpers

    def _focus_search(self):
        self.search.setFocus()
        self.search.selectAll()

    def _escape(self):
        logger.debug("Escape pressed")
        if self.search.text():
            self.search.clear()
        elif self._filters_dirty():
            self.reset_filters()
        elif self.grid.has_selection():
            self.grid.clear_selection()
        else:
            self.setFocus()

    def _show_shortcuts(self):
        ShortcutsDialog(self).exec()

    def _about(self):
        AboutDialog(self).exec()

    # ----------------------------------------------------------- geometry

    def _restore_geometry(self):
        raw = self.settings.get("win_geometry")
        if raw:
            geo = QByteArray.fromBase64(str(raw).encode("ascii"))
            self.restoreGeometry(geo)

    def closeEvent(self, event):
        logger.info("Main window closing")
        self.settings.set("win_geometry", bytes(self.saveGeometry().toBase64()).decode("ascii"))
        if self.scan_worker is not None:
            self.scan_worker.stop()
            self.scan_worker.wait(2000)
        self.thumbs.shutdown()
        super().closeEvent(event)
