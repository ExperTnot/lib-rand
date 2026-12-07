from PySide6.QtCore import QEasingCurve, QEvent, QPropertyAnimation, Qt, QTimer
from PySide6.QtWidgets import QGraphicsOpacityEffect, QLabel

MARGIN = 14
FADE_MS = 140
MAX_WIDTH = 520
MIN_WIDTH = 120
PAD_X = 14       # matches the #Toast padding in theme.py
HIDDEN_OPACITY = 0.01


class Toast(QLabel):
    """A short message floating at the bottom centre of ``parent``; fades away."""

    def __init__(self, parent, bottom_offset=lambda: 0):
        super().__init__(parent)
        self.setObjectName("Toast")
        self.setWordWrap(True)
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self._bottom_offset = bottom_offset
        self._effect = QGraphicsOpacityEffect(self)
        self.setGraphicsEffect(self._effect)
        self._anim = QPropertyAnimation(self._effect, b"opacity", self)
        self._anim.setDuration(FADE_MS)
        self._anim.setEasingCurve(QEasingCurve.Type.OutCubic)
        self._anim.finished.connect(self._on_faded)
        self._timer = QTimer(self)
        self._timer.setSingleShot(True)
        self._timer.timeout.connect(self._fade_out)
        self.hide()
        parent.installEventFilter(self)

    def show_message(self, text, ms=3000):
        self.setText(text)
        self._place()
        self.raise_()
        self.show()
        self._anim.stop()
        self._anim.setStartValue(self._effect.opacity() if self.isVisible() else 0.0)
        self._anim.setEndValue(1.0)
        self._anim.start()
        self._timer.start(max(800, int(ms)))

    def message(self):
        return self.text() if self.isVisible() else ""

    def _fade_out(self):
        self._anim.stop()
        self._anim.setStartValue(self._effect.opacity())
        self._anim.setEndValue(0.0)
        self._anim.start()

    def _on_faded(self):
        if self._effect.opacity() <= HIDDEN_OPACITY:
            self.hide()

    def _place(self):
        self.ensurePolished()
        parent = self.parentWidget()
        limit = min(MAX_WIDTH, parent.width() - 2 * MARGIN)
        natural = self.fontMetrics().horizontalAdvance(self.text()) + 2 * PAD_X + 4
        self.setFixedWidth(max(MIN_WIDTH, min(limit, natural)))
        self.setFixedHeight(self.heightForWidth(self.width()))
        x = (parent.width() - self.width()) // 2
        y = parent.height() - self._bottom_offset() - MARGIN - self.height()
        self.move(x, max(0, y))

    def eventFilter(self, _obj, event):
        if event.type() == QEvent.Type.Resize and self.isVisible():
            self._place()
        return False
