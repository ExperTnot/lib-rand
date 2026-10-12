import logging

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QDialog,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QVBoxLayout,
)

logger = logging.getLogger(__name__)


class BatchInfoDialog(QDialog):
    apply_requested = Signal(dict)

    def __init__(self, info, parent=None, title=None):
        super().__init__(parent)
        self.setWindowTitle("Roll details")
        self.setMinimumWidth(520)
        self._info = dict(info) if isinstance(info, dict) else {}
        logger.info("Batch info dialog opened (%d recorded fields)", len(self._info))
        self.accepted.connect(lambda: logger.info("Batch info dialog accepted"))
        self.rejected.connect(lambda: logger.info("Batch info dialog closed"))

        layout = QVBoxLayout(self)
        layout.setContentsMargins(24, 24, 24, 16)
        layout.setSpacing(8)
        header = QLabel(title or "Roll details")
        header.setObjectName("PageTitle")
        layout.addWidget(header)

        if not self._info:
            note = QLabel("No details recorded for this roll. Rolls created by an older "
                          "version of lib·rand don't store them.")
            note.setObjectName("HelpText")
            note.setWordWrap(True)
            layout.addWidget(note)
        else:
            layout.addSpacing(8)
            layout.addLayout(self._build_form())

        layout.addSpacing(16)
        row = QHBoxLayout()
        row.setSpacing(8)
        row.addStretch(1)
        close_btn = QPushButton("Close")
        close_btn.setAutoDefault(False)
        close_btn.clicked.connect(self.reject)
        row.addWidget(close_btn)
        if self._info:
            apply_btn = QPushButton("Use these filters")
            apply_btn.setObjectName("PrimaryButton")
            apply_btn.setDefault(True)
            apply_btn.setToolTip("Set the search and type filters to the ones used for this roll")
            apply_btn.clicked.connect(self._apply)
            row.addWidget(apply_btn)
            apply_btn.setFocus()
        else:
            close_btn.setObjectName("PrimaryButton")
            close_btn.setDefault(True)
        layout.addLayout(row)

    def _build_form(self):
        form = QFormLayout()
        form.setHorizontalSpacing(16)
        form.setVerticalSpacing(8)
        form.setLabelAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignTop)
        form.setFieldGrowthPolicy(QFormLayout.FieldGrowthPolicy.ExpandingFieldsGrow)
        kinds = []
        if self._info.get("video"):
            kinds.append("Video")
        if self._info.get("audio"):
            kinds.append("Audio")
        query = str(self._info.get("query") or "").strip()
        rows = [
            ("Rolled", self._display(self._info.get("rolled"))),
            ("Search", query or "—"),
            ("Match case", "Yes" if not self._info.get("ignore_case", True) else "No"),
            ("Types", " + ".join(kinds) if kinds else "None"),
            ("Strategy", self._display(self._info.get("randomness"))),
            ("Layout", self._display(self._info.get("layout"))),
            ("Pool size", self._display(self._info.get("pool_size"))),
        ]
        for key, value in rows:
            key_lab = QLabel(key)
            key_lab.setObjectName("MutedLabel")
            val = QLabel(value)
            val.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
            form.addRow(key_lab, val)
        return form

    @staticmethod
    def _display(value):
        text = str(value) if value is not None else ""
        return text.strip() or "Not recorded"

    def _apply(self):
        values = {
            "query": str(self._info.get("query") or ""),
            "ignore_case": bool(self._info.get("ignore_case", True)),
            "audio": bool(self._info.get("audio", True)),
            "video": bool(self._info.get("video", True)),
        }
        logger.info("Batch info: apply requested %s", values)
        self.apply_requested.emit(values)
        self.accept()
