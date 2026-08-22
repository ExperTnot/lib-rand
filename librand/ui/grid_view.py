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
        self._stretched_rows = 0
        self._stretched_cols = 0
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
        self._rows, self._cols = int(rows), int(cols)

    def show_items(self, items):
        self.clear_cards()
        if not items:
            self._stack.setCurrentIndex(1)
            return
        self._stack.setCurrentIndex(0)

        used_cols = min(self._cols, len(items))
        used_rows = min(self._rows, (len(items) + self._cols - 1) // self._cols)
        self._reset_stretch()
        for i, item in enumerate(items):
            card = MediaCard(item)
            card.activated.connect(self.card_activated.emit)
            card.menu_requested.connect(self.card_menu_requested.emit)
            card.picked.connect(self.card_picked.emit)
            self._cards.append(card)
            self._token_cards[card.token] = card
            row, col = divmod(i, self._cols)
            self._grid.addWidget(card, row, col)
        for col in range(used_cols):
            self._grid.setColumnStretch(col, 1)
        for row in range(used_rows):
            self._grid.setRowStretch(row, 1)
        self._stretched_cols = used_cols
        self._stretched_rows = used_rows

        for card in self._cards:
            self._thumbs.request(card.token, card.item, self._thumbs.thumb_width_cfg)

    def _reset_stretch(self):
        for col in range(self._stretched_cols):
            self._grid.setColumnStretch(col, 0)
        for row in range(self._stretched_rows):
            self._grid.setRowStretch(row, 0)
        self._stretched_cols = 0
        self._stretched_rows = 0

    def clear_cards(self):
        self._token_cards.clear()
        for card in self._cards:
            self._grid.removeWidget(card)
            card.deleteLater()
        self._cards.clear()

    def cards(self):
        return list(self._cards)

    def set_empty_message(self, message):
        self._empty_label.setText(message)

    def _on_thumb_ready(self, token, image):
        card = self._token_cards.get(token)
        if card is not None and image is not None:
            card.set_image(image)
