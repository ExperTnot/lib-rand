//! Geometry for the roll grid and the feed, independent of any UI toolkit.
//!
//! Grid: the user picks how many cards a page has, the window decides the rows and columns.
//! Every column count is tried and the one with the biggest cards wins. Cards may be
//! anything from 4:3 to 2:1, so they fill the window better than one fixed shape would. The
//! last row is only left part empty when that makes the cards clearly bigger. When not even
//! the smallest card fits, the grid fills the width and scrolls. `app.js` has the same rule.
//!
//! Feed: masonry columns of about [`FEED_COL_MIN`] px; each card is as tall as its
//! thumbnail's ratio asks, capped at a share of the window height (very tall images are
//! letterboxed).

/// Shape of a card when nothing limits it.
pub const CARD_ASPECT: f64 = 16.0 / 9.0;
/// The tallest and the widest shape a grid card may take.
pub const CARD_ASPECTS: (f64, f64) = (4.0 / 3.0, 2.0);
pub const GRID_MIN_CARD: f64 = 150.0;
/// Cards must get this much bigger (by area) to accept a part-empty last row.
pub const RAGGED_GAIN: f64 = 1.25;
pub const FEED_COL_MIN: f64 = 300.0;
pub const FEED_MAX_COLS: u32 = 6;
/// Tallest feed card, as a share of the visible height.
pub const FEED_MAX_SHARE: f64 = 0.85;
/// Space between cards in both views.
pub const GAP: f64 = 6.0;

/// Card size and shape of a page of cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridFit {
    pub rows: u32,
    pub cols: u32,
    pub card_w: f64,
    pub card_h: f64,
    /// Grid width (cards and gaps).
    pub width: f64,
    /// Grid height (cards and gaps); more than there is room for when the grid scrolls.
    pub height: f64,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturates at the bounds, which is the wanted clamp"
)]
fn whole(value: f64) -> u32 {
    value.floor() as u32
}

/// Size of one of `count` cells that share `room`.
fn cell(room: f64, count: u32) -> f64 {
    (room - GAP * f64::from(count - 1)) / f64::from(count)
}

/// The biggest allowed card in a cell.
fn card_in(cell_w: f64, cell_h: f64) -> (f64, f64) {
    let (tallest, widest) = CARD_ASPECTS;
    (cell_w.min(cell_h * widest), cell_h.min(cell_w / tallest))
}

/// Card size, rows and columns that show `count` cards as big as possible.
#[must_use]
pub fn fit_grid(avail_w: f64, avail_h: f64, count: u32) -> GridFit {
    let (avail_w, avail_h) = (avail_w.max(1.0), avail_h.max(1.0));
    let count = count.max(1);
    let most_cols = whole((avail_w + GAP) / (GRID_MIN_CARD + GAP)).clamp(1, count);
    let mut best: Option<(f64, u32, (f64, f64))> = None;
    for cols in 1..=most_cols {
        let card = card_in(cell(avail_w, cols), cell(avail_h, count.div_ceil(cols)));
        if card.0 < GRID_MIN_CARD {
            continue;
        }
        let full_rows = count.is_multiple_of(cols);
        let score = card.0 * card.1 * if full_rows { RAGGED_GAIN } else { 1.0 };
        if best.is_none_or(|(so_far, ..)| score > so_far) {
            best = Some((score, cols, card));
        }
    }
    let (cols, (card_w, card_h)) = best.map_or_else(
        || {
            let width = cell(avail_w, most_cols);
            // A single row that is too flat for its cards stays as small as allowed.
            let width = if most_cols == count {
                width.min(GRID_MIN_CARD)
            } else {
                width
            };
            (most_cols, (width, width / CARD_ASPECT))
        },
        |(_, cols, card)| (cols, card),
    );
    let rows = count.div_ceil(cols);
    GridFit {
        rows,
        cols,
        card_w,
        card_h,
        width: f64::from(cols) * card_w + GAP * f64::from(cols - 1),
        height: f64::from(rows) * card_h + GAP * f64::from(rows - 1),
    }
}

/// Number of feed columns for a view `avail_w` wide.
#[must_use]
pub fn feed_columns(avail_w: f64) -> u32 {
    feed_columns_with(avail_w, GAP, FEED_COL_MIN, FEED_MAX_COLS)
}

#[must_use]
pub fn feed_columns_with(avail_w: f64, gap: f64, min_col: f64, max_cols: u32) -> u32 {
    whole((avail_w + gap) / (min_col + gap))
        .min(max_cols)
        .max(1)
}

/// Where [`Masonry::place`] put a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub col: usize,
    pub y: f64,
    pub height: f64,
}

/// Places cards of known ratio into the currently shortest column.
#[derive(Clone, Debug)]
pub struct Masonry {
    pub col_w: f64,
    pub gap: f64,
    pub max_h: f64,
    /// Current height of each column.
    pub heights: Vec<f64>,
}

impl Masonry {
    #[must_use]
    pub fn new(cols: usize, col_w: f64, gap: f64, max_h: f64) -> Self {
        Self {
            col_w,
            gap,
            max_h,
            heights: vec![0.0; cols.max(1)],
        }
    }

    /// Height of a card whose thumbnail is `ratio` (width / height).
    #[must_use]
    pub fn card_height(&self, ratio: f64) -> f64 {
        (self.col_w / ratio.max(0.01)).min(self.max_h)
    }

    pub fn place(&mut self, ratio: f64) -> Placed {
        let mut col = 0;
        for i in 1..self.heights.len() {
            if self.heights[i] < self.heights[col] - 1.0 {
                col = i;
            }
        }
        let top = self.heights[col];
        let y = top + if top > 0.0 { self.gap } else { 0.0 };
        let height = self.card_height(ratio);
        self.heights[col] = y + height;
        Placed { col, y, height }
    }

    /// Left edge of column `col`.
    #[must_use]
    pub fn x(&self, col: usize) -> f64 {
        col as f64 * (self.col_w + self.gap)
    }

    #[must_use]
    pub fn shortest(&self) -> f64 {
        self.heights.iter().copied().fold(f64::INFINITY, f64::min)
    }

    #[must_use]
    pub fn tallest(&self) -> f64 {
        self.heights.iter().copied().fold(0.0, f64::max)
    }
}
