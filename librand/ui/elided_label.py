from PySide6.QtCore import Qt
from PySide6.QtGui import QFontMetrics
from PySide6.QtWidgets import QLabel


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


def _fit_prefix(text, fm, width):
    lo, hi = 0, len(text)
    best = ""
    while lo <= hi:
        mid = (lo + hi) // 2
        candidate = text[:mid].rstrip()
        if fm.horizontalAdvance(candidate) <= width:
            best = candidate
            lo = mid + 1
        else:
            hi = mid - 1
    return best


def wrap_elided(text, fm, width, max_lines):
    """Greedy word wrap over up to max_lines; splits long words at character
    level to fill lines fully and ellipsizes whatever remains."""
    if width < 24 or not text:
        return text
    space_w = fm.horizontalAdvance(" ")
    min_char_w = max(1, fm.horizontalAdvance("n"))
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
            remaining = width - fm.horizontalAdvance(line) - space_w
            piece = _fit_prefix(tokens[i], fm, remaining) if remaining >= min_char_w else ""
            if piece and len(piece) < len(tokens[i]):
                line = line + " " + piece
                tokens[i] = tokens[i][len(piece):]
                i += 1
            break
        lines.append(line)
    if i < n and lines:
        rest = " ".join(tokens[i:])
        lines[-1] = fm.elidedText(
            lines[-1] + " " + rest, Qt.TextElideMode.ElideRight, width
        )
    return "\n".join(lines)


class ElidedLabel(QLabel):
    """Single- or multi-line label that keeps itself fitted to its width."""

    def __init__(self, text="", max_lines=1, parent=None):
        super().__init__(parent)
        self._full = text
        self._max_lines = max(1, int(max_lines))
        self.setAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignTop)
        self.setText(text)

    def line_height(self):
        return QFontMetrics(self.font()).height() * self._max_lines + 2

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._reflow()

    def _reflow(self):
        fm = QFontMetrics(self.font())
        width = max(10, self.width())
        if self._max_lines == 1:
            shown = fm.elidedText(self._full, Qt.TextElideMode.ElideMiddle, width)
        else:
            shown = wrap_elided(self._full, fm, width, self._max_lines)
        self.setText(shown)
