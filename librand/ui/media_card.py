import uuid

from PySide6.QtCore import QSize, Qt, Signal
from PySide6.QtGui import QFontMetrics
from PySide6.QtWidgets import QFrame, QLabel, QVBoxLayout

from ..thumbs import placeholder_image


class ThumbLabel(QLabel):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setMinimumHeight(48)
        self._img = None

    def has_image(self):
        return self._img is not None

    def set_image(self, image):
        self._img = image
        self._rescale()

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._rescale()

    def _rescale(self):
        if self._img is None:
            return
        target = self.size()
        if target.width() < 8 or target.height() < 8:
            return
        scaled = self._img.scaled(
            target.width(), target.height(),
            Qt.AspectRatioMode.KeepAspectRatio,
            Qt.TransformationMode.SmoothTransformation,
        )
        _apply_pixmap(self, scaled)


def _apply_pixmap(label, image):
    from PySide6.QtGui import QPixmap
    label.setPixmap(QPixmap.fromImage(image))


class ElidedLabel(QLabel):
    def __init__(self, text="", parent=None):
        super().__init__(parent)
        self._full = text
        self.setText(text)

    def set_full_text(self, text):
        self._full = text
        self._elide()

    def full_text(self):
        return self._full

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._elide()

    def _elide(self):
        metrics = QFontMetrics(self.font())
        self.setText(metrics.elidedText(self._full, Qt.TextElideMode.ElideMiddle, max(10, self.width())))


class MediaCard(QFrame):
    activated = Signal(object)
    menu_requested = Signal(object, object)
    picked = Signal(object)

    PLACEHOLDER_SIZE = (384, 216)

    def __init__(self, item, parent=None):
        super().__init__(parent)
        self.setObjectName("MediaCard")
        self.item = item
        self.token = uuid.uuid4().hex
        self.setProperty("selected", False)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setToolTip(f"{item.title}\n{item.path}")
        self.setMinimumSize(120, 90)

        layout = QVBoxLayout(self)
        layout.setContentsMargins(8, 8, 8, 8)
        layout.setSpacing(4)
        self.thumb = ThumbLabel()
        ph_w, ph_h = self.PLACEHOLDER_SIZE
        self.thumb.set_image(placeholder_image(item.kind, item.path, QSize(ph_w, ph_h)))
        self.title = ElidedLabel(item.title)
        self.title.setObjectName("CardTitle")
        self.title.setToolTip(f"[{item.kind}] {item.path}")
        layout.addWidget(self.thumb, 50)
        layout.addWidget(self.title, 0)

    def set_image(self, image):
        self.thumb.set_image(image)

    def set_marked(self, marked):
        self.setProperty("selected", bool(marked))
        style = self.style()
        style.unpolish(self)
        style.polish(self)

    def is_marked(self):
        return self.property("selected") is True

    def mousePressEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self.picked.emit(self.item)
        super().mousePressEvent(event)

    def mouseDoubleClickEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self.activated.emit(self.item)
        super().mouseDoubleClickEvent(event)

    def contextMenuEvent(self, event):
        event.accept()
        self.menu_requested.emit(self.item, event.globalPos())
