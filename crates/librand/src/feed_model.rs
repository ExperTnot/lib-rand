//! The feed without its drawing: which cards are placed where, which one comes next, and
//! what is remembered of it.
//!
//! Cards are placed in feed order into masonry columns. Each waits for its thumbnail to
//! learn its shape, but not for long: after [`WAIT`] it gets the usual shape of its kind.
//! When every match has been shown the next shuffle starts, for ever.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use gpui_kit::{Bounds, Pixels, point, px, size};
use librand_core::{
    FeedPage, Filters, Kind, MediaItem,
    compat::{JsonStyle, is_truthy, round4, to_float, to_int, to_json},
    layout::{FEED_MAX_SHARE, GAP, Masonry, feed_columns},
};
use serde_json::{Map, Value, json};

use crate::card::Shown;

/// Around the cards.
pub const PAD: f64 = 8.0;
/// Items asked for at a time.
pub const PAGE: usize = 24;
/// Longest wait for a thumbnail before its card is placed.
pub const WAIT: Duration = Duration::from_millis(1500);
/// A feed left alone this long starts fresh, in seconds.
pub const IDLE: f64 = 2.0 * 3600.0;
/// Cards remembered for a restart.
const KEEP: usize = 120;
/// No new page while this many cards wait to be placed.
const PENDING_MAX: usize = 12;
/// Screens of cards kept ready below the view.
const AHEAD_SCREENS: f64 = 3.5;
/// Screens above and below the view whose cards exist.
const LIVE_BEFORE: f64 = 1.0;
const LIVE_AFTER: f64 = 2.0;
/// Thumbnails measured ahead of the next card.
const PREFETCH: usize = 6;
const RECENT: usize = 60;
/// Beyond this height the oldest cards are dropped...
const TRIM_HEIGHT: f64 = 2_000_000.0;
/// ...except this many above the view.
const KEEP_ABOVE: usize = 200;

/// The shape of a card without a thumbnail.
#[must_use]
pub fn fallback_ratio(kind: Kind) -> f64 {
    match kind {
        Kind::Video => 16.0 / 9.0,
        Kind::Audio => 1.0,
    }
}

/// A card that has its place.
#[derive(Debug, Clone)]
pub struct Entry {
    pub shown: Shown,
    key: String,
    cycle: u64,
    ratio: f64,
    col: usize,
    y: f64,
    h: f64,
}

struct Pending {
    shown: Shown,
    key: String,
    cycle: u64,
}

/// A card that stays where it is when the layout changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub index: usize,
    /// Distance of its top from the top of the view.
    pub delta: f64,
}

/// What to do after cards were placed.
#[derive(Debug, Default)]
pub struct Placing {
    pub placed: usize,
    /// Items whose shape will be needed soon.
    pub measure: Vec<MediaItem>,
    /// Try again after this time, when a card has waited long enough.
    pub wait: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Which page of the shuffle comes next.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cursor {
    pub cycle: u64,
    pub after: Option<String>,
}

pub struct FeedModel {
    seed: String,
    pool_len: usize,
    cursor: Cursor,
    entries: Vec<Entry>,
    /// For each column its cards in feed order, and their tops.
    columns: Vec<Column>,
    masonry: Masonry,
    view: (f64, f64),
    pending: Vec<Pending>,
    /// Items placed last, the latest at the end.
    recent: Vec<i64>,
    ratios: HashMap<i64, f64>,
    waiting_since: Option<Instant>,
    selected: Option<usize>,
}

#[derive(Default)]
struct Column {
    cards: Vec<usize>,
    tops: Vec<f64>,
}

impl FeedModel {
    /// A feed for a view of `width` x `height`.
    #[must_use]
    pub fn new(seed: impl Into<String>, pool_len: usize, view: (f64, f64)) -> Self {
        let mut feed = Self {
            seed: seed.into(),
            pool_len,
            cursor: Cursor::default(),
            entries: Vec::new(),
            columns: Vec::new(),
            masonry: Masonry::new(1, 1.0, GAP, 1.0),
            view,
            pending: Vec::new(),
            recent: Vec::new(),
            ratios: HashMap::new(),
            waiting_since: None,
            selected: None,
        };
        feed.reset_columns();
        feed
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    #[must_use]
    pub fn seed(&self) -> &str {
        &self.seed
    }

    pub fn set_pool_len(&mut self, len: usize) {
        self.pool_len = len;
    }

    /// Height of everything, padding included.
    #[must_use]
    pub fn height(&self) -> f64 {
        if self.entries.is_empty() {
            return 0.0;
        }
        PAD * 2.0 + self.masonry.tallest()
    }

    // ---- layout

    fn shape(&self) -> (usize, f64, f64) {
        let (width, height) = self.view;
        let avail = (width - 2.0 * PAD).max(1.0);
        let cols = feed_columns(avail);
        let col_w = (avail - GAP * f64::from(cols - 1)) / f64::from(cols);
        (cols as usize, col_w, (height * FEED_MAX_SHARE).max(1.0))
    }

    fn reset_columns(&mut self) {
        let (cols, col_w, max_h) = self.shape();
        self.masonry = Masonry::new(cols, col_w, GAP, max_h);
        self.columns = (0..cols).map(|_| Column::default()).collect();
    }

    /// Fits the feed to a view of another size. Returns whether cards moved.
    pub fn set_view(&mut self, width: f64, height: f64) -> bool {
        if self.view == (width, height) {
            return false;
        }
        self.view = (width, height);
        let (cols, col_w, max_h) = self.shape();
        let same = |a: f64, b: f64| (a - b).abs() < 0.01;
        if cols == self.columns.len()
            && same(col_w, self.masonry.col_w)
            && same(max_h, self.masonry.max_h)
        {
            return false;
        }
        self.place_again(|_| true);
        true
    }

    /// Lays out the cards that `keep` wants from scratch.
    fn place_again(&mut self, keep: impl Fn(&Entry) -> bool) {
        let entries = std::mem::take(&mut self.entries);
        self.reset_columns();
        for mut entry in entries {
            if keep(&entry) {
                let placed = self.masonry.place(entry.ratio);
                (entry.col, entry.y, entry.h) = (placed.col, placed.y, placed.height);
                self.push(entry);
            }
        }
        let from = self.entries.len().saturating_sub(RECENT);
        self.recent = self.entries[from..]
            .iter()
            .map(|entry| entry.shown.item.id)
            .collect();
    }

    fn push(&mut self, entry: Entry) {
        let column = &mut self.columns[entry.col];
        column.cards.push(self.entries.len());
        column.tops.push(entry.y);
        self.entries.push(entry);
    }

    fn place(&mut self, card: Pending, ratio: f64) {
        self.recent.push(card.shown.item.id);
        let excess = self.recent.len().saturating_sub(RECENT);
        self.recent.drain(..excess);
        let placed = self.masonry.place(ratio);
        self.push(Entry {
            shown: card.shown,
            key: card.key,
            cycle: card.cycle,
            ratio,
            col: placed.col,
            y: placed.y,
            h: placed.height,
        });
    }

    /// Where a card is in the content.
    #[must_use]
    pub fn bounds(&self, index: usize) -> Bounds<Pixels> {
        let entry = &self.entries[index];
        // Whole pixels, so that gaps between cards look the same everywhere.
        let (left, top) = (PAD + self.masonry.x(entry.col), PAD + entry.y);
        let edge = |value: f64| px(value.round() as f32);
        let origin = point(edge(left), edge(top));
        Bounds::new(
            origin,
            size(
                edge(left + self.masonry.col_w) - origin.x,
                edge(top + entry.h) - origin.y,
            ),
        )
    }

    /// The cards on or near the screen when it is scrolled to `top`, closest first.
    #[must_use]
    pub fn live(&self, top: f64) -> Vec<usize> {
        let height = self.view.1;
        let from = top - height * LIVE_BEFORE - PAD;
        let to = top + height * (1.0 + LIVE_AFTER);
        let mut live = Vec::new();
        for column in &self.columns {
            let first = column
                .tops
                .partition_point(|y| *y < from - self.masonry.max_h);
            let near = column.cards[first..]
                .iter()
                .take_while(|index| self.entries[**index].y <= to)
                .filter(|index| self.entries[**index].y + self.entries[**index].h >= from);
            live.extend(near);
        }
        live.sort_by(|a, b| {
            let distance = |index: &usize| (self.entries[*index].y - top).abs();
            distance(a).total_cmp(&distance(b))
        });
        live
    }

    /// The earliest card at the top of the view.
    #[must_use]
    pub fn anchor(&self, top: f64) -> Option<Anchor> {
        let index = self
            .columns
            .iter()
            .filter_map(|column| {
                let mut at = column
                    .tops
                    .partition_point(|y| *y <= top - PAD)
                    .saturating_sub(1);
                while let Some(index) = column.cards.get(at) {
                    let entry = &self.entries[*index];
                    if PAD + entry.y + entry.h > top {
                        break;
                    }
                    at += 1;
                }
                column.cards.get(at).copied()
            })
            .min()?;
        Some(Anchor {
            index,
            delta: PAD + self.entries[index].y - top,
        })
    }

    /// The scroll position that puts the card where the anchor had it.
    #[must_use]
    pub fn top_for(&self, anchor: Anchor) -> f64 {
        match self.entries.get(anchor.index) {
            Some(entry) => PAD + entry.y - anchor.delta,
            None => 0.0,
        }
    }

    // ---- loading

    /// Whether another page should be fetched when the view is at `top`.
    #[must_use]
    pub fn wants_page(&self, top: f64) -> bool {
        let horizon = top + self.view.1 * AHEAD_SCREENS;
        self.pending.len() < PENDING_MAX
            && (self.entries.is_empty() || PAD + self.masonry.shortest() <= horizon)
    }

    /// Takes a page made for [`Self::cursor`], with the shapes that are known already
    /// (0: no thumbnail can be made). Returns false when there is nothing to show.
    pub fn add_page(
        &mut self,
        page: FeedPage,
        ratios: &HashMap<i64, f64>,
        folder_of: impl Fn(&str) -> String,
    ) -> bool {
        let cycle = self.cursor.cycle;
        let last = page.items.last().map(|(key, _)| key.clone());
        let empty = last.is_none();
        self.cursor = if page.more && !empty {
            Cursor { cycle, after: last }
        } else {
            // Every match was shown: the next shuffle.
            Cursor {
                cycle: cycle + 1,
                after: None,
            }
        };
        for (key, item) in page.items {
            if let Some(ratio) = ratios.get(&item.id) {
                let ratio = if *ratio > 0.0 {
                    *ratio
                } else {
                    fallback_ratio(item.kind)
                };
                self.ratios.insert(item.id, ratio);
            }
            let shown = Shown {
                folder: folder_of(&item.path).into(),
                item,
            };
            self.pending.push(Pending { shown, key, cycle });
        }
        !empty
    }

    /// The shape of a thumbnail is known now; `None` when there will be none.
    pub fn set_ratio(&mut self, id: i64, ratio: Option<f64>) {
        let waiting = self.pending.iter().find(|card| card.shown.item.id == id);
        let ratio = ratio.or_else(|| Some(fallback_ratio(waiting?.shown.item.kind)));
        if let Some(ratio) = ratio.filter(|ratio| *ratio > 0.0) {
            self.ratios.insert(id, ratio);
        }
    }

    /// The next waiting card to place: in feed order the first whose shape is known, so
    /// that a slow thumbnail does not hold back ready ones; else the first, which waits.
    /// Never ahead of the previous shuffle's leftovers. Where a new shuffle starts it may
    /// begin with cards just shown; those wait until up to half the pool, 30 at most, has
    /// passed between.
    fn next_card(&self, measure: &mut Vec<MediaItem>) -> Option<usize> {
        let hold = (self.pool_len / 2).min(30);
        let from = self.recent.len().saturating_sub(hold);
        let recent: HashSet<i64> = self.recent[from..].iter().copied().collect();
        let cycle = self.pending.iter().map(|card| card.cycle).min()?;
        let mut head = None;
        for (index, card) in self.pending.iter().enumerate() {
            let item = &card.shown.item;
            if card.cycle != cycle || recent.contains(&item.id) {
                continue;
            }
            head = head.or(Some(index));
            if self.ratios.contains_key(&item.id) {
                return Some(index);
            }
            if measure.len() < PREFETCH {
                measure.push(item.clone());
            }
        }
        head.or_else(|| self.pending.iter().position(|card| card.cycle == cycle))
    }

    /// Places every card that is ready at `now`.
    pub fn place_ready(&mut self, now: Instant) -> Placing {
        let mut result = Placing::default();
        loop {
            result.measure.clear();
            let Some(index) = self.next_card(&mut result.measure) else {
                break;
            };
            let item = &self.pending[index].shown.item;
            let ratio = match self.ratios.get(&item.id) {
                Some(ratio) => *ratio,
                None => {
                    let since = *self.waiting_since.get_or_insert(now);
                    let waited = now.saturating_duration_since(since);
                    if waited < WAIT {
                        result.wait = Some(WAIT.saturating_sub(waited));
                        break;
                    }
                    fallback_ratio(item.kind)
                }
            };
            self.waiting_since = None;
            let card = self.pending.remove(index);
            self.place(card, ratio);
            result.placed += 1;
        }
        result
    }

    /// Drops the oldest cards far above the view, so that an endless session stays small.
    /// Returns the scroll position that shows the same cards.
    pub fn trim(&mut self, top: f64) -> Option<f64> {
        if self.height() <= TRIM_HEIGHT {
            return None;
        }
        let cut = self
            .anchor(top)?
            .index
            .checked_sub(KEEP_ABOVE)
            .filter(|cut| *cut > 0)?;
        let mut tops = vec![None; self.columns.len()];
        for entry in &self.entries[cut..] {
            tops[entry.col].get_or_insert(entry.y);
        }
        let offset = tops.into_iter().flatten().fold(f64::INFINITY, f64::min);
        if !offset.is_finite() || offset <= 0.0 {
            return None;
        }
        tracing::debug!(cards = cut, offset, "Dropping old cards of the feed");
        let entries = self.entries.split_off(cut);
        self.entries.clear();
        self.columns.iter_mut().for_each(|column| {
            column.cards.clear();
            column.tops.clear();
        });
        let known: HashSet<i64> = entries
            .iter()
            .map(|entry| entry.shown.item.id)
            .chain(self.pending.iter().map(|card| card.shown.item.id))
            .collect();
        self.ratios.retain(|id, _| known.contains(id));
        for mut entry in entries {
            entry.y -= offset;
            self.push(entry);
        }
        for height in &mut self.masonry.heights {
            *height = (*height - offset).max(0.0);
        }
        self.selected = self.selected.and_then(|index| index.checked_sub(cut));
        Some(top - offset)
    }

    /// Takes an item out everywhere. The selection (or the card after it) and the card at
    /// the top stay; returns the new scroll position.
    pub fn remove(&mut self, id: i64, top: f64) -> f64 {
        self.pool_len = self.pool_len.saturating_sub(1);
        self.pending.retain(|card| card.shown.item.id != id);
        let gone = |entry: &Entry| entry.shown.item.id == id;
        if !self.entries.iter().any(gone) {
            return top;
        }
        let shifted = |index: usize| {
            let before = &self.entries[..index];
            before.iter().filter(|entry| !gone(entry)).count()
        };
        let anchor = self.anchor(top).map(|anchor| Anchor {
            index: shifted(anchor.index),
            ..anchor
        });
        let selected = self.selected.map(shifted);
        self.place_again(|entry| !gone(entry));
        let last = self.entries.len().checked_sub(1);
        self.selected = selected.zip(last).map(|(index, last)| index.min(last));
        anchor.map_or(top, |anchor| self.top_for(anchor))
    }

    // ---- selection

    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|index| *index < self.entries.len());
    }

    /// The scroll position that brings the whole card into a view at `top`.
    #[must_use]
    pub fn reveal(&self, index: usize, top: f64) -> f64 {
        let entry = &self.entries[index];
        let height = self.view.1;
        let (start, end) = (entry.y, entry.y + entry.h + 2.0 * PAD);
        if start < top {
            start
        } else if end > top + height {
            start.min(end - height)
        } else {
            top
        }
    }

    /// The card next to `index`: in the same column, or the one of the neighbouring
    /// column whose middle is closest.
    #[must_use]
    pub fn neighbour(&self, index: usize, direction: Direction) -> usize {
        let entry = &self.entries[index];
        let own = &self.columns[entry.col].cards;
        let at = own.partition_point(|card| *card < index);
        let col = match direction {
            Direction::Up => return if at > 0 { own[at - 1] } else { index },
            Direction::Down => return own.get(at + 1).copied().unwrap_or(index),
            Direction::Left => entry.col.checked_sub(1),
            Direction::Right => Some(entry.col + 1),
        };
        let Some(column) = col.and_then(|col| self.columns.get(col)) else {
            return index;
        };
        let middle = entry.y + entry.h / 2.0;
        let near = column.tops.partition_point(|y| *y < middle);
        let distance = |card: &usize| {
            let card = &self.entries[*card];
            (card.y + card.h / 2.0 - middle).abs()
        };
        column.cards[near.saturating_sub(1)..column.cards.len().min(near + 1)]
            .iter()
            .copied()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .unwrap_or(index)
    }

    // ---- memory

    /// A window of cards around the top of the view, in the format of `feed.json`.
    #[must_use]
    pub fn snapshot(&self, top: f64, filters: &Filters, last_active: f64) -> Option<Value> {
        let last = self.entries.len().checked_sub(1)?;
        let anchor = self.anchor(top);
        let at = anchor.map_or(last, |anchor| anchor.index);
        let start = at
            .saturating_sub(20)
            .min(self.entries.len().saturating_sub(KEEP));
        let end = self.entries.len().min(start + KEEP);
        let kept = &self.entries[start..end];
        // Go on after the furthest card.
        let furthest = kept
            .iter()
            .max_by(|a, b| (a.cycle, &a.key).cmp(&(b.cycle, &b.key)))?;
        let recent: Vec<Value> = kept
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.shown.item.id,
                    "ar": round4(entry.ratio),
                    "k": entry.key,
                    "c": entry.cycle,
                })
            })
            .collect();
        Some(json!({
            "v": 1,
            "seed": self.seed,
            "cycle": furthest.cycle,
            "after": furthest.key,
            "recent": recent,
            "anchor_pos": match anchor {
                Some(anchor) => json!(anchor.index - start),
                None => json!(-1),
            },
            "anchor_delta": anchor.map_or(0.0, |anchor| (anchor.delta * 10.0).round() / 10.0),
            "key": filters_key(filters),
            "filters": {
                "query": filters.query,
                "ignore_case": filters.ignore_case,
                "audio": filters.audio,
                "video": filters.video,
            },
            "savedAt": last_active,
        }))
    }

    /// Continues a remembered feed. `items` are its cards that are still in the library.
    /// Returns the anchor to scroll to.
    pub fn restore(
        &mut self,
        saved: &SavedFeed,
        items: Vec<MediaItem>,
        folder_of: impl Fn(&str) -> String,
    ) -> Option<Anchor> {
        self.cursor = saved.cursor.clone();
        let mut items = items.into_iter().peekable();
        let mut anchor = None;
        for (position, card) in saved.cards.iter().enumerate() {
            let Some(item) = items.next_if(|item| item.id == card.id) else {
                continue; // no longer in the library
            };
            let ratio = card.ratio.unwrap_or_else(|| fallback_ratio(item.kind));
            self.ratios.insert(item.id, ratio);
            let shown = Shown {
                folder: folder_of(&item.path).into(),
                item,
            };
            let pending = Pending {
                shown,
                key: card.key.clone(),
                cycle: card.cycle,
            };
            self.place(pending, ratio);
            if saved.anchor.is_some_and(|(at, _)| position <= at) {
                anchor = Some(self.entries.len() - 1);
            }
        }
        let (_, delta) = saved.anchor?;
        Some(Anchor {
            index: anchor?,
            delta,
        })
    }
}

/// The filters a feed was made for, as text; the format of the Python releases.
#[must_use]
pub fn filters_key(filters: &Filters) -> String {
    let key = json!([
        filters.query,
        filters.ignore_case,
        filters.video,
        filters.audio
    ]);
    to_json(&key, JsonStyle::Ascii)
}

#[derive(Debug, Clone, PartialEq)]
struct SavedCard {
    id: i64,
    ratio: Option<f64>,
    key: String,
    cycle: u64,
}

/// A feed read from `feed.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedFeed {
    pub seed: String,
    pub filters_key: String,
    pub filters: Option<Filters>,
    cursor: Cursor,
    cards: Vec<SavedCard>,
    /// Position of the card at the top of the view in `cards`, and its distance from it.
    anchor: Option<(usize, f64)>,
}

impl SavedFeed {
    /// The feed in the file, unless it is damaged or was left alone for too long.
    #[must_use]
    pub fn parse(saved: &Value, now: f64) -> Option<Self> {
        let saved = saved.as_object()?;
        let field = |key: &str| saved.get(key).unwrap_or(&Value::Null);
        let whole = |value: &Value| to_int(value).and_then(|value| u64::try_from(value).ok());
        if to_int(field("v")) != Some(1) || now - to_float(field("savedAt"))? > IDLE {
            return None;
        }
        let cards = field("recent")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|card| {
                Some(SavedCard {
                    id: to_int(card.get("id")?)?,
                    ratio: card
                        .get("ar")
                        .and_then(to_float)
                        .filter(|ratio| *ratio > 0.0),
                    key: card.get("k")?.as_str()?.to_owned(),
                    cycle: card.get("c").and_then(whole).unwrap_or_default(),
                })
            })
            .collect();
        let anchor = to_int(field("anchor_pos"))
            .and_then(|at| usize::try_from(at).ok())
            .map(|at| (at, to_float(field("anchor_delta")).unwrap_or_default()));
        Some(Self {
            seed: field("seed").as_str()?.to_owned(),
            filters_key: field("key").as_str()?.to_owned(),
            filters: field("filters").as_object().map(parse_filters),
            cursor: Cursor {
                cycle: whole(field("cycle")).unwrap_or_default(),
                after: field("after").as_str().map(str::to_owned),
            },
            cards,
            anchor,
        })
    }

    #[must_use]
    pub fn ids(&self) -> Vec<i64> {
        self.cards.iter().map(|card| card.id).collect()
    }
}

fn parse_filters(saved: &Map<String, Value>) -> Filters {
    let flag = |key: &str| saved.get(key).is_some_and(is_truthy);
    let query = saved.get("query").and_then(Value::as_str);
    Filters {
        query: query.unwrap_or_default().to_owned(),
        ignore_case: flag("ignore_case"),
        audio: flag("audio"),
        video: flag("video"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librand_core::FeedOrder;

    const VIEW: (f64, f64) = (1180.0, 700.0);

    fn item(id: i64) -> MediaItem {
        MediaItem {
            id,
            path: format!("/media/{id}.mp4").into(),
            title: format!("{id}.mp4").into(),
            kind: Kind::Video,
            size: 1,
            mtime: 1.0,
            last_picked: 0.0,
            pick_count: 0,
        }
    }

    fn pool(count: i64) -> Vec<MediaItem> {
        (1..=count).map(item).collect()
    }

    fn known(pool: &[MediaItem]) -> HashMap<i64, f64> {
        let ratio = |id: i64| [16.0 / 9.0, 1.0, 0.6, 2.4][id.unsigned_abs() as usize % 4];
        pool.iter().map(|item| (item.id, ratio(item.id))).collect()
    }

    /// Fetches and places until the view at `top` is satisfied.
    fn fill(feed: &mut FeedModel, order: &mut FeedOrder, top: f64) {
        while feed.wants_page(top) {
            let cursor = feed.cursor().clone();
            let page = order.page(cursor.cycle, cursor.after.as_deref(), PAGE);
            let ratios = known(order.pool());
            assert!(feed.add_page(page, &ratios, |_| String::new()));
            feed.place_ready(Instant::now());
        }
    }

    fn filled(count: i64, top: f64) -> (FeedModel, FeedOrder) {
        let mut order = FeedOrder::new(pool(count), "seed");
        let mut feed = FeedModel::new("seed", order.pool().len(), VIEW);
        fill(&mut feed, &mut order, top);
        (feed, order)
    }

    fn ids(feed: &FeedModel) -> Vec<i64> {
        let entries = feed.entries().iter();
        entries.map(|entry| entry.shown.item.id).collect()
    }

    #[test]
    fn a_cycle_shows_every_item_once_and_the_next_one_follows() {
        let (feed, _) = filled(40, 8000.0);
        let ids = ids(&feed);
        assert!(ids.len() > 80);
        let first: HashSet<_> = ids[..40].iter().collect();
        assert_eq!(first.len(), 40);
        // Half the pool passes before a card comes back.
        for (at, id) in ids.iter().enumerate() {
            let before = &ids[at.saturating_sub(20)..at];
            assert!(!before.contains(id), "{id} again at {at}");
        }
    }

    #[test]
    fn cards_do_not_overlap_and_stay_below_the_height_limit() {
        let (feed, _) = filled(200, 0.0);
        let bounds: Vec<_> = (0..feed.entries().len())
            .map(|at| feed.bounds(at))
            .collect();
        for (at, one) in bounds.iter().enumerate() {
            assert!(f64::from(one.size.height) <= VIEW.1 * FEED_MAX_SHARE + 1.0);
            for other in &bounds[at + 1..] {
                assert!(!one.intersects(other));
            }
        }
    }

    #[test]
    fn a_card_waits_for_its_thumbnail_but_not_for_ever() {
        let mut order = FeedOrder::new(pool(10), "seed");
        let mut feed = FeedModel::new("seed", 10, VIEW);
        let page = order.page(0, None, PAGE);
        let first = page.items[0].1.id;
        let second = page.items[1].1.id;
        assert!(feed.add_page(page, &HashMap::new(), |_| String::new()));
        let start = Instant::now();
        let placing = feed.place_ready(start);
        assert_eq!(placing.placed, 0);
        assert_eq!(placing.wait, Some(WAIT));
        assert_eq!(placing.measure.len(), PREFETCH);
        // A ready card does not wait for a slow one before it.
        feed.set_ratio(second, Some(1.0));
        assert_eq!(feed.place_ready(start).placed, 1);
        assert_eq!(ids(&feed), [second]);
        // The wait starts again with each card.
        let later = start + WAIT;
        assert_eq!(feed.place_ready(later).placed, 1);
        assert_eq!(ids(&feed), [second, first]);
        // No thumbnail at all: placed at once.
        let third = feed.pending[0].shown.item.id;
        feed.set_ratio(third, None);
        assert_eq!(feed.place_ready(later).placed, 1);
    }

    #[test]
    fn the_top_card_stays_when_the_window_changes() {
        let (mut feed, _) = filled(300, 3000.0);
        let anchor = feed.anchor(3000.0).unwrap();
        assert!(feed.set_view(700.0, 800.0));
        let top = feed.top_for(anchor);
        let bounds = feed.bounds(anchor.index);
        assert!((f64::from(bounds.top()) - top - anchor.delta).abs() < 1.0);
        assert!(!feed.set_view(700.0, 800.0));
    }

    #[test]
    fn live_cards_are_the_ones_near_the_view() {
        let (feed, _) = filled(400, 9000.0);
        let top = 5000.0;
        let live: HashSet<_> = feed.live(top).into_iter().collect();
        for index in 0..feed.entries().len() {
            let bounds = feed.bounds(index);
            let (from, to) = (f64::from(bounds.top()), f64::from(bounds.bottom()));
            if to > top - 600.0 && from < top + 2000.0 {
                assert!(live.contains(&index), "{index} is missing");
            }
            if to < top - 800.0 || from > top + 2200.0 {
                assert!(!live.contains(&index), "{index} is too far away");
            }
        }
    }

    #[test]
    fn old_cards_are_dropped_and_the_view_stays_put() {
        let top = TRIM_HEIGHT;
        let (mut feed, _) = filled(500, top);
        let anchor = feed.anchor(top).unwrap();
        let at_top = feed.entries()[anchor.index].shown.item.id;
        let count = feed.entries().len();
        feed.select(Some(anchor.index));
        let new_top = feed.trim(top).unwrap();
        assert!(feed.entries().len() < count);
        let after = feed.anchor(new_top).unwrap();
        assert_eq!(after.index, KEEP_ABOVE);
        assert_eq!(feed.entries()[after.index].shown.item.id, at_top);
        assert!((after.delta - anchor.delta).abs() < 1e-6);
        assert_eq!(feed.selected(), Some(KEEP_ABOVE));
        assert!(feed.trim(new_top).is_none());
    }

    #[test]
    fn a_removed_item_leaves_the_feed() {
        let (mut feed, _) = filled(60, 3000.0);
        let anchor = feed.anchor(1500.0).unwrap();
        let top_item = feed.entries()[anchor.index].shown.item.id;
        let gone = feed.entries()[0].shown.item.id;
        feed.select(Some(0));
        let next = feed.entries()[1].shown.item.id;
        let top = feed.remove(gone, 1500.0);
        assert!(!ids(&feed).contains(&gone));
        let selected = feed.selected().unwrap();
        assert_eq!(feed.entries()[selected].shown.item.id, next);
        let anchor = feed.anchor(top).unwrap();
        assert_eq!(feed.entries()[anchor.index].shown.item.id, top_item);
    }

    #[test]
    fn neighbours_are_the_closest_cards() {
        let (feed, _) = filled(100, 0.0);
        assert_eq!(feed.neighbour(0, Direction::Up), 0);
        assert_eq!(feed.neighbour(0, Direction::Left), 0);
        let down = feed.neighbour(0, Direction::Down);
        assert!(down > 0);
        assert_eq!(feed.neighbour(down, Direction::Up), 0);
        let right = feed.neighbour(0, Direction::Right);
        assert_ne!(right, 0);
        assert!(feed.bounds(right).left() > feed.bounds(0).right());
    }

    #[test]
    fn a_remembered_feed_comes_back_and_goes_on() {
        let filters = Filters {
            query: "ä".into(),
            ..Filters::default()
        };
        let (feed, _) = filled(300, 16000.0);
        let anchor = feed.anchor(16000.0).unwrap();
        let top_item = feed.entries()[anchor.index].shown.item.id;
        let saved = feed.snapshot(16000.0, &filters, 1000.0).unwrap();
        assert_eq!(saved["key"], r#"["\u00e4", true, true, true]"#);
        assert_eq!(saved["recent"].as_array().unwrap().len(), KEEP);

        assert!(SavedFeed::parse(&saved, 1001.0 + IDLE).is_none(), "too old");
        let saved = SavedFeed::parse(&saved, 1100.0).unwrap();
        assert_eq!(saved.filters, Some(filters));
        // One of the cards is gone in the meantime.
        let missing = saved.cards[3].id;
        let items = saved.ids().into_iter().filter(|id| *id != missing);
        let mut again = FeedModel::new(saved.seed.clone(), 300, VIEW);
        let anchor = again.restore(&saved, items.map(item).collect(), |_| String::new());
        let anchor = anchor.unwrap();
        assert_eq!(again.entries()[anchor.index].shown.item.id, top_item);
        assert_eq!(again.entries().len(), KEEP - 1);
        let mut order = FeedOrder::new(pool(300), saved.seed.clone());
        let top = again.top_for(anchor);
        let before = ids(&again);
        fill(&mut again, &mut order, top + 3000.0);
        let new = &ids(&again)[before.len()..];
        assert!(!new.is_empty());
    }

    #[test]
    fn damaged_memories_are_ignored() {
        for text in ["[]", "{}", r#"{"v": 2}"#, r#"{"v": 1, "savedAt": null}"#] {
            let value = serde_json::from_str(text).unwrap();
            assert_eq!(SavedFeed::parse(&value, 0.0), None, "{text}");
        }
    }
}
