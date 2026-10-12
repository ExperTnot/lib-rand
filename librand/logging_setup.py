import logging
import logging.handlers
import os
import platform
import sys
import threading
from pathlib import Path

import PySide6
from PySide6.QtCore import QtMsgType, qInstallMessageHandler, qVersion

from . import __version__
from .settings import data_dir

LOG_MAX_BYTES = 10 * 1024 * 1024
LOG_BACKUP_COUNT = 5
LOG_FORMAT = "%(asctime)s.%(msecs)03d %(levelname)-7s [%(threadName)s] %(name)s: %(message)s"
LOG_DATE_FORMAT = "%Y-%m-%d %H:%M:%S"

_QT_LEVELS = {
    QtMsgType.QtDebugMsg: logging.DEBUG,
    QtMsgType.QtInfoMsg: logging.INFO,
    QtMsgType.QtWarningMsg: logging.WARNING,
    QtMsgType.QtCriticalMsg: logging.ERROR,
    QtMsgType.QtFatalMsg: logging.CRITICAL,
}

logger = logging.getLogger(__name__)
_qt_logger = logging.getLogger("librand.qt")


def log_dir():
    return Path(data_dir()) / "logs"


def log_path():
    return log_dir() / "librand.log"


def _resolve_level():
    name = os.environ.get("LIBRAND_LOG_LEVEL", "").strip().upper()
    level = logging.getLevelName(name) if name else logging.DEBUG
    return level if isinstance(level, int) else logging.DEBUG


def _log_uncaught(exc_type, exc_value, exc_tb):
    if issubclass(exc_type, KeyboardInterrupt):
        sys.__excepthook__(exc_type, exc_value, exc_tb)
        return
    logging.getLogger("librand.crash").critical(
        "Uncaught exception", exc_info=(exc_type, exc_value, exc_tb)
    )


def _log_thread_exception(args):
    if args.exc_type is SystemExit:
        return
    name = args.thread.name if args.thread else "?"
    logging.getLogger("librand.crash").critical(
        "Uncaught exception in thread %s", name,
        exc_info=(args.exc_type, args.exc_value, args.exc_traceback),
    )


def _qt_message_handler(msg_type, context, message):
    where = ""
    if context is not None and context.file:
        where = f" ({context.file}:{context.line})"
    _qt_logger.log(_QT_LEVELS.get(msg_type, logging.WARNING), "%s%s", message, where)


def setup_logging():
    """Configure rotating file logging plus crash and Qt message hooks. Returns the log path."""
    root = logging.getLogger()
    path = log_path()
    if any(getattr(h, "_librand", False) for h in root.handlers):
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    formatter = logging.Formatter(LOG_FORMAT, LOG_DATE_FORMAT)

    file_handler = logging.handlers.RotatingFileHandler(
        path, maxBytes=LOG_MAX_BYTES, backupCount=LOG_BACKUP_COUNT, encoding="utf-8", delay=False
    )
    file_handler.setFormatter(formatter)
    file_handler._librand = True
    root.addHandler(file_handler)
    if sys.stderr is not None:
        stream_handler = logging.StreamHandler(sys.stderr)
        stream_handler.setFormatter(formatter)
        stream_handler._librand = True
        root.addHandler(stream_handler)
    root.setLevel(_resolve_level())

    sys.excepthook = _log_uncaught
    threading.excepthook = _log_thread_exception
    qInstallMessageHandler(_qt_message_handler)

    logger.info("=" * 60)
    logger.info("lib-rand %s starting", __version__)
    logger.info(
        "Python %s | PySide6 %s | Qt %s | %s",
        platform.python_version(), PySide6.__version__, qVersion(), platform.platform(),
    )
    logger.info("Log file: %s (level %s)", path, logging.getLevelName(root.level))
    logger.info("Data dir: %s", data_dir())
    return path


def log_exit(code):
    logger.info("lib-rand exiting with code %s", code)
    logging.shutdown()
