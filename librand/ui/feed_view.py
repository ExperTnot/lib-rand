"""Feed: an endless shuffle of the matching items in masonry columns.

Cards are the grid's cards; only their height follows the thumbnail's own ratio, so
nothing is cropped (very tall images are capped and letterboxed). Cards are placed in
feed order: each waits up to FEED_WAIT_MS for its thumbnail to learn its shape, then
falls back to 16:9 (video) or 1:1 (audio).

Only the cards near the visible area exist as widgets (a small pool is reused while
scrolling), so a long session stays light. When every match has been shown the next
shuffle cycle starts, forever. The view never touches roll history or karma; the main
window stores snapshot() to remember the feed across restarts.
"""

import bisect
import logging
import time

from PySide6.QtCore import QPoint, Qt, QTimer, Signal
from PySide6.QtWidgets import QStackedLayout, QWidget

from ..core.roll import FeedOrder
from .grid_view import GAP, PAD, EmptyState, ViewScroll
from .layout_math import FEED_MAX_SHARE, Masonry, feed_columns
from .media_card import RING, MediaCard

logger = logging.getLogger(__name__)

FEED_PAGE = 24
FEED_KEEP = 120          # cards remembered for a restart
FEED_WAIT_MS = 1500      # longest wait for a thumbnail before placing a card
PENDING_MAX = 12         # fetched but not yet placed
AHEAD_SCREENS = 3.5      # keep this many screens of cards below the view
LIVE_BEFORE = 1.0        # screens above the view that keep their card widgets
LIVE_AFTER = 2.0         # ... and below
PREFETCH = 6             # thumbnails measured ahead of the next card
RECENT = 60
PLACE_BATCH = 120        # cards placed per event-loop turn
TRIM_HEIGHT = 2_000_000  # px: beyond this the oldest cards far above the view are dropped
KEEP_ABOVE = 200         # cards kept above the top card when trimming


class _Entry:
    __slots__ = ("col", "cycle", "h", "item", "key", "ratio", "y")

    def __init__(self, item, key, cycle, ratio):
        self.item, self.key, self.cycle, self.ratio = item, key, cycle, ratio
        self.col, self.y, self.h = 0, 0.0, 0.0


def fallback_ratio(item):
    return 1.0 if item.kind == "audio" else 16 / 9


class FeedView(QWidget):
    card_activated = Signal(object)
    card_menu_requested = Signal(object, object)
    copy_requested = Signal(object)
    empty_action = Signal()
    pool_empty = Signal()
    changed = Signal()  # placed cards or scroll position changed (save soon)

    def __init__(self, thumb_manager, parent=None, folder_of=None):
        super().__init__(parent)
        self._thumbs = thumb_manager
        self._folder_of = folder_of or (lambda _path: "")
        self._details = "hover"
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)

        self._stack = QStackedLayout(self)
        self._scroll = ViewScroll(self._on_viewport_resized)
        self._scroll.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOn)
        self._host = QWidget()
        self._host.setObjectName("FeedHost")
        self._scroll.setWidget(self._host)
        self._scroll.verticalScrollBar().valueChanged.connect(self._on_scrolled)
        self.empty = EmptyState()
        self.empty.action_clicked.connect(self.empty_action.emit)
        self._stack.addWidget(self._scroll)
        self._stack.addWidget(self.empty)

        self._wait_timer = QTimer(self)
        self._wait_timer.setSingleShot(True)
        self._wait_timer.timeout.connect(self._pump)
        self._free = []
        self._gen = 0
        self._reset_state()
        thumb_manager.ready.connect(self._on_thumb_ready)
        thumb_manager.failed.connect(self._on_thumb_failed)

    def _reset_state(self):
        self._order = None
        self._cycle = 0
        self._after = None
        self._entries = []
        self._col_idx = []       # per column: entry indices, in feed order
        self._col_y = []         # per column: their y, for bisect
        self._masonry = Masonry(1, 1, GAP, 1)
        self._pending = []       # (item, key, cycle) fetched, not placed
        self._recent = []
        self._ratios = {}        # item id -> thumbnail ratio
        self._measuring = {}     # token -> item id
        self._wait_since = None
        self._live = {}          # entry index -> card
        self._tokens = {}        # token -> card
        self._selected = -1
        self._restore_anchor = None  # (entry index, offset) until the restored view is shown
        self._pumping = False
        self._again = False
        self._geom = None

    # ------------------------------------------------------------------ lifecycle

    def active(self):
        return self._order is not None

    def start(self, pool, seed, restore=None):
        """Show a new feed of ``pool``. ``restore``: dict(entries=[(item, key, cycle, ratio)],
        cycle, after, anchor_pos, anchor_delta) from a remembered snapshot()."""
        self.stop()
        self._order = FeedOrder(pool, seed)
        self._stack.setCurrentIndex(0)
        self._update_geometry(force=True)
        anchor = None
        if restore:
            self._cycle = int(restore.get("cycle") or 0)
            self._after = restore.get("after")
            for i, (item, key, cycle, ratio) in enumerate(restore.get("entries") or []):
                self._ratios[item.id] = ratio
                self._place(item, key, cycle, ratio)
                if i <= restore.get("anchor_pos", -1):
                    anchor = len(self._entries) - 1
        self._resize_host()
        self._scroll.verticalScrollBar().setValue(0)
        if anchor is not None:
            # Applied once the window has its final size (it may not be shown yet).
            self._restore_anchor = (anchor, float(restore.get("anchor_delta") or 0))
            QTimer.singleShot(0, lambda g=self._gen: self._apply_restore(g))
        self._pump()

    def _apply_restore(self, gen):
        if gen != self._gen or self._restore_anchor is None:
            return
        if not self.isVisible():
            QTimer.singleShot(50, lambda: self._apply_restore(gen))
            return
        idx, delta = self._restore_anchor
        self._restore_anchor = None
        self._resize_host()
        self._scroll.verticalScrollBar().setValue(round(PAD + self._entries[idx].y - delta))
        self._sync_live()
        self._pump()

    def stop(self):
        self._gen += 1
        self._wait_timer.stop()
        for token in list(self._measuring):
            self._thumbs.cancel(token)
        for card in list(self._live.values()):
            self._release(card)
        self._reset_state()
        self._host.resize(self._scroll.viewport().width(), 0)

    def set_pool(self, pool):
        """The library changed: continue the same shuffle over the new pool."""
        if self._order is None:
            return
        self._order.set_pool(pool)
        if not self._entries:
            self._stack.setCurrentIndex(0)
        self._pump()

    def show_empty(self, icon_name, title, text, button=None):
        self.empty.set_content(icon_name, title, text, button)
        self._stack.setCurrentIndex(1)

    def set_empty_text(self, text):
        self.empty.set_text(text)

    def set_card_details(self, mode):
        self._details = mode
        for card in [*self._live.values(), *self._free]:
            card.set_details_mode(mode)

    # ------------------------------------------------------------------ loading

    def _pump(self):
        """Fetch pages and place cards while the end of the feed is near the view."""
        if self._order is None:
            return
        if self._pumping:
            self._again = True
            return
        self._pumping = True
        placed = 0
        try:
            while True:
                self._again = False
                if not self._fetch_if_needed():
                    break
                n = self._place_ready()
                placed += n
                if placed >= PLACE_BATCH:
                    QTimer.singleShot(0, self._pump)
                    break
                if not n and not self._again:
                    break
        finally:
            self._pumping = False
        if placed:
            if PAD + self._masonry.tallest > TRIM_HEIGHT:
                self._trim_front()
            self._resize_host()
            self._sync_live()
            self.changed.emit()

    def _trim_front(self):
        """Drop the oldest cards far above the view and move the rest up, so an endless
        session stays small (and below Qt's maximum widget height). The view stays put."""
        anchor = self._anchor()
        if anchor is None or anchor[0] <= KEEP_ABOVE:
            return
        cut = anchor[0] - KEEP_ABOVE
        keep = self._entries[cut:]
        firsts = {}
        for e in keep:
            firsts.setdefault(e.col, e.y)
        offset = min(firsts.values())
        if offset <= 0:
            return
        logger.debug("Feed: dropping %d old cards, moving up %.0f px", cut, offset)
        for card in list(self._live.values()):
            self._release(card)
        self._entries = keep
        self._col_idx = [[] for _ in self._col_idx]
        self._col_y = [[] for _ in self._col_y]
        for idx, e in enumerate(keep):
            e.y -= offset
            self._col_idx[e.col].append(idx)
            self._col_y[e.col].append(e.y)
        self._masonry.heights = [max(0.0, h - offset) for h in self._masonry.heights]
        self._selected = self._selected - cut if self._selected >= cut else -1
        vbar = self._scroll.verticalScrollBar()
        value = vbar.value() - offset
        self._resize_host()
        vbar.setValue(round(value))

    def _fetch_if_needed(self):
        """False when the pool is empty (the empty state is shown)."""
        if len(self._pending) >= PENDING_MAX:
            return True
        vbar = self._scroll.verticalScrollBar()
        horizon = vbar.value() + self._scroll.viewport().height() * AHEAD_SCREENS
        if self._entries and PAD + self._masonry.shortest > horizon:
            return True
        page, more = self._order.page(self._cycle, self._after, FEED_PAGE)
        if not page:
            if not self._order.pool:
                if not self._entries:
                    self.pool_empty.emit()
                return False
            self._cycle += 1  # unreachable in practice: a non-empty cycle always has a page
            self._after = None
            return True
        cycle = self._cycle
        self._pending.extend((item, key, cycle) for key, item in page)
        if more:
            self._after = page[-1][0]
        else:
            self._cycle += 1  # every match shown: the next shuffle, forever
            self._after = None
        return True

    def _next_index(self):
        """Next pending card to place: in feed order the first whose shape is known, so a
        slow thumbnail doesn't hold back ready ones; else the first (it waits). Never ahead
        of the previous shuffle's leftovers (the memory resumes after the furthest card).
        Around a cycle boundary the new shuffle may start with cards just shown; those wait
        until up to half the pool (max 30) has passed between."""
        hold = min(30, len(self._order.pool) // 2)
        recent = set(self._recent[-hold:]) if hold else set()
        cycle = min(c for _i, _k, c in self._pending)
        head, asked = None, 0
        for i, (item, _k, c) in enumerate(self._pending):
            if c != cycle or item.id in recent:
                continue
            if head is None:
                head = i
            if item.id not in self._ratios and asked < PREFETCH:
                asked += 1
                self._measure(item)  # answers at once when the thumbnail is in memory
            if item.id in self._ratios:
                return i
        if head is None:  # all just shown
            head = next(i for i, (_it, _k, c) in enumerate(self._pending) if c == cycle)
        return head

    def _place_ready(self):
        placed = 0
        while self._pending:
            i = self._next_index()
            item, key, cycle = self._pending[i]
            ratio = self._ratios.get(item.id)
            if ratio is None:
                now = time.monotonic()
                if self._wait_since is None:
                    self._wait_since = now
                waited = (now - self._wait_since) * 1000
                if waited < FEED_WAIT_MS:
                    self._wait_timer.start(int(FEED_WAIT_MS - waited) + 10)
                    break
                ratio = fallback_ratio(item)
            del self._pending[i]
            self._wait_since = None
            self._place(item, key, cycle, ratio)
            placed += 1
        for item, _k, _c in self._pending[:PREFETCH]:
            self._measure(item)
        return placed

    def _measure(self, item):
        if item.id in self._ratios:
            return
        token = f"feed{self._gen}:{item.id}"
        if token in self._measuring:
            return
        self._measuring[token] = item.id
        self._thumbs.request(token, item, self._thumbs.thumb_width_cfg)

    def _on_thumb_ready(self, token, image):
        if image is None or image.width() <= 0 or image.height() <= 0:
            return
        item_id = self._measuring.pop(token, None)
        if item_id is not None:
            self._ratios[item_id] = image.width() / image.height()
            self._measured()
        card = self._tokens.get(token)
        if card is not None:
            card.set_image(image)

    def _on_thumb_failed(self, token):
        item_id = self._measuring.pop(token, None)
        if item_id is not None:  # no thumbnail: place it now with the fallback shape
            item = next((p[0] for p in self._pending if p[0].id == item_id), None)
            if item is not None:
                self._ratios[item_id] = fallback_ratio(item)
            self._measured()

    def _measured(self):
        if self._pumping:
            self._again = True
        elif self._pending:
            QTimer.singleShot(0, self._pump)

    # ------------------------------------------------------------------ layout

    def _geometry_params(self):
        vp = self._scroll.viewport()
        avail = max(1, vp.width() - 2 * PAD)
        cols = feed_columns(avail, gap=GAP)
        col_w = (avail - GAP * (cols - 1)) / cols
        return cols, round(col_w, 2), round(vp.height() * FEED_MAX_SHARE, 1)

    def _update_geometry(self, force=False):
        params = self._geometry_params()
        if not force and params == self._geom:
            return False
        self._geom = params
        cols, col_w, max_h = params
        self._masonry = Masonry(cols, col_w, GAP, max_h)
        self._col_idx = [[] for _ in range(cols)]
        self._col_y = [[] for _ in range(cols)]
        return True

    def _place(self, item, key, cycle, ratio):
        e = _Entry(item, key, cycle, ratio)
        e.col, e.y, e.h = self._masonry.place(ratio)
        idx = len(self._entries)
        self._entries.append(e)
        self._col_idx[e.col].append(idx)
        self._col_y[e.col].append(e.y)
        self._recent.append(item.id)
        del self._recent[:-RECENT]

    def _resize_host(self):
        height = PAD * 2 + self._masonry.tallest if self._entries else 0
        self._host.resize(self._scroll.viewport().width(), round(height))

    def _on_viewport_resized(self):
        if self._order is None:
            return
        anchor = self._anchor()
        if self._update_geometry():
            entries = self._entries
            self._entries = []
            for card in list(self._live.values()):
                self._release(card)
            for e in entries:
                self._place(e.item, e.key, e.cycle, e.ratio)
            del self._recent[:]
            self._recent.extend(e.item.id for e in entries[-RECENT:])
        self._resize_host()
        if anchor is not None:
            idx, delta = anchor
            self._scroll.verticalScrollBar().setValue(round(PAD + self._entries[idx].y - delta))
        self._sync_live()
        self._pump()

    def _anchor(self):
        """(entry index, offset from the view top) of the earliest card at the top."""
        if self._restore_anchor is not None:
            return self._restore_anchor
        top = self._scroll.verticalScrollBar().value()
        best = None
        for col, ys in enumerate(self._col_y):
            j = bisect.bisect_right(ys, top - PAD) - 1
            idxs = self._col_idx[col]
            while 0 <= j < len(idxs) and PAD + ys[j] + self._entries[idxs[j]].h <= top:
                j += 1
            j = max(j, 0)
            if j < len(idxs) and (best is None or idxs[j] < best):
                best = idxs[j]
        if best is None:
            return None
        return best, PAD + self._entries[best].y - top

    # ------------------------------------------------------------- live cards

    def _on_scrolled(self, _value):
        self._sync_live()
        self._pump()
        self.changed.emit()

    def _sync_live(self):
        if self._order is None:
            return
        vbar = self._scroll.verticalScrollBar()
        vh = self._scroll.viewport().height()
        lo = vbar.value() - vh * LIVE_BEFORE - PAD
        hi = vbar.value() + vh * (1 + LIVE_AFTER)
        wanted = set()
        max_h = self._masonry.max_h
        for col, ys in enumerate(self._col_y):
            j = max(0, bisect.bisect_left(ys, lo - max_h))
            idxs = self._col_idx[col]
            while j < len(idxs) and ys[j] <= hi:
                if ys[j] + self._entries[idxs[j]].h >= lo:
                    wanted.add(idxs[j])
                j += 1
        for idx in [i for i in self._live if i not in wanted]:
            self._release(self._live.pop(idx))
        width = self._thumbs.thumb_width_cfg
        for idx in sorted(wanted, key=lambda i: abs(self._entries[i].y - vbar.value())):
            card = self._live.get(idx)
            e = self._entries[idx]
            if card is None:
                card = self._acquire()
                card.feed_index = idx
                card.set_item(e.item, self._folder_of(e.item.path))
                card.set_marked(idx == self._selected)
                self._live[idx] = card
                self._tokens[card.token] = card
                self._position(card, e)
                card.show()
                self._thumbs.request(card.token, e.item, width)
            else:
                self._position(card, e)

    def _position(self, card, e):
        x = PAD + self._masonry.x(e.col)
        y = PAD + e.y
        card.setGeometry(round(x) - RING, round(y) - RING,
                         round(x + self._masonry.col_w) - round(x) + 2 * RING,
                         round(y + e.h) - round(y) + 2 * RING)

    def _acquire(self):
        if self._free:
            return self._free.pop()
        card = MediaCard(self._host)
        card.set_fit("auto")
        card.set_details_mode(self._details)
        card.activated.connect(self.card_activated.emit)
        card.picked.connect(lambda _item, c=card: self._on_card_picked(c))
        card.menu_requested.connect(lambda item, pos, c=card: self._on_card_menu(c, item, pos))
        return card

    def _release(self, card):
        card.hide()
        self._tokens.pop(card.token, None)
        self._thumbs.cancel(card.token)  # scrolled past before its thumbnail was made
        self._live.pop(getattr(card, "feed_index", -1), None)
        card.set_image(None, real=False)  # thumbnails of far-away cards are dropped
        card.set_marked(False)
        self._free.append(card)

    # ----------------------------------------------------------------- items

    def remove_item(self, item_id):
        """An item removed from the library leaves the feed everywhere it was shown."""
        if self._order is None:
            return
        self._order.set_pool([it for it in self._order.pool if it.id != item_id])
        self._pending = [p for p in self._pending if p[0].id != item_id]
        if not any(e.item.id == item_id for e in self._entries):
            return
        anchor = self._anchor()
        old = self._entries
        keep = [e for e in old if e.item.id != item_id]
        # The selection (or, if it was removed, the next card) and the top card stay put.
        sel = -1
        if self.has_selection():
            sel = sum(1 for e in old[:self._selected] if e.item.id != item_id)
        top = None
        if anchor is not None:
            top = (sum(1 for e in old[:anchor[0]] if e.item.id != item_id), anchor[1])
        for card in list(self._live.values()):
            self._release(card)
        self._entries = []
        self._update_geometry(force=True)
        for e in keep:
            self._place(e.item, e.key, e.cycle, e.ratio)
        self._selected = min(sel, len(keep) - 1)
        self._resize_host()
        if top is not None and top[0] < len(keep):
            self._scroll.verticalScrollBar().setValue(round(PAD + self._entries[top[0]].y - top[1]))
        self._sync_live()
        self._pump()
        self.changed.emit()

    def snapshot(self):
        """A window of placed cards around the top of the view, to remember the feed."""
        if not self._entries:
            return None
        anchor = self._anchor()
        at = anchor[0] if anchor else len(self._entries) - 1
        start = max(0, min(at - 20, len(self._entries) - FEED_KEEP))
        kept = self._entries[start:start + FEED_KEEP]
        last = max(kept, key=lambda e: (e.cycle, e.key))  # resume after the furthest card
        return {
            "seed": self._order.seed, "cycle": last.cycle, "after": last.key,
            "recent": [{"id": e.item.id, "ar": round(e.ratio, 4), "k": e.key, "c": e.cycle}
                       for e in kept],
            "anchor_pos": at - start if anchor else -1,
            "anchor_delta": round(anchor[1], 1) if anchor else 0,
        }

    def placed_count(self):
        return len(self._entries)

    def placed_items(self):
        return [e.item for e in self._entries]

    # ------------------------------------------------------------- selection

    def has_selection(self):
        return 0 <= self._selected < len(self._entries)

    def selected_item(self):
        return self._entries[self._selected].item if self.has_selection() else None

    def clear_selection(self):
        self.select_index(-1)

    def select_index(self, idx, ensure_visible=True):
        idx = idx if 0 <= idx < len(self._entries) else -1
        old = self._live.get(self._selected)
        if old is not None:
            old.set_marked(False)
        self._selected = idx
        if idx < 0:
            return
        if ensure_visible:
            e = self._entries[idx]
            vbar = self._scroll.verticalScrollBar()
            vh = self._scroll.viewport().height()
            top, bottom = PAD + e.y - PAD, PAD + e.y + e.h + PAD
            if top < vbar.value():
                vbar.setValue(round(top))
            elif bottom > vbar.value() + vh:
                vbar.setValue(round(min(top, bottom - vh)))
            self._sync_live()
        card = self._live.get(idx)
        if card is not None:
            card.set_marked(True)

    def _on_card_picked(self, card):
        self.select_index(card.feed_index, ensure_visible=False)
        self.setFocus(Qt.FocusReason.MouseFocusReason)

    def _on_card_menu(self, card, item, pos):
        self.select_index(card.feed_index, ensure_visible=False)
        self.card_menu_requested.emit(item, pos)

    def _neighbour(self, key):
        cur = self._entries[self._selected]
        idxs = self._col_idx[cur.col]
        pos = bisect.bisect_left(idxs, self._selected)
        if key == Qt.Key.Key_Up:
            return idxs[pos - 1] if pos > 0 else self._selected
        if key == Qt.Key.Key_Down:
            return idxs[pos + 1] if pos + 1 < len(idxs) else self._selected
        col = cur.col + (-1 if key == Qt.Key.Key_Left else 1)
        if not 0 <= col < len(self._col_idx) or not self._col_idx[col]:
            return self._selected
        mid = cur.y + cur.h / 2
        ys = self._col_y[col]
        j = bisect.bisect_left(ys, mid)
        best = min((k for k in (j - 1, j) if 0 <= k < len(ys)),
                   key=lambda k: abs(ys[k] + self._entries[self._col_idx[col][k]].h / 2 - mid))
        return self._col_idx[col][best]

    def keyPressEvent(self, event):
        key = event.key()
        mods = event.modifiers()
        n = len(self._entries)
        vbar = self._scroll.verticalScrollBar()
        if key in (Qt.Key.Key_PageUp, Qt.Key.Key_PageDown):
            vbar.triggerAction(vbar.SliderAction.SliderPageStepAdd if key == Qt.Key.Key_PageDown
                               else vbar.SliderAction.SliderPageStepSub)
        elif not n:
            super().keyPressEvent(event)
            return
        elif key in (Qt.Key.Key_Left, Qt.Key.Key_Right, Qt.Key.Key_Up, Qt.Key.Key_Down):
            self.select_index(0 if self._selected < 0 else self._neighbour(key))
        elif key == Qt.Key.Key_Home:
            self.select_index(0)
        elif key == Qt.Key.Key_End:
            self.select_index(n - 1)
        elif key in (Qt.Key.Key_Return, Qt.Key.Key_Enter) and self.has_selection():
            self.card_activated.emit(self.selected_item())
        elif (key == Qt.Key.Key_C and mods & Qt.KeyboardModifier.ControlModifier
              and self.has_selection()):
            self.copy_requested.emit(self.selected_item())
        elif (key == Qt.Key.Key_Menu
              or (key == Qt.Key.Key_F10 and mods & Qt.KeyboardModifier.ShiftModifier)) \
                and self.has_selection():
            self.select_index(self._selected)
            card = self._live.get(self._selected)
            if card is not None:
                pos = card.mapToGlobal(QPoint(card.width() // 2, card.height() // 2))
                self.card_menu_requested.emit(card.item, pos)
        else:
            super().keyPressEvent(event)
            return
        event.accept()
