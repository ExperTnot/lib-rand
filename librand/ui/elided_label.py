from PySide6.QtCore import QEvent, Qt
from PySide6.QtGui import QFontMetrics
from PySide6.QtWidgets import QLabel, QSizePolicy

MIN_WRAP_WIDTH = 24


def _split_word(word, fm, width):
    pieces = []
    cur = ""
    for ch in word:
        if cur and fm.horizontalAdvance(cur + ch) > width:
            pieces.append(cur)
            cur = ch
        else:
            cur += ch
    if cur:
        pieces.append(cur)
    return pieces


def wrap_elided(text, fm, width, max_lines):
    """Greedy word wrap over up to max_lines; words longer than a line are split at character
    level and whatever does not fit is ellipsized on the last line."""
    if not text:
        return text
    if width < MIN_WRAP_WIDTH:
        return fm.elidedText(text, Qt.TextElideMode.ElideRight, max(width, 1))
    tokens = []
    for word in text.split():
        if fm.horizontalAdvance(word) > width:
            tokens.extend(_split_word(word, fm, width))
        else:
            tokens.append(word)

    lines = []
    i = 0
    n = len(tokens)
    while i < n and len(lines) < max_lines:
        line = tokens[i]
        i += 1
        while i < n:
            candidate = line + " " + tokens[i]
            if fm.horizontalAdvance(candidate) <= width:
                line = candidate
                i += 1
                continue
            break
        lines.append(line)
    if i < n and lines:
        rest = " ".join(tokens[i:])
        lines[-1] = fm.elidedText(
            lines[-1] + " " + rest, Qt.TextElideMode.ElideRight, width
        )
    return "\n".join(lines)


class ElidedLabel(QLabel):
    """Single- or multi-line label that keeps itself fitted to its width.

    Text is laid out against the label's contents rect (so padding/margins from the style are
    respected) and anything that does not fit ends in an ellipsis, never a hard cut.
    """

    def __init__(self, text="", max_lines=1, elide=Qt.TextElideMode.ElideRight, fit=False,
                 parent=None):
        super().__init__(parent)
        self._full = text
        self._max_lines = max(1, int(max_lines))
        self._elide = elide
        self._fit = fit
        self._shown_key = None
        self.setAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignTop)
        self.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Fixed)
        self.setMinimumWidth(0)
        super().setText(text)
        self.setFixedHeight(self.line_height())

    def full_text(self):
        return self._full

    def set_full_text(self, text):
        self._full = text
        self._reflow()

    def set_max_lines(self, lines):
        lines = max(1, int(lines))
        if lines != self._max_lines:
            self._max_lines = lines
            self.setFixedHeight(self.line_height())
            self._reflow()

    def line_height(self, lines=None):
        m = self.contentsMargins()
        lines = self._max_lines if lines is None else lines
        return QFontMetrics(self.font()).height() * lines + 2 + m.top() + m.bottom()

    def changeEvent(self, event):
        super().changeEvent(event)
        if event.type() in (QEvent.Type.FontChange, QEvent.Type.StyleChange):
            self.setFixedHeight(self.line_height())
            self._reflow()

    def showEvent(self, event):
        super().showEvent(event)
        self._reflow()

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._reflow()

    def _reflow(self):
        fm = QFontMetrics(self.font())
        width = max(10, self.contentsRect().width() - 1)
        key = (self._full, width, self._max_lines, fm.height(), self.font().key())
        if key == self._shown_key:
            return
        self._shown_key = key
        if self._max_lines == 1:
            shown = fm.elidedText(self._full, self._elide, width)
        else:
            shown = wrap_elided(self._full, fm, width, self._max_lines)
        super().setText(shown)
        if self._fit:
            self.setFixedHeight(self.line_height(shown.count("\n") + 1 if shown else 1))
