"""Vector icon set drawn with QPainter strokes on a 16x16 grid.

Public API:
    icon(name, role="text", size=16) -> QIcon
        Cached. Contains pixmaps at 1x, 2x and 3x of ``size`` (crisp at any DPR) for the Normal
        mode plus a dimmed Disabled mode. ``role`` is a theme token name ("text", "muted",
        "faint", "accent", "onAccent", "danger", "warning", "success", ...), a QColor, or a
        "#rrggbb" string. Token roles follow the current theme; the cache is cleared whenever
        ``theme.notifier.changed`` fires, so connect to it and call ``setIcon`` again.
    pixmap(name, role="text", size=16, dpr=1.0) -> QPixmap
        Same drawing as a device-pixel-ratio aware pixmap (physical size ``ceil(size * dpr)``).

Names: search, case, dice, grid, chevron-left, chevron-right, chevron-down, info, play, folder,
folder-plus, copy, trash, settings, refresh, video, audio, close, check, warning, plus, edit,
history, image, external, keyboard, sliders, chevron-up, more, feed.
"""

import math

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QIcon, QPainter, QPainterPath, QPen, QPixmap

from . import theme

STROKE = 1.6
SMALL_ICON = 14
_cache = {}


def _poly(pts, close=False):
    path = QPainterPath()
    path.moveTo(*pts[0])
    for pt in pts[1:]:
        path.lineTo(*pt)
    if close:
        path.closeSubpath()
    return path


def _fill(p):
    p.setBrush(p.pen().color())


def _nofill(p):
    p.setBrush(Qt.BrushStyle.NoBrush)


def _dot(p, x, y, r=1.0):
    pen = p.pen()
    p.setBrush(pen.color())
    p.setPen(Qt.PenStyle.NoPen)
    p.drawEllipse(QPointF(x, y), r, r)
    p.setPen(pen)
    _nofill(p)


def _arc_arrow(p, start, span):
    """Circular arc (centre 8,8 r 5.5) with an arrow head at its end."""
    c, r = 8.0, 5.5
    p.drawArc(QRectF(c - r, c - r, 2 * r, 2 * r), int(start * 16), int(span * 16))
    a = math.radians(start + span)
    ex, ey = c + r * math.cos(a), c - r * math.sin(a)
    tx, ty = -math.sin(a), -math.cos(a)  # tangent for increasing angle (screen coords)
    if span < 0:
        tx, ty = -tx, -ty
    back = math.atan2(-ty, -tx)
    pts = []
    for d in (0.75, -0.75):
        pts.append((ex + 3.2 * math.cos(back + d), ey + 3.2 * math.sin(back + d)))
    p.drawPath(_poly([pts[0], (ex, ey), pts[1]]))


def _search(p):
    p.drawEllipse(QPointF(7, 7), 4.7, 4.7)
    p.drawLine(QPointF(10.6, 10.6), QPointF(14, 14))


def _case(p):
    p.drawPath(_poly([(1.3, 12.5), (5.3, 3.3), (9.3, 12.5)]))
    p.drawLine(QPointF(2.9, 9.6), QPointF(7.7, 9.6))
    p.drawEllipse(QPointF(11.6, 10.4), 2.0, 2.0)
    p.drawLine(QPointF(13.6, 8.4), QPointF(13.6, 12.5))


def _dice(p):
    p.drawRoundedRect(QRectF(2, 2, 12, 12), 3, 3)
    for x, y in ((5.4, 5.4), (10.6, 5.4), (8, 8), (5.4, 10.6), (10.6, 10.6)):
        _dot(p, x, y, 1.0)


def _grid(p):
    for x in (2.2, 9.0):
        for y in (2.2, 9.0):
            p.drawRoundedRect(QRectF(x, y, 4.8, 4.8), 1.2, 1.2)


def _chev_l(p):
    p.drawPath(_poly([(10, 3.5), (5.5, 8), (10, 12.5)]))


def _chev_r(p):
    p.drawPath(_poly([(6, 3.5), (10.5, 8), (6, 12.5)]))


def _chev_d(p):
    p.drawPath(_poly([(3.5, 6), (8, 10.5), (12.5, 6)]))


def _info(p):
    p.drawEllipse(QPointF(8, 8), 6.2, 6.2)
    p.drawLine(QPointF(8, 7.4), QPointF(8, 11))
    _dot(p, 8, 5.1, 0.55)


def _play(p):
    _fill(p)
    p.drawPath(_poly([(5, 3.4), (12.2, 8), (5, 12.6)], True))
    _nofill(p)


def _folder_path():
    path = QPainterPath()
    path.moveTo(1.8, 4.2)
    path.quadTo(1.8, 3, 3, 3)
    path.lineTo(6, 3)
    path.lineTo(7.6, 4.8)
    path.lineTo(13, 4.8)
    path.quadTo(14.2, 4.8, 14.2, 6)
    path.lineTo(14.2, 11.8)
    path.quadTo(14.2, 13, 13, 13)
    path.lineTo(3, 13)
    path.quadTo(1.8, 13, 1.8, 11.8)
    path.closeSubpath()
    return path


def _folder(p):
    p.drawPath(_folder_path())


def _folder_plus(p):
    p.drawPath(_folder_path())
    p.drawLine(QPointF(8, 7.2), QPointF(8, 10.8))
    p.drawLine(QPointF(6.2, 9), QPointF(9.8, 9))


def _copy(p):
    p.drawRoundedRect(QRectF(5.6, 5.6, 8, 8), 2, 2)
    p.drawPath(_poly([(3.8, 10.4), (3.2, 10.4), (2.4, 9.6), (2.4, 3.4), (3.4, 2.4), (9.6, 2.4),
                      (10.4, 3.2), (10.4, 3.8)]))


def _trash(p):
    p.drawLine(QPointF(2.5, 4.2), QPointF(13.5, 4.2))
    p.drawPath(_poly([(6, 4.2), (6, 2.6), (10, 2.6), (10, 4.2)]))
    p.drawPath(_poly([(3.9, 4.2), (4.6, 13.2), (11.4, 13.2), (12.1, 4.2)]))
    p.drawLine(QPointF(6.7, 6.8), QPointF(6.7, 10.6))
    p.drawLine(QPointF(9.3, 6.8), QPointF(9.3, 10.6))


def _settings(p):
    pts = []
    n = 8
    for i in range(n):
        base = 2 * math.pi * i / n
        w = math.pi / n
        for ang, rad in ((base - w * 0.75, 5.2), (base - w * 0.4, 6.9),
                         (base + w * 0.4, 6.9), (base + w * 0.75, 5.2)):
            pts.append((8 + rad * math.cos(ang), 8 + rad * math.sin(ang)))
    p.drawPath(_poly(pts, True))
    p.drawEllipse(QPointF(8, 8), 2.2, 2.2)


def _refresh(p):
    _arc_arrow(p, 60, 270)


def _history(p):
    p.save()
    p.translate(16, 0)
    p.scale(-1, 1)
    _arc_arrow(p, 60, 270)
    p.restore()
    p.drawPath(_poly([(8, 5.2), (8, 8), (10, 9.4)]))


def _video(p):
    p.drawRoundedRect(QRectF(2, 3, 12, 10), 2, 2)
    p.drawLine(QPointF(5.6, 3), QPointF(5.6, 13))
    p.drawLine(QPointF(10.4, 3), QPointF(10.4, 13))
    for y in (6.2, 9.8):
        p.drawLine(QPointF(2, y), QPointF(5.6, y))
        p.drawLine(QPointF(10.4, y), QPointF(14, y))


def _audio(p):
    p.drawPath(_poly([(7.2, 11.2), (7.2, 2.8)]))
    path = QPainterPath()
    path.moveTo(7.2, 2.8)
    path.cubicTo(8.5, 5.4, 12.2, 4.8, 12.2, 8.2)
    p.drawPath(path)
    _fill(p)
    p.save()
    p.translate(5.0, 11.4)
    p.rotate(-20)
    p.drawEllipse(QPointF(0, 0), 2.4, 1.8)
    p.restore()
    _nofill(p)


def _close(p):
    p.drawLine(QPointF(3.8, 3.8), QPointF(12.2, 12.2))
    p.drawLine(QPointF(12.2, 3.8), QPointF(3.8, 12.2))


def _check(p):
    p.drawPath(_poly([(3, 8.4), (6.6, 12), (13, 4.4)]))


def _warning(p):
    p.drawPath(_poly([(8, 2.4), (14.2, 13), (1.8, 13)], True))
    p.drawLine(QPointF(8, 6.6), QPointF(8, 9.6))
    _dot(p, 8, 11.3, 0.55)


def _plus(p):
    p.drawLine(QPointF(8, 3), QPointF(8, 13))
    p.drawLine(QPointF(3, 8), QPointF(13, 8))


def _edit(p):
    p.drawPath(_poly([(2.8, 13.2), (3.3, 10), (10.8, 2.5), (13.5, 5.2), (6, 12.7)], True))
    p.drawLine(QPointF(9.2, 4.1), QPointF(11.9, 6.8))


def _image(p):
    p.drawRoundedRect(QRectF(2, 2.8, 12, 10.4), 2, 2)
    p.drawEllipse(QPointF(5.7, 6.2), 1.2, 1.2)
    p.drawPath(_poly([(2.4, 11.6), (6.2, 8.4), (8.6, 10.4), (10.4, 8.6), (13.6, 11.6)]))


def _external(p):
    p.drawPath(_poly([(6.6, 3.4), (3.6, 3.4), (2.6, 4.4), (2.6, 12.4), (3.6, 13.4), (11.6, 13.4),
                      (12.6, 12.4), (12.6, 9.4)]))
    p.drawPath(_poly([(9.4, 2.6), (13.4, 2.6), (13.4, 6.6)]))
    p.drawLine(QPointF(13.2, 2.8), QPointF(7.2, 8.8))


def _keyboard(p):
    p.drawRoundedRect(QRectF(1.6, 3.8, 12.8, 8.6), 2, 2)
    for x in (4.4, 6.9, 9.4, 11.9):
        _dot(p, x, 6.6, 0.45)
    for x in (5.6, 8.1, 10.6):
        _dot(p, x, 8.8, 0.45)
    p.drawLine(QPointF(5.2, 10.6), QPointF(10.8, 10.6))


def _sliders(p):
    for y, kx in ((4, 10.5), (8, 5.5), (12, 11)):
        p.drawLine(QPointF(2, y), QPointF(14, y))
        _dot(p, kx, y, 1.9)


def _chev_u(p):
    p.drawPath(_poly([(3.5, 10), (8, 5.5), (12.5, 10)]))


def _more(p):
    for x in (3.6, 8, 12.4):
        _dot(p, x, 8, 1.25)


def _feed(p):
    """Masonry: two columns of cards with different heights."""
    cards = ((2.2, 2.2, 5.2, 7), (2.2, 11.2, 5.2, 2.6), (8.6, 2.2, 5.2, 3.6), (8.6, 7.8, 5.2, 6))
    for rect in cards:
        p.drawRoundedRect(QRectF(*rect), 1.2, 1.2)


_DRAW = {
    "chevron-up": _chev_u, "more": _more, "feed": _feed,
    "search": _search, "case": _case, "dice": _dice, "grid": _grid,
    "chevron-left": _chev_l, "chevron-right": _chev_r, "chevron-down": _chev_d,
    "info": _info, "play": _play, "folder": _folder, "folder-plus": _folder_plus,
    "copy": _copy, "trash": _trash, "settings": _settings, "refresh": _refresh,
    "video": _video, "audio": _audio, "close": _close, "check": _check,
    "warning": _warning, "plus": _plus, "edit": _edit, "history": _history,
    "image": _image, "external": _external, "keyboard": _keyboard, "sliders": _sliders,
}

NAMES = tuple(_DRAW)


def _resolve(role):
    if isinstance(role, QColor):
        return QColor(role)
    if isinstance(role, str) and role.startswith("#"):
        return QColor(role)
    return theme.color(role)


def _render(name, color, size, scale):
    px = max(1, math.ceil(size * scale))
    pm = QPixmap(px, px)
    pm.fill(Qt.GlobalColor.transparent)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(px / 16.0, px / 16.0)
    # keep a hairline minimum so tiny icons stay legible
    pen = QPen(color, max(STROKE, 16.0 / size * 0.9) if size < SMALL_ICON else STROKE)
    pen.setCapStyle(Qt.PenCapStyle.RoundCap)
    pen.setJoinStyle(Qt.PenJoinStyle.RoundJoin)
    p.setPen(pen)
    p.setBrush(Qt.BrushStyle.NoBrush)
    _DRAW[name](p)
    p.end()
    return pm


def pixmap(name, role="text", size=16, dpr=1.0):
    """Icon as a QPixmap of logical ``size`` px, rendered at ``size * dpr`` physical pixels."""
    if name not in _DRAW:
        raise KeyError(f"unknown icon {name!r}")
    pm = _render(name, _resolve(role), size, dpr)
    pm.setDevicePixelRatio(dpr)
    return pm


def icon(name, role="text", size=16):
    """Cached QIcon (1x/2x/3x pixmaps; dimmed Disabled mode). See module docstring."""
    if name not in _DRAW:
        raise KeyError(f"unknown icon {name!r}")
    color = _resolve(role)
    key = (name, color.rgba(), size, theme.current())
    ic = _cache.get(key)
    if ic is None:
        ic = QIcon()
        dim = QColor(color)
        dim.setAlphaF(color.alphaF() * 0.4)
        for scale in (1, 2, 3):
            ic.addPixmap(_render(name, color, size, scale), QIcon.Mode.Normal)
            ic.addPixmap(_render(name, dim, size, scale), QIcon.Mode.Disabled)
        _cache[key] = ic
    return ic


def _clear_cache():
    _cache.clear()


theme.notifier.changed.connect(_clear_cache)
