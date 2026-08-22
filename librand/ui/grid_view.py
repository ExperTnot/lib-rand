from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import QGridLayout, QLabel, QScrollArea, QStackedLayout, QWidget

from .media_card import MediaCard


class GridView(QWidget):
    card_activated = Signal(object)
    card_menu_requested = Signal(object, object)
    card_picked = Signal(object)

    def __init__(self, thumb_manager, parent=None):
        super().__init__(parent)
        self._thumbs = thumb_manager
        self._rows = 2
        self._cols = 3
        self._cards = []
        self._token_cards = {}

        self._stack = QStackedLayout(self)

        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        host = QWidget()
        host.setStyleSheet("background: transparent;")
        self._grid = QGridLayout(host)
        self._grid.setSpacing(10)
        self._grid.setContentsMargins(12, 12, 12, 12)
        scroll.setWidget(host)

        self._empty_label = QLabel("")
        self._empty_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._empty_label.setWordWrap(True)
        self._empty_label.setStyleSheet("color: #8a8e9a; font-size: 15px; background: transparent;")

        self._stack.addWidget(scroll)
        self._stack.addWidget(self._empty_label)
        self._stack.setCurrentIndex(0)

        thumb_manager.ready.connect(self._on_thumb_ready)

    def layout_size(self):
        return self._rows, self._cols

    def capacity(self):
        return self._rows * self._cols

    def set_layout(self, rows, cols):
        if (rows, cols) == (self._rows, self._cols):
            return
        self._rows, self._cols = rows, cols

    def show_items(self, items):
        self.clear_cards()
        if not items:
            self._stack.setCurrentIndex(1)
            return
        self._stack.setCurrentIndex(0)
        for c in range(64):
            self._grid.setColumnStretch(c, 0)
        for r in range(64):
            self._grid.setRowStretch(r, 0)
        for i, item in enumerate(items):
            card = MediaCard(item)
            card.activated.connect(self.card_activated.emit)
            card.menu_requested.connect(self.card_menu_requested.emit)
            card.picked.connect(self.card_picked.emit)
            self._cards.append(card)
            self._token_cards[card.token] = card
            r, c = divmod(i, self._cols)
            self._grid.addWidget(card, r, c)
        used_cols = min(self._cols, max(1, len(items)))
        for c in range(used_cols):
            self._grid.setColumnStretch(c, 1)
        used_rows = min(self._rows, max(1, (len(items) + self._cols - 1) // self._cols))
        for r in range(used_rows):
            self._grid.setRowStretch(r, 1)

        for card in self._cards:
            self._thumbs.request(card.token, card.item, self._thumbs.thumb_width_cfg)

    def clear_cards(self):
        for token in list(self._token_cards.keys()):
            self._token_cards.pop(token, None)
        for card in self._cards:
            self._grid.removeWidget(card)
            card.deleteLater()
        self._cards = []

    def cards(self):
        return list(self._cards)

    def set_empty_message(self, message):
        self._empty_label.setText(message)

    def _on_thumb_ready(self, token, image):
        card = self._token_cards.get(token)
        if card is not None and image is not None:
            card.set_image(image)
