from PySide6.QtCore import Signal
from PySide6.QtWidgets import (
    QDialog,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QVBoxLayout,
)


class BatchInfoDialog(QDialog):
    apply_requested = Signal(dict)

    def __init__(self, info, parent=None):
        super().__init__(parent)
        self.setWindowTitle("How this batch was generated")
        self.setMinimumWidth(420)
        self._info = dict(info) if isinstance(info, dict) else {}

        layout = QVBoxLayout(self)
        if not self._info:
            layout.addWidget(QLabel(
                "No generation details were recorded for this batch\n"
                "(pages created by an older version store no info)."
            ))
        else:
            form = QFormLayout()
            form.addRow("Search term:", QLabel(self._display(self._info.get("query")) or "(empty)"))
            form.addRow("Ignore case:", QLabel("yes" if self._info.get("ignore_case") else "no"))
            kinds = []
            if self._info.get("audio"):
                kinds.append("audio")
            if self._info.get("video"):
                kinds.append("video")
            form.addRow("Types:", QLabel(" + ".join(kinds) if kinds else "none"))
            form.addRow("Randomness:", QLabel(self._display(self._info.get("randomness"))))
            form.addRow("Layout:", QLabel(self._display(self._info.get("layout"))))
            form.addRow("Rolled:", QLabel(self._display(self._info.get("rolled"))))
            form.addRow("Pool size at roll:", QLabel(self._display(self._info.get("pool_size"))))
            layout.addLayout(form)

        row = QHBoxLayout()
        row.addStretch(1)
        if self._info:
            apply_btn = QPushButton("Apply search + filters to toolbar")
            apply_btn.setObjectName("PrimaryButton")
            apply_btn.clicked.connect(self._apply)
            row.addWidget(apply_btn)
        close_btn = QPushButton("Close")
        close_btn.clicked.connect(self.reject)
        row.addWidget(close_btn)
        layout.addLayout(row)

    @staticmethod
    def _display(value):
        text = str(value) if value is not None else ""
        return text.strip() or "(not recorded)"

    def _apply(self):
        self.apply_requested.emit({
            "query": str(self._info.get("query") or ""),
            "ignore_case": bool(self._info.get("ignore_case", True)),
            "audio": bool(self._info.get("audio", True)),
            "video": bool(self._info.get("video", True)),
        })
        self.accept()
