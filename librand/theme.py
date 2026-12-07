"""Theme engine: one QSS template rendered with a dark or light token palette.

API:
    apply_theme(app, theme)  theme in {"system", "dark", "light"}; sets Fusion palette, colour
                             scheme (title bar), stylesheet and generated image assets, then emits
                             ``notifier.changed``. "system" follows the OS live.
    current()                resolved theme name, "dark" or "light".
    color(role)              QColor of a palette token of the current theme (see PALETTES).
    notifier                 QObject; ``notifier.changed`` is emitted after every (re)application.
                             Connect to refresh icons (icons.icon(...)) and custom painting.
    make_app_icon()          QIcon of the application icon (accent square with a five-pip die).

Object names styled by the template (set via ``setObjectName``; plain QWidget containers need
``setAttribute(Qt.WA_StyledBackground, True)`` for the background/border to paint):
    #TopBar #BottomBar #EmptyState #Seg #CardHost #FeedHost
    QPushButton: #PrimaryButton #DangerButton #RollButton
    QToolButton: #IconButton #BarButton (32x32) #TextButton #NavLabel #SegButton #CaseButton
    QLineEdit#SearchField   QProgressBar#ScanLine (2 px)   QFrame#VSep
    QLabel: #MutedLabel #FaintLabel #HelpText #SectionTitle #PageTitle #CountLabel #EmptyTitle
            #EmptyText #Badge #NavStatic #Toast
    QFrame#Panel   QListWidget#SettingsNav
Media cards paint themselves (ui/media_card.py) from theme.color().
Progress bars are 8 px slim: call ``setTextVisible(False)``.
"""

import re
from pathlib import Path

from PySide6.QtCore import QObject, QPointF, QRectF, Qt, Signal
from PySide6.QtGui import (
    QColor,
    QIcon,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPalette,
    QPen,
    QPixmap,
)

from .settings import cache_dir

PALETTES = {  # shared with the web app's app.css tokens
    "dark": {
        "bg": "#111216", "bar": "#17181d", "surface": "#1c1e24", "card": "#23262e",
        "hover": "#2a2d36", "pressed": "#202228", "border": "#2a2d35", "borderStrong": "#3b3f4a",
        "text": "#e8e9ec", "muted": "#a2a7b3", "faint": "#8a90a0",
        "accent": "#6a9dff", "accentHover": "#82adff", "accentPress": "#5a8cf0",
        "accentSoft": "rgba(106,157,255,0.16)", "onAccent": "#ffffff",
        "accentFill": "#2f66d6", "accentFillHover": "#3a73e6", "accentFillPress": "#2858bd",
        "danger": "#ff7b7b", "warning": "#f0b44c", "success": "#4cc38a",
    },
    "light": {
        "bg": "#f3f4f7", "bar": "#ffffff", "surface": "#ffffff", "card": "#e9ebf0",
        "hover": "#eceef3", "pressed": "#e2e5ec", "border": "#e0e3e9", "borderStrong": "#c7ccd6",
        "text": "#1d2129", "muted": "#555c6b", "faint": "#6c7381",
        "accent": "#2459d8", "accentHover": "#2f66e6", "accentPress": "#1f4fc4",
        "accentSoft": "rgba(36,89,216,0.11)", "onAccent": "#ffffff",
        "accentFill": "#2459d8", "accentFillHover": "#2f66e6", "accentFillPress": "#1f4fc4",
        "danger": "#c03a3a", "warning": "#9c6a0a", "success": "#1f8755",
    },
}

ASSET_VERSION = 3

QSS = """
QWidget { color: $text; font-size: 13px; }
QMainWindow, QDialog { background-color: $bg; }
QWidget:disabled { color: $faint; }

QToolTip {
    background-color: $card; color: $text; border: 1px solid $borderStrong;
    padding: 4px 8px;
}

QMenuBar {
    background-color: $bar; border-bottom: 1px solid $border; padding: 2px 6px;
}
QMenuBar::item { background: transparent; padding: 4px 10px; border-radius: 6px; }
QMenuBar::item:selected { background-color: $hover; }
QMenuBar::item:pressed { background-color: $accentSoft; }

QMenu {
    background-color: $surface; border: 1px solid $borderStrong; border-radius: 8px;
    padding: 4px;
}
QMenu::item {
    padding: 6px 28px 6px 30px; border-radius: 6px; margin: 1px 0px; background: transparent;
}
QMenu::item:selected { background-color: $hover; }
QMenu::item:disabled { color: $faint; background: transparent; }
QMenu::icon { margin-left: 8px; }
QMenu::separator { height: 1px; background-color: $border; margin: 4px 8px; }
QMenu::indicator { width: 16px; height: 16px; left: 8px; }
QMenu::indicator:non-exclusive:checked { image: url($img_check_accent); }
QMenu::indicator:exclusive:checked { image: url($img_dot_accent); }
QMenu::right-arrow { image: url($img_right); width: 16px; height: 16px; margin-right: 6px; }

QLineEdit {
    background-color: $surface; border: 1px solid $borderStrong; border-radius: 6px;
    padding: 4px 8px; min-height: 20px; selection-background-color: $accent;
    selection-color: $onAccent;
}
QLineEdit:hover { border-color: $faint; }
QLineEdit:focus { border: 1px solid $accent; }
QLineEdit:disabled { background-color: $bg; border-color: $border; color: $faint; }
QLineEdit#SearchField {
    background-color: $bg; border: 1px solid $border; border-radius: 8px;
    min-height: 30px; max-height: 30px; padding: 0px 2px;
}
QLineEdit#SearchField:hover { border-color: $borderStrong; }
QLineEdit#SearchField:focus { border-color: $accent; }

QSpinBox, QDoubleSpinBox {
    background-color: $surface; border: 1px solid $borderStrong; border-radius: 6px;
    padding: 4px 22px 4px 8px; min-height: 20px; selection-background-color: $accent;
    selection-color: $onAccent;
}
QSpinBox:hover, QDoubleSpinBox:hover { border-color: $faint; }
QSpinBox:focus, QDoubleSpinBox:focus { border: 1px solid $accent; }
QSpinBox:disabled, QDoubleSpinBox:disabled { background-color: $bg; border-color: $border; }
QSpinBox::up-button, QDoubleSpinBox::up-button {
    subcontrol-origin: border; subcontrol-position: top right; width: 20px;
    border: none; border-top-right-radius: 5px; margin: 1px 1px 0px 0px;
}
QSpinBox::down-button, QDoubleSpinBox::down-button {
    subcontrol-origin: border; subcontrol-position: bottom right; width: 20px;
    border: none; border-bottom-right-radius: 5px; margin: 0px 1px 1px 0px;
}
QSpinBox::up-button:hover, QSpinBox::down-button:hover,
QDoubleSpinBox::up-button:hover, QDoubleSpinBox::down-button:hover { background-color: $hover; }
QSpinBox::up-arrow, QDoubleSpinBox::up-arrow { image: url($img_up); width: 16px; height: 16px; }
QSpinBox::down-arrow, QDoubleSpinBox::down-arrow {
    image: url($img_down); width: 16px; height: 16px;
}

QComboBox {
    background-color: $surface; border: 1px solid $borderStrong; border-radius: 6px;
    padding: 4px 28px 4px 8px; min-height: 20px;
}
QComboBox:hover { border-color: $faint; }
QComboBox:focus, QComboBox:on { border: 1px solid $accent; }
QComboBox:disabled { background-color: $bg; border-color: $border; }
QComboBox::drop-down {
    subcontrol-origin: padding; subcontrol-position: center right; width: 24px; border: none;
}
QComboBox::down-arrow { image: url($img_down); width: 16px; height: 16px; }
QComboBox QAbstractItemView {
    background-color: $surface; border: 1px solid $borderStrong; border-radius: 6px;
    padding: 4px; outline: 0; selection-background-color: $accentSoft; selection-color: $text;
}
QComboBox QAbstractItemView::item { min-height: 24px; padding: 0px 6px; border-radius: 4px; }
QComboBox QAbstractItemView::item:hover { background-color: $hover; }
QComboBox QAbstractItemView::item:selected { background-color: $accentSoft; }

QPushButton {
    background-color: $surface; border: 1px solid $borderStrong; border-radius: 6px;
    padding: 4px 14px; min-height: 20px;
}
QPushButton:hover { background-color: $hover; }
QPushButton:pressed { background-color: $pressed; }
QPushButton:default { border-color: $accent; }
QPushButton:disabled { color: $faint; background-color: $bg; border-color: $border; }
QPushButton#PrimaryButton {
    background-color: $accentFill; color: $onAccent; border: 1px solid $accentFill;
    font-weight: 600; padding: 4px 16px;
}
QPushButton#PrimaryButton:hover {
    background-color: $accentFillHover; border-color: $accentFillHover;
}
QPushButton#PrimaryButton:pressed {
    background-color: $accentFillPress; border-color: $accentFillPress;
}
QPushButton#PrimaryButton:disabled {
    background-color: $border; border-color: $border; color: $faint;
}
QPushButton#DangerButton {
    background-color: transparent; color: $danger; border: 1px solid transparent;
}
QPushButton#DangerButton:hover { border-color: $danger; background-color: transparent; }
QPushButton#DangerButton:pressed { background-color: $pressed; }
QPushButton#DangerButton:disabled { color: $faint; border-color: transparent; }

QToolButton {
    background-color: transparent; border: 1px solid transparent; border-radius: 6px;
    padding: 4px;
}
QToolButton:hover { background-color: $hover; }
QToolButton:pressed { background-color: $pressed; }
QToolButton:checked { background-color: $accentSoft; }
QToolButton:disabled { color: $faint; }
QToolButton::menu-indicator { image: none; width: 0px; }
QToolButton#IconButton {
    border: none; padding: 4px 6px; min-width: 16px; min-height: 20px;
}
QToolButton#BarButton {
    border: none; border-radius: 7px; padding: 0px; color: $muted;
    min-width: 32px; max-width: 32px; min-height: 32px; max-height: 32px;
}
QToolButton#BarButton:hover { background-color: $hover; }
QToolButton#TextButton, QToolButton#NavLabel {
    border: none; border-radius: 7px; padding: 0px 10px; color: $muted;
    min-height: 32px; max-height: 32px;
}
QToolButton#NavLabel { padding: 0px 6px; }
QToolButton#TextButton:hover, QToolButton#NavLabel:hover { background-color: $hover; color: $text; }
QToolButton#NavLabel:disabled { color: $faint; background: transparent; }
QLabel#NavStatic { color: $muted; padding: 0px 4px; background: transparent; }
QWidget#Seg { background-color: $bg; border: 1px solid $border; border-radius: 8px; }
QToolButton#SegButton {
    border: none; border-radius: 6px; padding: 0px 8px; color: $faint; font-weight: 600;
    min-height: 26px; max-height: 26px;
}
QToolButton#SegButton:hover { background-color: $hover; color: $muted; }
QToolButton#SegButton:checked { background-color: $card; color: $text; }
QToolButton#CaseButton {
    border: none; border-radius: 6px; padding: 0px 6px; color: $faint; font-weight: 650;
    font-size: 12px; min-height: 24px; max-height: 24px;
}
QToolButton#CaseButton:hover { background-color: $hover; color: $text; }
QToolButton#CaseButton:checked { background-color: $accentSoft; color: $accent; }
QPushButton#RollButton {
    background-color: $accentFill; color: $onAccent; border: none; border-radius: 8px;
    font-weight: 650; padding: 0px 14px 0px 11px; min-height: 32px; max-height: 32px;
}
QPushButton#RollButton:hover { background-color: $accentFillHover; }
QPushButton#RollButton:pressed { background-color: $accentFillPress; }
QPushButton#RollButton:disabled { background-color: $border; color: $faint; }
QFrame#VSep { background-color: $border; border: none; }
QProgressBar#ScanLine {
    background-color: transparent; border: none; border-radius: 0px;
    min-height: 2px; max-height: 2px;
}
QProgressBar#ScanLine::chunk { background-color: $accent; border-radius: 0px; }
QLabel#Toast {
    background-color: $card; color: $text; border: 1px solid $borderStrong; border-radius: 8px;
    padding: 8px 14px;
}

QCheckBox, QRadioButton { spacing: 8px; background: transparent; }
QCheckBox::indicator, QRadioButton::indicator { width: 16px; height: 16px; }
QCheckBox::indicator {
    border: 1px solid $borderStrong; border-radius: 4px; background-color: $surface;
}
QRadioButton::indicator {
    border: 1px solid $borderStrong; border-radius: 9px; background-color: $surface;
}
QCheckBox::indicator:hover, QRadioButton::indicator:hover { border-color: $accent; }
QCheckBox::indicator:checked {
    background-color: $accent; border-color: $accent; image: url($img_check);
}
QRadioButton::indicator:checked {
    background-color: $accent; border-color: $accent; image: url($img_dot);
}
QCheckBox::indicator:disabled, QRadioButton::indicator:disabled {
    background-color: $bg; border-color: $border;
}
QCheckBox::indicator:checked:disabled, QRadioButton::indicator:checked:disabled {
    background-color: $faint; border-color: $faint;
}

QSlider::groove:horizontal { height: 4px; background-color: $border; border-radius: 2px; }
QSlider::sub-page:horizontal { background-color: $accent; border-radius: 2px; }
QSlider::handle:horizontal {
    width: 14px; height: 14px; margin: -5px 0px; border-radius: 7px;
    background-color: $accent; border: 2px solid $surface;
}
QSlider::handle:horizontal:hover { background-color: $accentHover; }
QSlider::groove:horizontal:disabled { background-color: $border; }
QSlider::sub-page:horizontal:disabled { background-color: $faint; }
QSlider::handle:horizontal:disabled { background-color: $faint; }

QListWidget, QListView, QTreeView {
    background-color: $surface; border: 1px solid $border; border-radius: 8px; padding: 4px;
    outline: 0;
}
QListWidget::item { padding: 6px 8px; border-radius: 6px; }
QListWidget::item:hover { background-color: $hover; }
QListWidget::item:selected, QListWidget::item:selected:!active {
    background-color: $accentSoft; color: $text;
}
QListWidget#SettingsNav { background: transparent; border: none; padding: 0px; }
QListWidget#SettingsNav::item {
    padding: 8px 10px; min-height: 20px; border-radius: 6px; margin-bottom: 2px;
}
QListWidget#SettingsNav::item:selected, QListWidget#SettingsNav::item:selected:!active {
    background-color: $accentSoft; color: $accent;
}

QTableWidget, QTableView {
    background-color: $surface; alternate-background-color: $surface;
    border: 1px solid $border; border-radius: 8px; gridline-color: $border; outline: 0;
}
QTableWidget::item, QTableView::item { padding: 4px 8px; }
QTableWidget::item:selected, QTableView::item:selected {
    background-color: $accentSoft; color: $text;
}
QHeaderView { background: transparent; }
QHeaderView::section {
    background-color: $surface; color: $muted; border: none;
    border-bottom: 1px solid $border; padding: 6px 8px; font-weight: 600;
}
QTableCornerButton::section { background-color: $surface; border: none; }

QScrollBar:vertical { background: transparent; width: 10px; margin: 2px; }
QScrollBar::handle:vertical {
    background-color: $borderStrong; border-radius: 3px; min-height: 30px;
}
QScrollBar::handle:vertical:hover { background-color: $faint; }
QScrollBar:horizontal { background: transparent; height: 10px; margin: 2px; }
QScrollBar::handle:horizontal {
    background-color: $borderStrong; border-radius: 3px; min-width: 30px;
}
QScrollBar::handle:horizontal:hover { background-color: $faint; }
QScrollBar::add-line, QScrollBar::sub-line { width: 0px; height: 0px; background: none; }
QScrollBar::add-page, QScrollBar::sub-page { background: transparent; }
QScrollArea { border: none; background: transparent; }

QProgressBar {
    background-color: $border; border: none; border-radius: 4px;
    min-height: 8px; max-height: 8px; color: $muted;
}
QProgressBar::chunk { background-color: $accent; border-radius: 4px; }

QStatusBar { background-color: $surface; border-top: 1px solid $border; color: $muted; }
QStatusBar::item { border: none; }
QStatusBar QLabel { color: $muted; background: transparent; }

QTabWidget::pane { border: 1px solid $border; border-radius: 8px; top: -1px; }
QTabBar::tab {
    background: transparent; color: $muted; padding: 8px 16px; border-bottom: 2px solid transparent;
}
QTabBar::tab:hover { color: $text; }
QTabBar::tab:selected { color: $text; border-bottom: 2px solid $accent; }

QSplitter::handle { background-color: $border; }
QMessageBox QLabel { color: $text; background: transparent; }

#TopBar { background-color: $bar; border-bottom: 1px solid $border; }
#BottomBar { background-color: $bar; border-top: 1px solid $border; }
QWidget#CardHost, QWidget#FeedHost { background: transparent; }
QWidget#EmptyState { background: transparent; }

QLabel#MutedLabel { color: $muted; background: transparent; }
QLabel#FaintLabel { color: $faint; background: transparent; }
QLabel#HelpText { color: $muted; font-size: 12px; background: transparent; }
QLabel#SectionTitle { font-size: 13px; font-weight: 600; background: transparent; }
QLabel#PageTitle { font-size: 18px; font-weight: 600; background: transparent; }
QLabel#CountLabel { color: $faint; font-size: 12px; background: transparent; padding: 0px 2px; }
QLabel#EmptyTitle { font-size: 18px; font-weight: 600; background: transparent; }
QLabel#EmptyText { color: $muted; font-size: 13px; background: transparent; }
QLabel#Badge {
    color: $accent; background-color: $accentSoft; font-size: 11px; border-radius: 4px;
    padding: 1px 6px;
}

QFrame#Panel {
    background-color: $surface; border: 1px solid $border; border-radius: 8px;
}
"""

_state = {"requested": "dark", "resolved": "dark", "hooked": False, "applying": False}


class _Notifier(QObject):
    changed = Signal()


notifier = _Notifier()


def current():
    """Resolved theme name: "dark" or "light"."""
    return _state["resolved"]


def color(role):
    """QColor for palette token ``role`` (e.g. "accent", "muted") in the current theme."""
    return _qcolor(PALETTES[_state["resolved"]][role])


def _qcolor(value):
    m = re.match(r"rgba\((\d+),(\d+),(\d+),([\d.]+)\)", value)
    if m:
        r, g, b, a = m.groups()
        return QColor(int(r), int(g), int(b), round(float(a) * 255))
    return QColor(value)


# ---- generated image assets -------------------------------------------------------------

def _asset_dir():
    d = Path(cache_dir()) / "ui"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _draw_asset(kind, col, scale):
    px = 16 * scale
    pm = QPixmap(px, px)
    pm.fill(Qt.GlobalColor.transparent)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(scale, scale)
    pen = QPen(col, 1.8)
    pen.setCapStyle(Qt.PenCapStyle.RoundCap)
    pen.setJoinStyle(Qt.PenJoinStyle.RoundJoin)
    p.setPen(pen)
    path = QPainterPath()
    if kind in ("check", "check_accent"):
        path.moveTo(4, 8.4)
        path.lineTo(6.9, 11.2)
        path.lineTo(12, 5)
        p.drawPath(path)
    elif kind in ("dot", "dot_accent"):
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(col)
        p.drawEllipse(QPointF(8, 8), 3, 3)
    else:
        pts = {
            "down": [(4.5, 6.5), (8, 10), (11.5, 6.5)],
            "up": [(4.5, 9.5), (8, 6), (11.5, 9.5)],
            "right": [(6.5, 4.5), (10, 8), (6.5, 11.5)],
        }[kind]
        path.moveTo(*pts[0])
        for pt in pts[1:]:
            path.lineTo(*pt)
        p.drawPath(path)
    p.end()
    return pm


def _generate_assets(name):
    """Write name-keyed PNGs (1x + @2x) for the theme; returns {key: forward-slash path}."""
    pal = PALETTES[name]
    specs = {
        "check": ("#ffffff", None), "dot": ("#ffffff", None),
        "check_accent": (pal["accent"], "check"), "dot_accent": (pal["accent"], "dot"),
        "down": (pal["muted"], None), "up": (pal["muted"], None), "right": (pal["muted"], None),
    }
    d = _asset_dir()
    out = {}
    for key, (col, _) in specs.items():
        stem = f"{key}_{name}_v{ASSET_VERSION}"
        p1, p2 = d / (stem + ".png"), d / (stem + "@2x.png")
        if not (p1.is_file() and p2.is_file()):
            _draw_asset(key, QColor(col), 1).save(str(p1), "PNG")
            _draw_asset(key, QColor(col), 2).save(str(p2), "PNG")
        out["img_" + key] = p1.as_posix()
    return out


def _render_qss(name):
    values = dict(PALETTES[name])
    values.update(_generate_assets(name))
    return re.sub(r"\$(\w+)", lambda m: values.get(m.group(1), m.group(0)), QSS)


# ---- palette / scheme -------------------------------------------------------------------

def _make_palette(name):
    pal = PALETTES[name]
    c = {k: _qcolor(v) for k, v in pal.items()}
    P = QPalette
    qp = QPalette()
    roles = {
        P.ColorRole.Window: c["bg"], P.ColorRole.WindowText: c["text"],
        P.ColorRole.Base: c["surface"], P.ColorRole.AlternateBase: c["card"],
        P.ColorRole.Text: c["text"], P.ColorRole.Button: c["surface"],
        P.ColorRole.ButtonText: c["text"], P.ColorRole.Highlight: c["accent"],
        P.ColorRole.HighlightedText: c["onAccent"], P.ColorRole.ToolTipBase: c["card"],
        P.ColorRole.ToolTipText: c["text"], P.ColorRole.PlaceholderText: c["faint"],
        P.ColorRole.Link: c["accent"], P.ColorRole.LinkVisited: c["accentPress"],
        P.ColorRole.BrightText: c["onAccent"], P.ColorRole.Light: c["hover"],
        P.ColorRole.Midlight: c["hover"], P.ColorRole.Mid: c["border"],
        P.ColorRole.Dark: c["borderStrong"], P.ColorRole.Shadow: QColor(0, 0, 0),
    }
    for role, col in roles.items():
        qp.setColor(P.ColorGroup.All, role, col)
    for role in (P.ColorRole.WindowText, P.ColorRole.Text, P.ColorRole.ButtonText):
        qp.setColor(P.ColorGroup.Disabled, role, c["faint"])
    qp.setColor(P.ColorGroup.Disabled, P.ColorRole.Highlight, c["borderStrong"])
    qp.setColor(P.ColorGroup.Disabled, P.ColorRole.HighlightedText, c["faint"])
    qp.setColor(P.ColorGroup.Disabled, P.ColorRole.Button, c["bg"])
    return qp


def _on_scheme_changed(app):
    if _state["requested"] == "system" and not _state["applying"]:
        apply_theme(app, "system")


def apply_theme(app, theme):
    """Apply "system", "dark" or "light" to the whole application and emit notifier.changed."""
    if theme not in ("system", "dark", "light"):
        theme = "dark"
    _state["requested"] = theme
    _state["applying"] = True
    try:
        hints = app.styleHints()
        can_set = hasattr(hints, "setColorScheme")
        if theme == "system":
            if can_set:
                hints.setColorScheme(Qt.ColorScheme.Unknown)
            resolved = "light" if hints.colorScheme() == Qt.ColorScheme.Light else "dark"
        else:
            resolved = theme
            if can_set:
                hints.setColorScheme(
                    Qt.ColorScheme.Dark if theme == "dark" else Qt.ColorScheme.Light)
        _state["resolved"] = resolved
        app.setPalette(_make_palette(resolved))
        app.setStyleSheet(_render_qss(resolved))
    finally:
        _state["applying"] = False
    if not _state["hooked"]:
        _state["hooked"] = True
        app.styleHints().colorSchemeChanged.connect(lambda *_: _on_scheme_changed(app))
    notifier.changed.emit()


# ---- app icon ---------------------------------------------------------------------------

def _draw_app_icon(size):
    pm = QPixmap(size, size)
    pm.fill(Qt.GlobalColor.transparent)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(size / 64.0, size / 64.0)
    grad = QLinearGradient(0, 0, 0, 64)
    grad.setColorAt(0, QColor("#6a9dff"))
    grad.setColorAt(1, QColor("#3d77e6"))
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(grad)
    p.drawRoundedRect(QRectF(2, 2, 60, 60), 14, 14)
    p.setBrush(QColor("white"))
    p.drawRoundedRect(QRectF(13, 13, 38, 38), 9, 9)
    p.setBrush(QColor("#3d77e6"))
    for x, y in ((21, 21), (43, 21), (32, 32), (21, 43), (43, 43)):
        p.drawEllipse(QPointF(x, y), 4, 4)
    p.end()
    return pm


def make_app_icon():
    """Application icon: accent rounded square with a white die showing five pips."""
    ic = QIcon()
    for size in (16, 24, 32, 48, 64, 128, 256):
        ic.addPixmap(_draw_app_icon(size))
    return ic
