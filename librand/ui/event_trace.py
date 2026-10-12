import logging
import time

from PySide6.QtCore import QEvent, QObject, Qt
from PySide6.QtWidgets import QAbstractButton, QWidget

logger = logging.getLogger("librand.ui.events")

_T = QEvent.Type
_MOUSE = frozenset({_T.MouseButtonPress, _T.MouseButtonRelease, _T.MouseButtonDblClick})
_DRAG = frozenset({_T.DragEnter, _T.DragMove, _T.DragLeave, _T.Drop})
_WINDOW = frozenset({_T.Show, _T.Hide, _T.Close, _T.WindowActivate, _T.WindowDeactivate})
_INTERESTING = _MOUSE | _DRAG | _WINDOW | frozenset(
    {_T.KeyPress, _T.Wheel, _T.FocusIn, _T.ContextMenu}
)

_MODIFIER_KEYS = frozenset(
    {Qt.Key.Key_Control, Qt.Key.Key_Shift, Qt.Key.Key_Alt, Qt.Key.Key_Meta}
)

DRAG_MOVE_INTERVAL_MS = 250
WHEEL_INTERVAL_MS = 200


def describe_widget(widget):
    text = ""
    if isinstance(widget, QAbstractButton):
        text = widget.text()
    if not text:
        text = widget.windowTitle() if widget.isWindow() else ""
    if not text:
        tip = widget.toolTip()
        text = tip.splitlines()[0] if tip else ""
    name = widget.objectName()
    desc = type(widget).__name__
    if name:
        desc += "#" + name
    if text:
        desc += " '" + text[:60].replace("\n", " ") + "'"
    return desc


class EventTracer(QObject):
    def __init__(self, parent=None):
        super().__init__(parent)
        self._last_key = None
        self._last_drag_move = -10_000
        self._last_wheel = -10_000

    def _duplicate(self, event):
        # the same physical event is re-delivered to each ancestor while propagating
        key = (int(event.type()), event.timestamp())
        if event.timestamp() and key == self._last_key:
            return True
        self._last_key = key
        return False

    def eventFilter(self, obj, event):
        etype = event.type()
        if etype not in _INTERESTING or not logger.isEnabledFor(logging.DEBUG):
            return False
        if isinstance(obj, QWidget):
            try:
                self._trace(obj, event, etype)
            except Exception:
                logger.debug("event trace failed", exc_info=True)
        return False

    def _trace(self, obj, event, etype):
        where = describe_widget(obj)
        if etype in _WINDOW:
            if obj.isWindow():
                logger.debug("%s: %s", etype.name, where)
        elif etype in _MOUSE:
            self._mouse(event, etype, where)
        elif etype in _DRAG:
            self._drag(event, etype, where)
        elif etype == _T.KeyPress:
            self._key(event, where)
        elif etype == _T.Wheel:
            self._wheel(event, where)
        elif etype == _T.FocusIn:
            logger.debug("FocusIn %s", where)
        elif etype == _T.ContextMenu and not self._duplicate(event):
            pos = event.globalPos()
            logger.debug("ContextMenu at global (%d,%d) on %s", pos.x(), pos.y(), where)

    def _mouse(self, event, etype, where):
        if self._duplicate(event):
            return
        pos = event.position().toPoint()
        logger.debug("%s %s at (%d,%d) on %s", etype.name, event.button().name,
                     pos.x(), pos.y(), where)

    def _key(self, event, where):
        if event.isAutoRepeat() or event.key() in _MODIFIER_KEYS or self._duplicate(event):
            return
        mods = event.modifiers().name if event.modifiers() else "NoModifier"
        key = Qt.Key(event.key()).name if event.key() in Qt.Key else event.key()
        logger.debug("KeyPress %s mods=%s text=%r on %s", key, mods, event.text(), where)

    def _wheel(self, event, where):
        stamp = event.timestamp()
        if stamp - self._last_wheel < WHEEL_INTERVAL_MS or self._duplicate(event):
            return
        self._last_wheel = stamp
        logger.debug("Wheel dy=%d on %s", event.angleDelta().y(), where)

    def _drag(self, event, etype, where):
        if etype == _T.DragLeave:
            logger.debug("DragLeave on %s", where)
            return
        if etype == _T.DragMove:
            stamp = time.monotonic() * 1000
            if stamp - self._last_drag_move < DRAG_MOVE_INTERVAL_MS:
                return
            self._last_drag_move = stamp
        pos = event.position().toPoint()
        logger.debug("%s at (%d,%d) on %s formats=%s", etype.name, pos.x(), pos.y(), where,
                     event.mimeData().formats())
