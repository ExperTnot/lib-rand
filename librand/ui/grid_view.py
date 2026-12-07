import logging

from PySide6.QtCore import QPoint, Qt, Signal
from PySide6.QtWidgets import (
    QLabel,
    QPushButton,
    QScrollArea,
    QStackedLayout,
    QVBoxLayout,
    QWidget,
)

from .. import icons, theme
from .layout_math import fit_grid
from .media_card import RING, MediaCard

logger = logging.getLogger(__name__)

EMPTY_ICON_SIZE = 48
GAP = 6          # visible gap between thumbnails (the ring margins share it)
PAD = 8          # around the grid


class EmptyState(QWidget):
    """Centered icon + title + text + optional primary action."""

    action_clicked = Signal()

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setObjectName("EmptyState")
        self.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        self._icon_name = "dice"
        lay = QVBoxLayout(self)
        lay.setContentsMargins(24, 24, 24, 24)
        lay.setSpacing(8)
        lay.addStretch(1)
        self._icon = QLabel()
        self._icon.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._title = QLabel()
        self._title.setObjectName("EmptyTitle")
        self._title.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._text = QLabel()
        self._text.setObjectName("EmptyText")
        self._text.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._text.setWordWrap(True)
        self._text.setFixedWidth(380)
        self._button = QPushButton()
        self._button.setObjectName("PrimaryButton")
        self._button.setMinimumWidth(140)
        self._button.clicked.connect(self.action_clicked.emit)
        lay.addWidget(self._icon, 0, Qt.AlignmentFlag.AlignHCenter)
        lay.addSpacing(4)
        lay.addWidget(self._title, 0, Qt.AlignmentFlag.AlignHCenter)
        lay.addWidget(self._text, 0, Qt.AlignmentFlag.AlignHCenter)
        lay.addSpacing(8)
        lay.addWidget(self._button, 0, Qt.AlignmentFlag.AlignHCenter)
        lay.addStretch(2)
        theme.notifier.changed.connect(self._refresh_icon)

    def set_content(self, icon_name, title, text, button=None):
        self._icon_name = icon_name
        self._title.setText(title)
        self._text.setText(text)
        self._button.setText(button or "")
        self._button.setVisible(bool(button))
        self._refresh_icon()

    def set_text(self, text):
        self._text.setText(text)

    def _refresh_icon(self):
        ratio = self.devicePixelRatioF()
        self._icon.setPixmap(icons.pixmap(self._icon_name, "faint", EMPTY_ICON_SIZE, ratio))


class ViewScroll(QScrollArea):
    """Scroll area with manually sized content; tells the view when the viewport resizes."""

    def __init__(self, on_resize):
        super().__init__()
        self._on_resize = on_resize
        self.setWidgetResizable(False)
        self.setFrameShape(QScrollArea.Shape.NoFrame)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._on_resize()


def scrollbar_width(scroll):
    return scroll.verticalScrollBar().sizeHint().width()


class GridView(QWidget):
    """The cards of one roll page: 16:9, fitted to the window, turned on their side in a
    tall window when that makes them bigger (same order). Scrolls only when the window is
    too small for the smallest card size."""

    card_activated = Signal(object)
    card_menu_requested = Signal(object, object)
    card_picked = Signal(object)
    copy_requested = Signal(object)
    empty_action = Signal()

    def __init__(self, thumb_manager, parent=None, folder_of=None):
        super().__init__(parent)
        self._thumbs = thumb_manager
        self._folder_of = folder_of or (lambda _path: "")
        self._rows = 2
        self._cols = 3
        self._shown_cols = 3
        self._pool = []
        self._cards = []
        self._token_cards = {}
        self._selected = -1
        self._details = "hover"
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)

        self._stack = QStackedLayout(self)
        self._scroll = ViewScroll(self._relayout)
        self._host = QWidget()
        self._host.setObjectName("CardHost")
        self._scroll.setWidget(self._host)

        self.empty = EmptyState()
        self.empty.action_clicked.connect(self.empty_action.emit)

        self._stack.addWidget(self._scroll)
        self._stack.addWidget(self.empty)
        self._stack.setCurrentIndex(1)

        thumb_manager.ready.connect(self._on_thumb_ready)

    # ------------------------------------------------------------ layout

    def layout_size(self):
        return self._rows, self._cols

    def capacity(self):
        return self._rows * self._cols

    def set_layout(self, rows, cols):
        logger.debug("set_layout %sx%s", rows, cols)
        self._rows, self._cols = int(rows), int(cols)
        self._relayout()

    def show_empty(self, icon_name, title, text, button=None):
        self.clear_cards()
        self.empty.set_content(icon_name, title, text, button)
        self._stack.setCurrentIndex(1)

    def set_empty_text(self, text):
        self.empty.set_text(text)

    def show_items(self, items):
        logger.debug("show_items: %d item(s), layout %dx%d", len(items), self._rows, self._cols)
        self._thumbs.cancel_pending()
        self._token_cards.clear()
        self._selected = -1
        if not items:
            self.clear_cards()
            self._stack.setCurrentIndex(1)
            return
        self._stack.setCurrentIndex(0)

        while len(self._pool) < len(items):
            card = MediaCard(self._host)
            card.set_details_mode(self._details)
            card.activated.connect(self.card_activated.emit)
            card.menu_requested.connect(self._on_card_menu)
            card.picked.connect(self._on_card_picked)
            self._pool.append(card)
        self._cards = self._pool[:len(items)]
        for card in self._pool[len(items):]:
            card.hide()
        for card, item in zip(self._cards, items, strict=True):
            card.set_item(item, self._folder_of(item.path))
            self._token_cards[card.token] = card
        self._relayout()
        for card in self._cards:
            card.show()
        for card in self._cards:
            self._thumbs.request(card.token, card.item, self._thumbs.thumb_width_cfg)

    def _relayout(self):
        n = len(self._cards)
        if not n:
            return
        vp_w = self._scroll.width()
        vp_h = self._scroll.height()

        def fit(width):
            return fit_grid(width - 2 * PAD, vp_h - 2 * PAD, self._rows, self._cols, n, gap=GAP)

        g = fit(vp_w)
        if g.height + 2 * PAD > vp_h:  # will scroll: leave room for the scroll bar
            g = fit(vp_w - scrollbar_width(self._scroll))
        self._shown_cols = g.cols
        content_w = vp_w - (scrollbar_width(self._scroll) if g.height + 2 * PAD > vp_h else 0)
        left = PAD + max(0.0, (content_w - 2 * PAD - g.width) / 2)
        top = PAD + max(0.0, (vp_h - 2 * PAD - g.height) / 2)  # centred when it fits
        for i, card in enumerate(self._cards):
            row, col = divmod(i, g.cols)
            x = left + col * (g.card_w + GAP)
            y = top + row * (g.card_h + GAP)
            card.setGeometry(round(x) - RING, round(y) - RING,
                             round(x + g.card_w) - round(x) + 2 * RING,
                             round(y + g.card_h) - round(y) + 2 * RING)
        self._host.resize(content_w, max(vp_h, round(g.height + 2 * PAD)))

    def clear_cards(self):
        """Drop all items (cards stay pooled, hidden) and cancel outstanding thumbnail work."""
        self._thumbs.cancel_pending()
        self._token_cards.clear()
        for card in self._cards:
            card.hide()
            card.set_marked(False)
        self._cards = []
        self._selected = -1

    def trim_pool(self):
        """Destroy pooled cards beyond what the current layout can ever show."""
        extra = self._pool[self.capacity():]
        if not extra:
            return
        del self._pool[self.capacity():]
        for card in extra:
            card.hide()
            card.deleteLater()

    def set_card_details(self, mode):
        self._details = mode
        for card in self._pool:
            card.set_details_mode(mode)

    def cards(self):
        return list(self._cards)

    def displayed_cols(self):
        return self._shown_cols

    # --------------------------------------------------------- selection

    def selected_item(self):
        if 0 <= self._selected < len(self._cards):
            return self._cards[self._selected].item
        return None

    def has_selection(self):
        return self.selected_item() is not None

    def select_index(self, index, ensure_visible=True):
        index = index if 0 <= index < len(self._cards) else -1
        if index != self._selected:
            if 0 <= self._selected < len(self._cards):
                self._cards[self._selected].set_marked(False)
            self._selected = index
            if index >= 0:
                self._cards[index].set_marked(True)
        if index >= 0 and ensure_visible:
            self._scroll.ensureWidgetVisible(self._cards[index], 0, PAD)

    def clear_selection(self):
        self.select_index(-1)

    def _index_of(self, item):
        for i, card in enumerate(self._cards):
            if card.item is item:
                return i
        return -1

    def _on_card_picked(self, item):
        self.select_index(self._index_of(item), ensure_visible=False)
        self.setFocus(Qt.FocusReason.MouseFocusReason)
        self.card_picked.emit(item)

    def _on_card_menu(self, item, pos):
        self.select_index(self._index_of(item), ensure_visible=False)
        self.card_menu_requested.emit(item, pos)

    def keyPressEvent(self, event):
        key = event.key()
        mods = event.modifiers()
        n = len(self._cards)
        if not n:
            super().keyPressEvent(event)
            return
        cur = self._selected
        cols = max(1, self._shown_cols)
        step = {
            Qt.Key.Key_Left: -1, Qt.Key.Key_Right: 1, Qt.Key.Key_Up: -cols, Qt.Key.Key_Down: cols,
        }
        if key in step:
            if cur < 0:
                target = 0
            else:
                target = cur + step[key]
                if abs(step[key]) == 1 and target // cols != cur // cols:
                    target = cur
                if not 0 <= target < n:
                    target = cur
            self.select_index(target)
        elif key == Qt.Key.Key_Home:
            self.select_index(0)
        elif key == Qt.Key.Key_End:
            self.select_index(n - 1)
        elif key in (Qt.Key.Key_Return, Qt.Key.Key_Enter) and cur >= 0:
            self.card_activated.emit(self._cards[cur].item)
        elif key == Qt.Key.Key_C and mods & Qt.KeyboardModifier.ControlModifier and cur >= 0:
            self.copy_requested.emit(self._cards[cur].item)
        elif (key == Qt.Key.Key_Menu
              or (key == Qt.Key.Key_F10 and mods & Qt.KeyboardModifier.ShiftModifier)) and cur >= 0:
            card = self._cards[cur]
            pos = card.mapToGlobal(QPoint(card.width() // 2, card.height() // 2))
            self.card_menu_requested.emit(card.item, pos)
        else:
            super().keyPressEvent(event)
            return
        event.accept()

    # ------------------------------------------------------------ thumbs

    def _on_thumb_ready(self, token, image):
        card = self._token_cards.get(token)
        if card is not None and image is not None:
            card.set_image(image)
