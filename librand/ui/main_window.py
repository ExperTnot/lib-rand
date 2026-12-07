import json
import logging
import math
import os
import secrets
import time

from PySide6.QtCore import QByteArray, QEvent, QRectF, QSize, Qt, QTimer, QUrl
from PySide6.QtGui import (
    QAction,
    QActionGroup,
    QDesktopServices,
    QIcon,
    QKeySequence,
    QPainter,
    QPixmap,
)
from PySide6.QtWidgets import (
    QApplication,
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMenu,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QStackedWidget,
    QToolButton,
    QVBoxLayout,
    QWidget,
)

from .. import icons, theme
from ..constants import DEFAULTS, GRID_PRESETS
from ..core import roll as rolling
from ..core.store import atomic_write_json
from ..database import Library
from ..history import HistoryModel
from ..logging_setup import log_dir
from ..players import detect_players, launch, merge_custom_players, reveal_in_file_manager
from ..scanner import ScanWorker
from ..search import parse_query
from ..settings import Settings, data_dir
from ..theme import apply_theme
from ..thumbs import ThumbManager, resolve_tool
from ..winshell import copy_file_to_clipboard
from .about_dialog import AboutDialog, ShortcutsDialog
from .batch_info_dialog import BatchInfoDialog
from .elided_label import ElidedLabel
from .feed_view import FeedView
from .grid_view import GridView
from .media_card import file_mime_data
from .settings_dialog import SettingsDialog
from .toast import Toast

logger = logging.getLogger(__name__)

# Toolbar breakpoints (window width), the same as the web app's desktop toolbar.
WIDE = 1100        # below: media type buttons show icons only
MEDIUM = 980       # below: no logo, no count, the roll button shows its icon only
NARROW = 760       # below: roll and page navigation move to a bar at the bottom
THEME_CHOICES = [("system", "System"), ("dark", "Dark"), ("light", "Light")]
FEED_FILE = "feed.json"
FEED_IDLE_S = 2 * 3600   # a feed left alone this long starts fresh
FEED_SAVE_MS = 1000


def preset_icon(rows, cols):
    """A small picture of a rows x cols grid for the layout menu."""
    ic = QIcon()
    color = theme.color("muted")
    for scale in (1, 2, 3):
        size = 16 * scale
        pm = QPixmap(size, size)
        pm.fill(Qt.GlobalColor.transparent)
        p = QPainter(pm)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.scale(scale, scale)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(color)
        gap = 1.0
        box = QRectF(1, 2.5, 14, 11) if cols >= rows else QRectF(2.5, 1, 11, 14)
        cw = (box.width() - gap * (cols - 1)) / cols
        ch = (box.height() - gap * (rows - 1)) / rows
        for r in range(rows):
            for c in range(cols):
                cell = QRectF(box.x() + c * (cw + gap), box.y() + r * (ch + gap), cw, ch)
                p.drawRoundedRect(cell, 0.8, 0.8)
        p.end()
        pm.setDevicePixelRatio(scale)
        ic.addPixmap(pm)
    return ic


def _bar_button(tip, name="BarButton"):
    btn = QToolButton()
    btn.setObjectName(name)
    btn.setToolTip(tip)
    btn.setCursor(Qt.CursorShape.PointingHandCursor)
    btn.setIconSize(QSize(16, 16))
    return btn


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

        self._init_state()

        self._build_menus()
        top_bar = self._build_top_bar()
        self._bottom_bar = self._build_bottom_bar()
        self._place_nav(top=True)

        self._build_views()

        central = QWidget()
        v = QVBoxLayout(central)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(0)
        v.addWidget(top_bar)
        v.addWidget(self.scan_line)
        v.addWidget(self._views, 1)
        v.addWidget(self._bottom_bar)
        self.setCentralWidget(central)
        self.toast = Toast(central, lambda: (self._bottom_bar.height()
                                             if self._bottom_bar.isVisible() else 0))

        self._setup_timers()
        self._sync_roots()
        self._restore_geometry()
        self._refresh_icons()
        theme.notifier.changed.connect(self._refresh_icons)
        QApplication.instance().installEventFilter(self)

        self.batch_idx = self.history.count() - 1
        self.render_current()
        self.update_pool_label()
        if self._view == "feed":
            self._views.setCurrentWidget(self.feed)
            self._start_feed(boot=True)
        self._sync_chrome()

        self.settings.changed.connect(self._on_setting_changed)
        logger.info(
            "Main window ready: %d history batches, library %d items, view %s",
            self.history.count(), self._library_total, self._view,
        )
        if self.settings.get("rescan_on_start") and self.settings.get("paths"):
            QTimer.singleShot(150, self.start_scan)

    # ----------------------------------------------------------------- UI

    def _init_state(self):
        self.scan_worker = None
        self._pool_cache = {}
        self._players_cache = None
        self.batch_idx = -1
        self.chunk_idx = 0
        self._current_info = None
        self._chunk_count = 1
        self._empty_kind = None
        self._library_total = self.library.total_count()
        self._roots = []
        self._view = "feed" if self.settings.get("view") == "feed" else "grid"
        self._feed_key = None  # filters the shown feed was made for
        self._last_active = time.time()

    def _build_views(self):
        self.grid = GridView(self.thumbs, self, folder_of=self._folder_of)
        self.feed = FeedView(self.thumbs, self, folder_of=self._folder_of)
        for view in (self.grid, self.feed):
            view.card_menu_requested.connect(self._show_card_menu)
            view.card_activated.connect(self._open_default)
            view.copy_requested.connect(self._copy_path)
            view.empty_action.connect(self._on_empty_action)
            view.set_card_details(self.settings.get("card_details"))
        self.feed.pool_empty.connect(self._show_feed_empty)
        self.grid.set_layout(*self._stored_preset())
        self._views = QStackedWidget()
        self._views.addWidget(self.grid)
        self._views.addWidget(self.feed)
        self.scan_line = QProgressBar()
        self.scan_line.setObjectName("ScanLine")
        self.scan_line.setRange(0, 0)
        self.scan_line.setTextVisible(False)
        self.scan_line.setVisible(False)

    def _setup_timers(self):
        self._debounce = QTimer(self)
        self._debounce.setSingleShot(True)
        self._debounce.setInterval(250)
        self._debounce.timeout.connect(self.update_pool_label)

        self._rescan_timer = QTimer(self)
        self._rescan_timer.timeout.connect(self.start_scan)
        self._setup_rescan_timer()

        self._feed_save = QTimer(self)
        self._feed_save.setSingleShot(True)
        self._feed_save.setInterval(FEED_SAVE_MS)
        self._feed_save.timeout.connect(self._save_feed)
        self.feed.changed.connect(self._feed_save.start)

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
            act = QAction(f"{rows} {rolling.TIMES} {cols}\t{rows * cols}", self)
            act.setCheckable(True)
            act.setActionGroup(self._layout_group)
            act.triggered.connect(lambda _=False, r=rows, c=cols: self._pick_preset(r, c))
            self._layout_actions[(rows, cols)] = act
        self.act_feed = QAction("Feed\tendless", self)
        self.act_feed.setCheckable(True)
        self.act_feed.setActionGroup(self._layout_group)
        self.act_feed.setToolTip("An endless shuffle of everything that matches, in columns")
        self.act_feed.triggered.connect(lambda: self._set_view("feed"))
        self._layout_menu = QMenu("&Layout", self)
        self._layout_menu.addActions(list(self._layout_actions.values()))
        self._layout_menu.addSeparator()
        self._layout_menu.addAction(self.act_feed)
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
        lay.setContentsMargins(10, 8, 10, 8)
        lay.setSpacing(6)
        self._top_lay = lay
        self.brand = QLabel()
        self.brand.setToolTip("lib·rand")
        lay.addWidget(self.brand)
        lay.addWidget(self._build_search_field(), 1)
        lay.addWidget(self._build_seg())
        self.count_label = QLabel("")
        self.count_label.setObjectName("CountLabel")
        self.count_label.setToolTip("Library items matching the search and type filters")
        lay.addWidget(self.count_label)
        self.scan_label = ElidedLabel("")
        self.scan_label.setObjectName("CountLabel")
        self.scan_label.setMaximumWidth(260)
        self.scan_label.setMinimumWidth(60)
        self.scan_label.setVisible(False)
        lay.addWidget(self.scan_label)
        lay.addStretch(1)
        self._build_nav()
        self._build_actions(lay)
        return top_bar

    def _build_search_field(self):
        self.search = QLineEdit()
        self.search.setObjectName("SearchField")
        self.search.setPlaceholderText("Search titles and folders")
        self.search.setMinimumWidth(120)
        self.search.setMaximumWidth(440)
        self.search.setToolTip(
            "Search titles and paths (Ctrl+F)\n"
            "Space = AND, | = OR. Example: summer 2023 | winter"
        )
        self._search_icon_action = self.search.addAction(
            icons.icon("search", "faint"), QLineEdit.ActionPosition.LeadingPosition
        )
        self.clear_action = QAction(self)
        self.clear_action.setToolTip("Clear search and filters (Esc)")
        self.clear_action.triggered.connect(lambda: logger.info("Button: Clear filters"))
        self.clear_action.triggered.connect(self.reset_filters)
        self.search.addAction(self.clear_action, QLineEdit.ActionPosition.TrailingPosition)
        self.clear_action.setVisible(False)
        self.case_action = QAction(self)
        self.case_action.setCheckable(True)
        self.case_action.setChecked(not bool(self.settings.get("ignore_case", True)))
        self.case_action.setToolTip("Match case")
        self.case_action.toggled.connect(self._on_case_toggled)
        self.search.addAction(self.case_action, QLineEdit.ActionPosition.TrailingPosition)
        self.search.textChanged.connect(self._on_search_text)
        return self.search

    def _build_seg(self):
        seg = QWidget()
        seg.setObjectName("Seg")
        seg.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        lay = QHBoxLayout(seg)
        lay.setContentsMargins(2, 2, 2, 2)
        lay.setSpacing(2)
        self.video_chip = self._make_seg_button("Video", "video", "filter_video")
        self.audio_chip = self._make_seg_button("Audio", "audio", "filter_audio")
        self.video_chip.toggled.connect(lambda on: self._on_chip_toggled("video", on))
        self.audio_chip.toggled.connect(lambda on: self._on_chip_toggled("audio", on))
        lay.addWidget(self.video_chip)
        lay.addWidget(self.audio_chip)
        return seg

    def _make_seg_button(self, text, icon_name, setting):
        btn = QToolButton()
        btn.setObjectName("SegButton")
        btn.setCheckable(True)
        btn.setText(text)
        btn.setProperty("icon_name", icon_name)
        btn.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        btn.setIconSize(QSize(14, 14))
        btn.setChecked(bool(self.settings.get(setting, True)))
        btn.setToolTip(f"Include {text.lower()} files")
        btn.setCursor(Qt.CursorShape.PointingHandCursor)
        return btn

    def _build_nav(self):
        self.nav_box = QWidget()
        nav = QHBoxLayout(self.nav_box)
        nav.setContentsMargins(0, 0, 0, 0)
        nav.setSpacing(0)
        self.prev_btn = _bar_button("Previous roll (Alt+←)")
        self.prev_btn.clicked.connect(lambda: logger.info("Button: Prev roll"))
        self.prev_btn.clicked.connect(self.prev_batch)
        self.batch_label = _bar_button("Roll details (Ctrl+I)", "NavLabel")
        self.batch_label.clicked.connect(lambda: logger.info("Button: roll details"))
        self.batch_label.clicked.connect(self._show_batch_info)
        self.next_btn = _bar_button("Next roll (Alt+→)")
        self.next_btn.clicked.connect(lambda: logger.info("Button: Next roll"))
        self.next_btn.clicked.connect(self.next_batch)
        for w in (self.prev_btn, self.batch_label, self.next_btn):
            nav.addWidget(w)

        self.pages_box = QWidget()
        pages = QHBoxLayout(self.pages_box)
        pages.setContentsMargins(0, 0, 0, 0)
        pages.setSpacing(0)
        sep = QFrame()
        sep.setObjectName("VSep")
        sep.setFixedSize(1, 20)
        self.chunk_prev = _bar_button("Previous page (PgUp)")
        self.chunk_prev.clicked.connect(lambda: self._shift_chunk(-1))
        self.view_label = QLabel("")
        self.view_label.setObjectName("NavStatic")
        self.chunk_next = _bar_button("Next page (PgDn)")
        self.chunk_next.clicked.connect(lambda: self._shift_chunk(1))
        pages.addWidget(sep)
        pages.addSpacing(4)
        for w in (self.chunk_prev, self.view_label, self.chunk_next):
            pages.addWidget(w)

    def _build_actions(self, lay):
        self.layout_btn = _bar_button("Layout: how many items each roll shows, or the endless feed",
                                      "TextButton")
        self.layout_btn.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        self.layout_btn.setPopupMode(QToolButton.ToolButtonPopupMode.InstantPopup)
        self.layout_btn.setMenu(self._layout_menu)
        lay.addWidget(self.layout_btn)

        self.rand_btn = QPushButton("Roll")
        self.rand_btn.setObjectName("RollButton")
        self.rand_btn.setIconSize(QSize(16, 16))
        self.rand_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self.rand_btn.clicked.connect(lambda: logger.info("Button: Randomize"))
        self.rand_btn.clicked.connect(self.randomize)
        lay.addWidget(self.rand_btn)

        self.settings_btn = _bar_button("Settings (Ctrl+,)")
        self.settings_btn.clicked.connect(lambda _=False: self.open_settings())
        lay.addWidget(self.settings_btn)

        self.codec_btn = _bar_button("")
        self.codec_btn.clicked.connect(lambda: self.open_settings("thumbnails"))
        lay.addWidget(self.codec_btn)
        self._refresh_codec_indicator()

    def _build_bottom_bar(self):
        bar = QWidget()
        bar.setObjectName("BottomBar")
        bar.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        lay = QHBoxLayout(bar)
        lay.setContentsMargins(10, 4, 10, 4)
        lay.setSpacing(4)
        self._bottom_lay = lay
        lay.addStretch(1)
        bar.setVisible(False)
        return bar

    def _place_nav(self, top):
        """Roll and page navigation live in the toolbar, or at the bottom when narrow."""
        target = self._top_lay if top else self._bottom_lay
        if self.nav_box.parentWidget() is not None and self._nav_on_top == top:
            return
        self._nav_on_top = top
        for w in (self.nav_box, self.pages_box):
            old = w.parentWidget().layout() if w.parentWidget() else None
            if old is not None:
                old.removeWidget(w)
        if top:
            at = target.indexOf(self.layout_btn)
            target.insertWidget(at, self.pages_box)
            target.insertWidget(at, self.nav_box)
        else:
            target.insertWidget(0, self.nav_box)
            target.addWidget(self.pages_box)

    _nav_on_top = None

    def _refresh_icons(self):
        self.brand.setPixmap(icons.pixmap("dice", "accent", 20, self.devicePixelRatioF()))
        self._search_icon_action.setIcon(icons.icon("search", "faint", 14))
        self.clear_action.setIcon(icons.icon("close", "faint", 14))
        self._sync_case_icon()
        for chip in (self.video_chip, self.audio_chip):
            self._style_chip(chip)
        self.rand_btn.setIcon(icons.icon("dice", "onAccent"))
        self.prev_btn.setIcon(icons.icon("chevron-left", "muted"))
        self.next_btn.setIcon(icons.icon("chevron-right", "muted"))
        self.chunk_prev.setIcon(icons.icon("chevron-up", "muted"))
        self.chunk_next.setIcon(icons.icon("chevron-down", "muted"))
        self.settings_btn.setIcon(icons.icon("settings", "muted"))
        self.codec_btn.setIcon(icons.icon("warning", "warning"))
        self.act_add_folder.setIcon(icons.icon("folder-plus", "text"))
        self.act_settings.setIcon(icons.icon("settings", "text"))
        self.act_rescan.setIcon(icons.icon("refresh", "text"))
        self.act_randomize.setIcon(icons.icon("dice", "text"))
        self.act_details.setIcon(icons.icon("info", "text"))
        self.act_shortcuts.setIcon(icons.icon("keyboard", "text"))
        for (rows, cols), act in self._layout_actions.items():
            act.setIcon(preset_icon(rows, cols))
        self.act_feed.setIcon(icons.icon("feed", "muted"))
        self._sync_layout_button()

    def _style_chip(self, chip):
        role = "accent" if chip.isChecked() else "faint"
        chip.setIcon(icons.icon(chip.property("icon_name"), role, 14))

    def _sync_case_icon(self):
        role = "accent" if self.case_action.isChecked() else "faint"
        self.case_action.setIcon(icons.icon("case", role))

    # --------------------------------------------------------- responsive

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._sync_chrome()

    def _sync_chrome(self):
        """Toolbar contents for the current width and view (grid or feed)."""
        width = self.width()
        feed = self._view == "feed"
        seg_style = (Qt.ToolButtonStyle.ToolButtonIconOnly if width < WIDE
                     else Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        for chip in (self.video_chip, self.audio_chip):
            if chip.toolButtonStyle() != seg_style:
                chip.setToolButtonStyle(seg_style)
        self.brand.setVisible(width >= MEDIUM)
        self.count_label.setVisible(width >= MEDIUM and self.library_known())
        self.scan_label.setVisible(width >= NARROW and self.scan_worker is not None)
        label = "Shuffle" if feed else "Roll"
        self.rand_btn.setText(label if width >= MEDIUM else "")
        self.rand_btn.setToolTip("Shuffle the feed (Ctrl+R)" if feed else self._roll_tip())
        self.act_randomize.setText("&Shuffle feed" if feed else "&Randomize")
        layout_style = (Qt.ToolButtonStyle.ToolButtonIconOnly if width < NARROW
                        else Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        if self.layout_btn.toolButtonStyle() != layout_style:
            self.layout_btn.setToolButtonStyle(layout_style)
        narrow = width < NARROW
        self._place_nav(top=not narrow)
        show_nav = not feed and self.history.count() > 0
        self.nav_box.setVisible(show_nav)
        self.pages_box.setVisible(show_nav and self._chunk_count > 1)
        self._bottom_bar.setVisible(narrow and show_nav)

    def library_known(self):
        return self._library_total > 0

    # ------------------------------------------------------------- events

    def eventFilter(self, _obj, event):
        if event.type() in (QEvent.Type.MouseButtonPress, QEvent.Type.KeyPress, QEvent.Type.Wheel):
            self._last_active = time.time()
        return False

    def changeEvent(self, event):
        super().changeEvent(event)
        if event.type() != QEvent.Type.ActivationChange or self._view != "feed":
            return
        if not self.isActiveWindow():
            self._save_feed()
        elif time.time() - self._last_active > FEED_IDLE_S:
            logger.info("Feed idle for over %d s: starting a fresh shuffle", FEED_IDLE_S)
            self._start_feed(fresh=True)
            self._last_active = time.time()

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
            self._toast("At least one media type must stay selected.", 3000)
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
        self.clear_action.setVisible(self._filters_dirty())

    def _toast(self, text, ms=3000):
        logger.debug("Toast: %s", text)
        self.toast.show_message(text, ms)

    # ------------------------------------------------------------ filters

    def _stored_preset(self):
        """The user-selected layout preset, validated against the known list."""
        return rolling.valid_preset(self.settings.get("grid_rows"), self.settings.get("grid_cols"))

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

    def _filters(self):
        return {
            "query": self.search.text(),
            "ignore_case": self._ignore_case(),
            "audio": self.audio_chip.isChecked(),
            "video": self.video_chip.isChecked(),
        }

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
        return rolling.filter_items(items, self.search.text(), self._ignore_case())

    def _sync_roots(self):
        roots = [str(p) for p in (self.settings.get("paths") or [])]
        self._roots = sorted(
            ((os.path.normcase(os.path.normpath(r)), os.path.normpath(r)) for r in roots),
            key=lambda pair: -len(pair[0]),
        )

    def _folder_of(self, path):
        """The card's second line: the item's folder relative to its library folder."""
        folder = os.path.dirname(os.path.normpath(path))
        norm = os.path.normcase(folder)
        for key, root in self._roots:
            if norm == key or norm.startswith(key.rstrip("\\/") + os.sep):
                rel = os.path.relpath(folder, root)
                return (os.path.basename(root.rstrip("\\/")) or root) if rel == "." else rel
        return folder

    # ---------------------------------------------------------- randomize

    def randomize(self):
        if self._view == "feed":
            logger.info("Feed reshuffle requested")
            self._start_feed(fresh=True)
            return
        logger.info("Randomize requested: query=%r kinds=%s", self.search.text(),
                    self._active_kinds())
        if not self.rand_btn.isEnabled():
            logger.info("Randomize ignored: library is empty")
            return
        if not self._active_kinds():
            logger.info("Randomize aborted: no media kind selected")
            self._toast("At least one media type must stay selected.", 4000)
            return
        pool = self._filtered_pool()
        if not pool:
            logger.info("Randomize aborted: empty pool (library has %d items)",
                        self.library.total_count())
            self._toast(
                "No library items match the current search and filters."
                if self.library.total_count()
                else "The library is empty. Add a folder first (Ctrl+O).",
                5000,
            )
            return
        rows, cols = self._stored_preset()
        picks, info, sampler = rolling.roll(
            self.library, self.settings.get, pool, rows=rows, cols=cols, filters=self._filters()
        )
        logger.info("Randomize: pool=%d wanted=%d picks=%d mode=%s", len(pool), rows * cols,
                    len(picks), sampler.mode)
        if not picks:
            return
        self._invalidate_pool()
        self.batch_idx = self.history.append([p.path for p in picks], rows, cols, info)
        self.chunk_idx = 0
        self.render_current()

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
        self._sync_layout_button()

    def _shown_preset(self):
        if (self.settings.get("layout_memory") or "sticky") == "creation":
            return self._stored_preset()
        shown = self.grid.layout_size()
        return shown if shown in self._layout_actions else self._stored_preset()

    def _sync_layout_button(self):
        if self._view == "feed":
            self.act_feed.setChecked(True)
            self.layout_btn.setText("Feed")
            self.layout_btn.setIcon(icons.icon("feed", "muted"))
            return
        shown = self._shown_preset()
        act = self._layout_actions.get(shown)
        if act is not None:
            act.setChecked(True)
        self.layout_btn.setText(rolling.preset_text(*shown))
        self.layout_btn.setIcon(icons.icon("grid", "muted"))

    def render_current(self):
        started = time.perf_counter()
        batches = self.history.batches()
        n = len(batches)
        if self._view == "feed":
            self._update_actions()
            self._sync_chrome()
            return
        if n == 0:
            self._show_empty_state()
            self._current_info = None
            self._chunk_count = 1
            self._update_actions()
            self._sync_chrome()
            return

        self.batch_idx = min(max(0, self.batch_idx), n - 1)
        batch = batches[self.batch_idx]
        self._apply_batch_layout(batch)
        self._current_info = batch.get("info")
        rolled = (self._current_info or {}).get("rolled")
        tip = "Roll details (Ctrl+I)"
        if rolled:
            tip += f"\nRolled {rolled}"
        self.batch_label.setToolTip(tip)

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
        self.batch_label.setText(f"{self.batch_idx + 1} / {n}")
        self.view_label.setText(f"{self.chunk_idx + 1} / {chunks}")
        self._update_actions()
        self._sync_chrome()
        logger.debug("render_current took %.1f ms", (time.perf_counter() - started) * 1000)

    def _update_actions(self):
        n = self.history.count()
        grid = self._view == "grid"
        has_prev = grid and n > 0 and self.batch_idx > 0
        has_next = grid and n > 0 and self.batch_idx < n - 1
        self.prev_btn.setEnabled(has_prev)
        self.next_btn.setEnabled(has_next)
        self.chunk_prev.setEnabled(self.chunk_idx > 0)
        self.chunk_next.setEnabled(self.chunk_idx < self._chunk_count - 1)
        self.act_prev_roll.setEnabled(has_prev)
        self.act_next_roll.setEnabled(has_next)
        self.act_prev_page.setEnabled(grid and self.chunk_idx > 0)
        self.act_next_page.setEnabled(grid and self.chunk_idx < self._chunk_count - 1)
        self.act_details.setEnabled(grid and n > 0)
        self.batch_label.setEnabled(n > 0)
        self.act_clear_history.setEnabled(n > 0)
        can_roll = self._library_total > 0
        self.rand_btn.setEnabled(can_roll)
        self.act_randomize.setEnabled(can_roll)
        if not can_roll:
            self.rand_btn.setToolTip(self._roll_tip())
        scanning = self.scan_worker is not None
        self.act_rescan.setEnabled(not scanning and bool(self.settings.get("paths")))
        self.act_rescan.setText("&Rescan library" if not scanning else "Rescanning…")

    def _roll_tip(self):
        if self._library_total > 0:
            return "Roll a new set (Ctrl+R)"
        if self.scan_worker is not None:
            return "Waiting for the library to finish indexing"
        return "The library is empty. Add a folder first (Ctrl+O)"

    def _show_batch_info(self):
        if not self.history.count() or self._view != "grid":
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
        self._toast("Applied the search and filters from that roll.", 4000)

    def _change_batch(self, delta):
        target = self.batch_idx + delta
        logger.info("Roll navigation %+d: %d -> %d of %d", delta, self.batch_idx, target,
                    self.history.count())
        if self._view == "grid" and 0 <= target < self.history.count():
            self.batch_idx = target
            self.chunk_idx = 0
            self.render_current()

    def prev_batch(self):
        self._change_batch(-1)

    def next_batch(self):
        self._change_batch(1)

    def _shift_chunk(self, delta):
        target = self.chunk_idx + delta
        if self._view != "grid" or not 0 <= target < self._chunk_count:
            return
        logger.info("Page shift %+d (from page %d)", delta, self.chunk_idx + 1)
        self.chunk_idx = target
        self.render_current()

    def _pick_preset(self, rows, cols):
        if self._view == "feed":
            self._set_view("grid")
        self._on_grid_changed(rows, cols)

    def _on_grid_changed(self, rows, cols):
        logger.info("Grid layout changed to %dx%d", rows, cols)
        if (self.settings.get("layout_memory") or "sticky") == "creation":
            self.settings.set_many({"grid_rows": rows, "grid_cols": cols})
            self._sync_layout_button()
            return
        anchor_item = self.chunk_idx * self.grid.capacity()
        if 0 <= self.batch_idx < self.history.count():
            self.history.set_batch_layout(self.batch_idx, rows, cols)
        self._set_grid_preset(rows, cols)
        new_cap = rows * cols
        self.chunk_idx = anchor_item // new_cap if new_cap else 0
        self.render_current()

    def reset_filters(self):
        self.search.clear()
        self.case_action.setChecked(not bool(DEFAULTS["ignore_case"]))
        self.video_chip.setChecked(bool(DEFAULTS["filter_video"]))
        self.audio_chip.setChecked(bool(DEFAULTS["filter_audio"]))
        self.update_pool_label()
        logger.info("Search and filters reset")
        self._toast("Search and filters cleared.", 2500)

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
            self._toast("Karmic dice reset. Every item has full weight again.", 4000)

    # --------------------------------------------------------------- feed

    def _set_view(self, view):
        if view == self._view:
            self._sync_layout_button()
            return
        logger.info("View -> %s", view)
        if self._view == "feed":
            self._save_feed()
            self.feed.stop()
        self._view = view
        self.settings.set("view", view)
        if view == "feed":
            self._views.setCurrentWidget(self.feed)
            self.grid.clear_cards()
            self._start_feed()
            self.feed.setFocus()
        else:
            self._views.setCurrentWidget(self.grid)
            self._feed_key = None
            self.render_current()
        self._sync_layout_button()
        self._update_actions()
        self._sync_chrome()

    def _feed_filters_key(self):
        f = self._filters()
        return json.dumps([f["query"], f["ignore_case"], f["video"], f["audio"]])

    def _feed_path(self):
        return os.path.join(data_dir(), FEED_FILE)

    def _load_feed_memory(self):
        try:
            with open(self._feed_path(), encoding="utf-8") as fh:
                saved = json.load(fh)
        except (OSError, ValueError):
            return None
        if not isinstance(saved, dict) or saved.get("v") != 1:
            return None
        if time.time() - float(saved.get("savedAt") or 0) > FEED_IDLE_S:
            return None
        return saved

    def _forget_feed(self):
        try:
            os.remove(self._feed_path())
        except OSError:
            pass

    def _save_feed(self):
        if self._view != "feed" or not self.feed.active() or self._feed_key is None:
            return
        snap = self.feed.snapshot()
        if not snap:
            return
        data = {"v": 1, **snap, "key": self._feed_key, "filters": self._filters(),
                "savedAt": self._last_active}
        try:
            atomic_write_json(self._feed_path(), data)
        except OSError:
            logger.warning("Could not save the feed position", exc_info=True)

    def _start_feed(self, fresh=False, boot=False):
        """Show the feed: the remembered one when it still fits, else a new shuffle.

        boot: the app just started, so a remembered feed brings its search back (the
        type and case filters are settings and must already match)."""
        self._feed_save.stop()
        saved = None if fresh else self._load_feed_memory()
        if boot and saved and isinstance(saved.get("filters"), dict):
            f = saved["filters"]
            if (bool(f.get("video")) == self.video_chip.isChecked()
                    and bool(f.get("audio")) == self.audio_chip.isChecked()
                    and bool(f.get("ignore_case")) == self._ignore_case()):
                self.search.setText(str(f.get("query") or ""))
                self.update_pool_label()
        key = self._feed_filters_key()
        restore = saved if saved and saved.get("key") == key else None
        if restore is None:
            self._forget_feed()
        self._feed_key = key
        self._last_active = time.time()
        pool = self._filtered_pool() if self._active_kinds() else []
        if restore is None:
            self.feed.start(pool, secrets.token_hex(5))
            return
        recent = [r for r in restore.get("recent") or [] if isinstance(r, dict)]
        found = self.library.items_by_ids([r.get("id") for r in recent])
        entries, anchor_pos, k = [], -1, 0
        for j, r in enumerate(recent):
            item = found[k] if k < len(found) else None
            if item is None or item.id != r.get("id"):
                continue  # removed from the library since
            k += 1
            entries.append((item, r.get("k"), int(r.get("c") or 0), float(r.get("ar") or 0) or
                            (1.0 if item.kind == "audio" else 16 / 9)))
            if j <= int(restore.get("anchor_pos", -1)):
                anchor_pos = len(entries) - 1
        logger.info("Restoring the feed: %d cards", len(entries))
        self.feed.start(pool, str(restore.get("seed")), restore={
            "entries": entries, "cycle": restore.get("cycle"), "after": restore.get("after"),
            "anchor_pos": anchor_pos, "anchor_delta": restore.get("anchor_delta"),
        })

    def _feed_filters_changed(self):
        if self._view == "feed" and self._feed_key is not None \
                and self._feed_key != self._feed_filters_key():
            logger.info("Filters changed: new feed")
            self._start_feed(fresh=True)

    def _show_feed_empty(self):
        self._show_empty_state(target=self.feed)

    # -------------------------------------------------------------- pools

    def update_pool_label(self):
        total = self.library.total_count()
        self._library_total = total
        kinds = self._active_kinds()
        groups = self._search_terms()
        if not groups and len(kinds) == len(rolling.KINDS):
            matched = total
        elif not groups:
            counts = self.library.kind_counts()
            matched = sum(counts.get(k, 0) for k in kinds)
        else:
            matched = len(self._filtered_pool())
        noun = "item" if total == 1 else "items"
        self.count_label.setText(f"{total:,} {noun}" if matched == total
                                 else f"{matched:,} of {total:,}")
        self._update_clear_visibility()
        self._update_actions()
        self._sync_chrome()
        self._feed_filters_changed()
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
            self._toast("File name copied.", 2500)
        elif chosen is act_copy_file:
            if not copy_file_to_clipboard(item.path):
                QApplication.clipboard().setMimeData(file_mime_data(item.path))
            self._toast("File copied to the clipboard.", 2500)
        elif chosen is act_reveal:
            reveal_in_file_manager(item.path)
        elif chosen is act_remove:
            self.library.remove_paths([item.path])
            self._invalidate_pool()
            self.feed.remove_item(item.id)
            self.render_current()
            self.update_pool_label()
            self._toast("Removed from the library index. Rescan (F5) to bring it back.", 5000)

    def _copy_path(self, item):
        QApplication.clipboard().setText(item.path)
        self._toast("Path copied.", 2500)

    def _launch_player(self, name, cmd, path):
        if not launch(cmd, path):
            self._toast(f"Could not start {name}. See the log for details.", 6000)

    def _open_system(self, item):
        logger.info("Open with system default: %s", item.path)
        if not QDesktopServices.openUrl(QUrl.fromLocalFile(item.path)):
            logger.warning("QDesktopServices.openUrl failed for %s", item.path)
            self._toast("No application could open that file.", 6000)

    def _open_default(self, item):
        wanted = self.settings.get("default_player") or ""
        player = self._default_player()
        if player is not None:
            self._launch_player(player.name, player.cmd, item.path)
            return
        if wanted:
            logger.warning("Default player %r not found, using system default", wanted)
            self._toast(f"Default player “{wanted}” was not found. Using the system default.",
                        5000)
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
            self._toast("That folder is already in your library.", 4000)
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
        self.scan_line.setVisible(True)
        self.scan_label.set_full_text("Starting scan…")
        logger.info("Starting scan of %d root(s)", len(roots))
        self._update_actions()
        self._sync_chrome()
        if self._view == "grid" and self.history.count() == 0:
            self._show_empty_state()
        worker.start()

    def _on_scan_progress(self, text):
        logger.debug("Scan progress: %s", text)
        self.scan_label.set_full_text(text)
        if self._empty_kind == "scanning":
            self._current_view().set_empty_text(text)

    def _on_scan_done(self, processed, changed, removed, total):
        logger.info("Scan done: %d files, %d updated, %d removed, total %d",
                    processed, changed, removed, total)
        self.scan_line.setVisible(False)
        self.scan_worker = None
        self._invalidate_pool()
        sender = self.sender()
        if sender is not None:
            sender.deleteLater()
        self.update_pool_label()
        if self._view == "feed":
            if self.feed.active():
                self.feed.set_pool(self._filtered_pool() if self._active_kinds() else [])
        elif self.history.count() == 0 or changed or removed:
            self.render_current()
        self._sync_chrome()
        self._toast(f"Library updated: {total:,} items.", 3500)

    def _refresh_codec_indicator(self):
        ffmpeg = resolve_tool(self.settings.get("ffmpeg_path") or "", "ffmpeg")
        self.codec_btn.setVisible(not ffmpeg)
        self.codec_btn.setToolTip(
            "Slow thumbnails: ffmpeg was not found, so video thumbnails use the slower "
            "built-in decoder.\nClick to set it up under Settings ▸ Thumbnails."
        )

    def _setup_rescan_timer(self):
        seconds = int(self.settings.get("rescan_interval_sec") or 0)
        if seconds > 0:
            self._rescan_timer.start(seconds * 1000)
        else:
            self._rescan_timer.stop()

    # ------------------------------------------------------- empty states

    def _current_view(self):
        return self.feed if self._view == "feed" else self.grid

    def _show_empty_state(self, target=None):
        target = target or self.grid
        total = self.library.total_count()
        if not self.settings.get("paths"):
            self._empty_kind = "no_folders"
            target.show_empty(
                "folder-plus", "Build your library",
                "Add a folder with videos or music to get started.", "Add folder…",
            )
        elif self.scan_worker is not None and total == 0:
            self._empty_kind = "scanning"
            target.show_empty(
                "refresh", "Indexing your library…", self.scan_label.full_text() or "Starting scan…"
            )
        elif total == 0:
            self._empty_kind = "no_media"
            target.show_empty(
                "folder", "No media found",
                "None of your folders contain supported audio or video files.", "Open settings",
            )
        elif target is self.feed:
            self._empty_kind = "no_match"
            target.show_empty(
                "search", "Nothing matches",
                "No library items match the current search and filters.", "Clear filters",
            )
        else:
            self._empty_kind = "no_rolls"
            noun = "item" if total == 1 else "items"
            target.show_empty(
                "dice", "Ready when you are",
                f"{total:,} {noun} in your library. Press Roll or Ctrl+R.", "Roll",
            )

    def _on_empty_action(self):
        logger.info("Empty state action: %s", self._empty_kind)
        if self._empty_kind == "no_folders":
            self.add_folder()
        elif self._empty_kind == "no_media":
            self.open_settings("library")
        elif self._empty_kind == "no_rolls":
            self.randomize()
        elif self._empty_kind == "no_match":
            self.reset_filters()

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
        if self._view == "grid" and self.history.count() == 0 and not self.scan_worker:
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
            self._toast(f"Cannot create {folder}: {exc}", 6000)
            return
        if not QDesktopServices.openUrl(QUrl.fromLocalFile(folder)):
            logger.warning("QDesktopServices.openUrl failed for folder %s", folder)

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
            for view in (self.grid, self.feed):
                view.set_card_details(self.settings.get("card_details"))
        elif key == "rescan_interval_sec":
            self._setup_rescan_timer()
        elif key in ("custom_players", "default_player"):
            self._players_cache = None
        elif key in ("ffmpeg_path", "ffprobe_path"):
            self._refresh_codec_indicator()
        elif key == "paths":
            self._sync_roots()
            self._update_actions()
        elif key == "layout_memory":
            self._sync_layout_button()

    # ------------------------------------------------------------ helpers

    def _focus_search(self):
        self.search.setFocus()
        self.search.selectAll()

    def _escape(self):
        logger.debug("Escape pressed")
        view = self._current_view()
        if self.search.text():
            self.search.clear()
        elif self._filters_dirty():
            self.reset_filters()
        elif view.has_selection():
            view.clear_selection()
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
        self._save_feed()
        self.settings.set("win_geometry", bytes(self.saveGeometry().toBase64()).decode("ascii"))
        QApplication.instance().removeEventFilter(self)
        if self.scan_worker is not None:
            self.scan_worker.stop()
            self.scan_worker.wait(2000)
        self.thumbs.shutdown()
        super().closeEvent(event)
