"""Pool filtering and the karmic roll, shared by desktop and web."""

import bisect
import hashlib
import time

from ..constants import GRID_PRESETS
from ..karma import KarmicSampler
from ..search import matches_query, parse_query

KINDS = ("video", "audio")
TIMES = "\u00d7"


def preset_text(rows, cols):
    return f"{rows}{TIMES}{cols}"


def valid_preset(rows, cols, fallback=GRID_PRESETS[3]):
    try:
        preset = (int(rows), int(cols))
    except (TypeError, ValueError):
        return fallback
    return preset if preset in GRID_PRESETS else fallback


def filter_items(items, query, ignore_case):
    groups = parse_query(query)
    if not groups:
        return list(items)
    return [it for it in items if matches_query(it.title, it.path, groups, ignore_case)]


def pool_window_size(get, library):
    value = int(get("pool_window_value") or 20)
    unit = get("pool_window_unit") or "percent"
    if unit == "percent":
        total = max(1, library.total_count())
        value = round(total * min(100, max(1, value)) / 100)
    return max(1, value)


def make_sampler(get, library):
    sampler = KarmicSampler(
        mode=get("karma_mode") or "pool",
        half_life_hours=max(0.05, float(get("half_life_hours") or 6.0)),
        pool_window=pool_window_size(get, library),
    )
    if sampler.mode == "pool":
        sampler.set_recent_ranks(library.recent_pick_ranks(sampler.pool_window))
    return sampler


def randomness_description(get, sampler):
    if sampler.mode != "pool":
        hl = float(get("half_life_hours") or 6.0)
        return f"Time cooldown — half-life {hl:g} h"
    unit = str(get("pool_window_unit") or "percent")
    raw_value = int(get("pool_window_value") or 20)
    unit_txt = "% of library" if unit == "percent" else "rolls"
    return f"Pool window — last {raw_value} {unit_txt} (≈{sampler.pool_window} items)"


def roll(library, get, pool, *, rows, cols, filters, now=None):
    """Pick rows*cols items from pool, record the picks and describe the roll.

    filters: dict with query, ignore_case, audio, video (stored in the roll info).
    Returns (picks, info, sampler).
    """
    now = time.time() if now is None else now
    sampler = make_sampler(get, library)
    picks = sampler.sample(pool, rows * cols, now)
    if not picks:
        return [], None, sampler
    library.record_picks([p.id for p in picks], now)
    info = {
        "query": filters.get("query", ""),
        "ignore_case": bool(filters.get("ignore_case", True)),
        "audio": bool(filters.get("audio", True)),
        "video": bool(filters.get("video", True)),
        "randomness": randomness_description(get, sampler),
        "layout": preset_text(rows, cols),
        "rolled": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(now)),
        "pool_size": len(pool),
    }
    return picks, info, sampler


def _feed_key(seed, cycle, item_id):
    return hashlib.blake2b(f"{seed}:{cycle}:{item_id}".encode(), digest_size=8).hexdigest()


class FeedOrder:
    """An endless shuffle of ``pool``: a stable order per (seed, cycle), paged by key.

    A cursor (a key) instead of an offset keeps pages disjoint when items are added or
    removed mid-session. The sorted order of the current cycle is cached, so paging
    through a large library hashes it once per cycle. Read-only: the feed never touches
    history or karma.
    """

    def __init__(self, pool, seed):
        self.pool = list(pool)
        self.seed = seed
        self._cycle = None
        self._keys = []
        self._items = []

    def set_pool(self, pool):
        self.pool = list(pool)
        self._cycle = None

    def _sorted(self, cycle):
        if cycle != self._cycle:
            keyed = sorted(((_feed_key(self.seed, cycle, it.id), it) for it in self.pool),
                           key=lambda p: p[0])
            self._keys = [k for k, _ in keyed]
            self._items = [it for _, it in keyed]
            self._cycle = cycle
        return self._keys, self._items

    def page(self, cycle, after, limit):
        """([(key, item)], more): up to ``limit`` items of ``cycle`` after key ``after``."""
        keys, items = self._sorted(cycle)
        start = bisect.bisect_right(keys, after) if after else 0
        end = min(len(keys), start + limit)
        return list(zip(keys[start:end], items[start:end], strict=True)), end < len(keys)


def feed_page(pool, *, seed, cycle, after, limit):
    """One page of the feed shuffle (see FeedOrder). Returns ([(key, item)], more)."""
    return FeedOrder(pool, seed).page(cycle, after, limit)
