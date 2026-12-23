//! A page of a roll: its cards in the rows and columns that make them biggest in this
//! window. Scrolls only when the window is too small.

use gpui_kit::{Bounds, Pixels, Size, point, px};
use librand_core::{
    MediaItem,
    layout::{GAP, fit_grid},
};

use crate::{
    actions::Direction,
    deck::{Arrangement, PAD},
    ui::SCROLLBAR,
};

#[derive(Default)]
pub struct Page {
    items: Vec<MediaItem>,
    /// Cards on a full page of this roll; a shorter last page keeps their size.
    slots: usize,
    places: Places,
    selected: Option<usize>,
}

#[derive(Default)]
struct Places {
    cards: Vec<Bounds<Pixels>>,
    /// Columns on the screen; the window decides them, not the layout of the roll.
    cols: usize,
    height: f64,
}

/// Where the first `count` cards of a page with `slots` places go in a view of this size.
fn places(view: Size<Pixels>, slots: usize, count: usize) -> Places {
    let (width, height) = (f64::from(view.width), f64::from(view.height));
    let slots = u32::try_from(slots.max(count)).unwrap_or(u32::MAX);
    let fit = |width: f64| fit_grid(width - 2.0 * PAD, height - 2.0 * PAD, slots);
    let mut content = width;
    let mut grid = fit(content);
    if grid.height + 2.0 * PAD > height {
        content = width - f64::from(SCROLLBAR);
        grid = fit(content);
    }
    let left = PAD + ((content - 2.0 * PAD - grid.width) / 2.0).max(0.0);
    let top = PAD + ((height - 2.0 * PAD - grid.height) / 2.0).max(0.0);
    let cols = grid.cols as usize;
    let edge = |value: f64| px(value.round() as f32);
    let cards = (0..count)
        .map(|index| {
            let x = left + (index % cols) as f64 * (grid.card_w + GAP);
            let y = top + (index / cols) as f64 * (grid.card_h + GAP);
            let origin = point(edge(x), edge(y));
            let end = point(edge(x + grid.card_w), edge(y + grid.card_h));
            Bounds::from_corners(origin, end)
        })
        .collect();
    Places {
        cards,
        cols,
        height: height.max((grid.height + 2.0 * PAD).round()),
    }
}

impl Page {
    #[must_use]
    pub fn new(items: Vec<MediaItem>, slots: usize, view: Size<Pixels>) -> Self {
        Self {
            places: places(view, slots, items.len()),
            items,
            slots,
            selected: None,
        }
    }

    pub fn set_view(&mut self, view: Size<Pixels>) {
        self.places = places(view, self.slots, self.items.len());
    }
}

impl Arrangement for Page {
    fn count(&self) -> usize {
        self.items.len()
    }

    fn item(&self, index: usize) -> &MediaItem {
        &self.items[index]
    }

    fn bounds(&self, index: usize) -> Bounds<Pixels> {
        self.places.cards[index]
    }

    fn height(&self) -> f64 {
        self.places.height
    }

    fn live(&self, _: f64) -> Vec<usize> {
        (0..self.items.len()).collect()
    }

    /// Never around the end of a row.
    fn neighbour(&self, index: usize, direction: Direction) -> usize {
        let cols = self.places.cols;
        let next = match direction {
            Direction::Left => (!index.is_multiple_of(cols)).then(|| index - 1),
            Direction::Right => (!(index + 1).is_multiple_of(cols)).then_some(index + 1),
            Direction::Up => index.checked_sub(cols),
            Direction::Down => Some(index + cols),
        };
        next.filter(|next| *next < self.items.len())
            .unwrap_or(index)
    }

    fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn select(&mut self, index: Option<usize>) {
        self.selected = index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    #[test]
    fn a_page_fills_the_view_and_is_centred() {
        let grid = places(size(px(1180.0), px(640.0)), 9, 9);
        assert_eq!((grid.cards.len(), grid.cols), (9, 3));
        assert!((grid.height - 640.0).abs() < f64::EPSILON);
        let (first, last) = (grid.cards[0], grid.cards[8]);
        let right = px(1180.0) - last.right();
        assert!((first.left() - right).abs() <= px(1.0));
        assert!(first.top() >= px(8.0) && last.bottom() <= px(632.0));
    }

    #[test]
    fn a_tiny_view_scrolls_and_leaves_room_for_the_scroll_bar() {
        let grid = places(size(px(560.0), px(200.0)), 48, 48);
        assert!(grid.height > 200.0);
        assert!(grid.cards[grid.cols - 1].right() <= px(560.0 - SCROLLBAR));
    }

    #[test]
    fn a_short_last_page_keeps_the_places_of_a_full_one() {
        let view = size(px(1180.0), px(640.0));
        let (full, last) = (places(view, 9, 9), places(view, 9, 2));
        assert_eq!(last.cards, full.cards[..2]);
        assert_eq!(last.cols, full.cols);
    }
}
