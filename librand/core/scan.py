import logging
import os
import time

from ..constants import AUDIO_EXTS, VIDEO_EXTS

logger = logging.getLogger(__name__)

WRITE_CHUNK = 400
SEEN_CHUNK = 2000
PROGRESS_EVERY = 400


def media_kind(name):
    ext = os.path.splitext(name)[1].lower()
    if ext in VIDEO_EXTS:
        return "video"
    if ext in AUDIO_EXTS:
        return "audio"
    return None


def walk_media(root, should_stop=lambda: False, on_error=lambda _path: None):
    """Yield (name, full_path, kind, stat_or_None) for media files below root.

    Skips hidden folders and symlinked folders. Folders that cannot be listed
    are reported through on_error(path).
    """
    stack = [root]
    while stack and not should_stop():
        dirpath = stack.pop()
        try:
            it = os.scandir(dirpath)
        except OSError as exc:
            logger.warning("Cannot read directory %s: %r", dirpath, exc)
            on_error(dirpath)
            continue
        with it:
            while not should_stop():
                try:
                    entry = next(it)
                except StopIteration:
                    break
                except OSError as exc:
                    logger.warning("Error while listing %s: %r", dirpath, exc)
                    on_error(dirpath)
                    break
                try:
                    is_dir = entry.is_dir()
                    is_link = entry.is_symlink()
                except OSError:
                    is_dir = is_link = False
                name = entry.name
                if is_dir:
                    if not is_link and not name.startswith("."):
                        stack.append(entry.path)
                    continue
                kind = media_kind(name)
                if kind is None:
                    continue
                full = os.path.normpath(entry.path)
                try:
                    st = entry.stat()
                except OSError:
                    logger.warning("Cannot stat %s", full, exc_info=True)
                    st = None
                yield name, full, kind, st


def _drop_stale(library, unreadable, progress):
    if unreadable:
        logger.warning("Keeping stale entries: %d folder(s) could not be read: %s",
                       len(unreadable), unreadable[:5])
        library.scan_begin()  # discard the seen-set
        return 0
    progress("Removing stale entries…")
    return library.scan_finish()


def run_scan(library, roots, progress=lambda _text: None, should_stop=lambda: False):
    """Index every media file below roots into library, then drop stale entries.

    Stale entries are only dropped when every root was fully readable, so an
    unmounted share or a flaky folder never wipes the index (and its karma).
    Returns (processed, changed, removed, total); total is -1 when stopped early.
    """
    roots = [str(r) for r in roots]
    started = time.time()
    logger.info("Scan started, roots: %s", roots)
    library.scan_begin()
    seen_chunk = []
    write_chunk = []
    processed = 0
    changed = 0
    unreadable = []

    def flush_seen():
        if seen_chunk:
            library.scan_mark(seen_chunk)
            seen_chunk.clear()

    def flush_write():
        nonlocal changed
        if write_chunk:
            changed += library.upsert_many(write_chunk)
            write_chunk.clear()

    for raw_root in roots:
        if should_stop():
            break
        root = os.path.normpath(raw_root)
        if not os.path.isdir(root):
            logger.warning("Scan root is not a directory, skipping: %s", root)
            unreadable.append(root)
            continue
        logger.debug("Scanning root %s", root)
        progress(f"Scanning {root}")
        for fname, full, kind, st in walk_media(root, should_stop, unreadable.append):
            seen_chunk.append(full)
            if st is None:
                continue
            title = os.path.splitext(fname)[0]
            write_chunk.append((full, kind, title, st.st_size, st.st_mtime))
            processed += 1
            if len(write_chunk) >= WRITE_CHUNK:
                flush_write()
            if len(seen_chunk) >= SEEN_CHUNK:
                flush_seen()
            if processed % PROGRESS_EVERY == 0:
                progress(f"Indexed {processed} files…")

    flush_seen()
    flush_write()
    stopped = should_stop()
    removed = 0 if stopped else _drop_stale(library, unreadable, progress)
    total = -1 if stopped else library.total_count()

    elapsed = time.time() - started
    logger.info(
        "Scan %s in %.2fs: %d files, %d updated, %d removed, library total %d",
        "stopped" if stopped else "finished", elapsed, processed, changed, removed, total,
    )
    note = f" — {len(unreadable)} folder(s) unreadable, nothing removed" if unreadable else ""
    progress(
        f"Scan finished in {elapsed:.1f}s — {processed} files found, "
        f"{changed} updated, {removed} removed{note}"
    )
    return processed, changed, removed, total
