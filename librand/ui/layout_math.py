"""Geometry for the roll grid and the feed, without Qt (unit-tested).

Grid: cards keep a 16:9 shape and the whole roll fits the window when it can. A wide
layout in a tall window is turned on its side (2x3 shown as 3 rows of 2) when that gives
clearly bigger cards; same items, same order. When even the smallest card does not fit
side by side, fewer columns are used and the grid scrolls.

Feed: masonry columns of about FEED_COL_MIN px; each card is as tall as its thumbnail's
ratio asks, capped at a share of the window height (very tall images are letterboxed).
"""

import math
from dataclasses import dataclass

CARD_ASPECT = 16 / 9
GRID_MIN_CARD = 150
FLIP_GAIN = 1.08          # the turned layout must give cards at least 8% wider
FEED_COL_MIN = 300
FEED_MAX_COLS = 6
FEED_MAX_SHARE = 0.85     # tallest feed card, as a share of the visible height


@dataclass(frozen=True)
class GridFit:
    rows: int
    cols: int
    card_w: float
    card_h: float
    width: float          # grid width (cards + gaps)
    height: float         # grid height
    flipped: bool


def _fit(avail_w, avail_h, rows, cols, *, count, gap, min_w):
    fit_cols = max(1, min(cols, math.floor((avail_w + gap) / (min_w + gap))))
    by_w = (avail_w - gap * (fit_cols - 1)) / fit_cols
    if fit_cols < cols:
        card_w = by_w  # cannot fit side by side: full width, the grid scrolls
    else:
        shown_rows = max(1, math.ceil(min(count, rows * cols) / cols))
        by_h = (avail_h - gap * (shown_rows - 1)) / shown_rows * CARD_ASPECT
        card_w = max(min(min_w, by_w), min(by_w, by_h))
    shown = max(1, math.ceil(count / fit_cols))
    card_h = card_w / CARD_ASPECT
    return fit_cols, shown, card_w, card_h


def fit_grid(avail_w, avail_h, rows, cols, count, *, gap=6, min_w=GRID_MIN_CARD, allow_flip=True):
    """Card size and displayed rows/cols for ``count`` cards of a rows x cols roll."""
    avail_w = max(1.0, float(avail_w))
    avail_h = max(1.0, float(avail_h))
    count = max(1, int(count))
    c, r, w, h = _fit(avail_w, avail_h, rows, cols, count=count, gap=gap, min_w=min_w)
    flipped = False
    if allow_flip and cols > rows:
        fc, fr, fw, fh = _fit(avail_w, avail_h, cols, rows, count=count, gap=gap, min_w=min_w)
        if fw >= w * FLIP_GAIN:
            c, r, w, h, flipped = fc, fr, fw, fh, True
    return GridFit(r, c, w, h, c * w + gap * (c - 1), r * h + gap * (r - 1), flipped)


def feed_columns(avail_w, *, gap=6, min_col=FEED_COL_MIN, max_cols=FEED_MAX_COLS):
    return max(1, min(max_cols, math.floor((avail_w + gap) / (min_col + gap))))


class Masonry:
    """Places cards of known ratio into the currently shortest column."""

    def __init__(self, cols, col_w, gap, max_h):
        self.cols = max(1, int(cols))
        self.col_w = float(col_w)
        self.gap = float(gap)
        self.max_h = float(max_h)
        self.heights = [0.0] * self.cols

    def card_height(self, ratio):
        return min(self.col_w / max(ratio, 0.01), self.max_h)

    def place(self, ratio):
        """(column, y, height) for the next card."""
        col = 0
        for i in range(1, self.cols):
            if self.heights[i] < self.heights[col] - 1:
                col = i
        y = self.heights[col] + (self.gap if self.heights[col] > 0 else 0)
        h = self.card_height(ratio)
        self.heights[col] = y + h
        return col, y, h

    def x(self, col):
        return col * (self.col_w + self.gap)

    @property
    def shortest(self):
        return min(self.heights)

    @property
    def tallest(self):
        return max(self.heights)
