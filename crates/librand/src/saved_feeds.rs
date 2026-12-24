//! What is remembered of the feeds: `feed.json`.
//!
//! There is one feed for each search and filters, so that a search does not cost the place
//! in another feed. The web page keeps the same rules in its `app.js`.

use librand_core::{
    Filters,
    compat::{to_float, to_int},
};
use serde::Deserialize as _;
use serde_json::{Value, json};

use crate::feed_model::Cursor;

/// Feeds of searches that are remembered. Those without a search always are.
const SEARCHES: usize = 5;

/// Whether a feed that was used at `last_active` was left alone for longer than `keep`
/// seconds; 0 keeps it for ever.
#[must_use]
pub fn is_over(last_active: f64, now: f64, keep: i64) -> bool {
    keep > 0 && now - last_active > keep as f64
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedCard {
    pub id: i64,
    pub ratio: Option<f64>,
    pub key: String,
    pub cycle: u64,
}

/// A feed as it is remembered: the shuffle, and some cards around the top of the view.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedFeed {
    pub filters: Filters,
    pub seed: String,
    pub last_active: f64,
    pub(crate) cursor: Cursor,
    pub(crate) cards: Vec<SavedCard>,
    /// Position of the card at the top of the view in `cards`, and its distance from it.
    pub(crate) anchor: Option<(usize, f64)>,
}

impl SavedFeed {
    /// `None` when it is damaged.
    fn parse(saved: &Value) -> Option<Self> {
        let saved = saved.as_object()?;
        let field = |key: &str| saved.get(key).unwrap_or(&Value::Null);
        let whole = |value: &Value| to_int(value).and_then(|value| u64::try_from(value).ok());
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
            filters: Filters::deserialize(field("filters")).ok()?,
            seed: field("seed").as_str()?.to_owned(),
            last_active: to_float(field("savedAt"))?,
            cursor: Cursor {
                cycle: whole(field("cycle")).unwrap_or_default(),
                after: field("after").as_str().map(str::to_owned),
            },
            cards,
            anchor,
        })
    }

    fn to_json(&self) -> Value {
        let card = |card: &SavedCard| json!({ "id": card.id, "ar": card.ratio, "k": card.key, "c": card.cycle });
        json!({
            "filters": self.filters,
            "seed": self.seed,
            "savedAt": self.last_active,
            "cycle": self.cursor.cycle,
            "after": self.cursor.after,
            "recent": self.cards.iter().map(card).collect::<Vec<_>>(),
            "anchor_pos": self.anchor.map(|(at, _)| at),
            "anchor_delta": self.anchor.map(|(_, delta)| delta),
        })
    }

    #[must_use]
    pub fn ids(&self) -> Vec<i64> {
        self.cards.iter().map(|card| card.id).collect()
    }
}

/// The remembered feeds, the one that was used last at the front.
#[derive(Debug, Default, PartialEq)]
pub struct SavedFeeds(Vec<SavedFeed>);

impl SavedFeeds {
    /// Reads the file and leaves out what is damaged. Up to version 0.2.0 it held a single
    /// feed.
    #[must_use]
    pub fn parse(file: &Value) -> Self {
        let feeds = match file.get("v").and_then(to_int) {
            Some(1) => std::slice::from_ref(file),
            Some(2) => file["feeds"].as_array().map_or(&[][..], Vec::as_slice),
            _ => &[],
        };
        Self(feeds.iter().filter_map(SavedFeed::parse).collect())
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({ "v": 2, "feeds": self.0.iter().map(SavedFeed::to_json).collect::<Vec<_>>() })
    }

    /// The feed that was used last among those that `fits` accepts.
    pub fn find(&self, fits: impl Fn(&SavedFeed) -> bool) -> Option<&SavedFeed> {
        self.0.iter().find(|feed| fits(feed))
    }

    /// Remembers a feed in place of the one with the same filters.
    pub fn put(&mut self, feed: SavedFeed) {
        self.forget(&feed.filters);
        self.0.insert(0, feed);
        let mut searches = 0;
        self.0.retain(|feed| {
            searches += usize::from(!feed.filters.query.is_empty());
            feed.filters.query.is_empty() || searches <= SEARCHES
        });
    }

    pub fn forget(&mut self, filters: &Filters) {
        self.0.retain(|feed| feed.filters != *filters);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(query: &str, seed: &str) -> SavedFeed {
        SavedFeed {
            filters: Filters {
                query: query.into(),
                ..Filters::default()
            },
            seed: seed.into(),
            last_active: 1000.0,
            cursor: Cursor {
                cycle: 2,
                after: Some("7f".into()),
            },
            cards: vec![SavedCard {
                id: 7,
                ratio: Some(1.5),
                key: "7e".into(),
                cycle: 2,
            }],
            anchor: Some((0, -12.5)),
        }
    }

    fn queries(feeds: &SavedFeeds) -> Vec<&str> {
        let queries = feeds.0.iter().map(|feed| feed.filters.query.as_str());
        queries.collect()
    }

    #[test]
    fn a_feed_is_over_only_when_a_time_is_set() {
        const YEAR: f64 = 365.0 * 86_400.0;
        assert!(!is_over(0.0, YEAR, 0));
        assert!(!is_over(0.0, YEAR, -5), "not a time");
        assert!(!is_over(0.0, 7200.0, 7200));
        assert!(is_over(0.0, 7201.0, 7200));
        assert!(!is_over(0.0, 7201.0, 86_400));
    }

    #[test]
    fn searches_leave_the_feed_without_one_alone() {
        let mut feeds = SavedFeeds::default();
        feeds.put(feed("", "all"));
        for query in ["a", "b", "c", "d", "e", "f"] {
            feeds.put(feed(query, "one"));
        }
        assert_eq!(queries(&feeds), ["f", "e", "d", "c", "b", ""]);
        // Used again: at the front, and there once.
        feeds.put(feed("c", "two"));
        assert_eq!(queries(&feeds), ["c", "f", "e", "d", "b", ""]);
        assert_eq!(feeds.find(|_| true).unwrap().seed, "two");

        feeds.forget(&Filters::default());
        assert_eq!(queries(&feeds), ["c", "f", "e", "d", "b"]);
    }

    #[test]
    fn the_file_brings_them_back() {
        let mut feeds = SavedFeeds::default();
        feeds.put(feed("", "all"));
        feeds.put(SavedFeed {
            anchor: None,
            ..feed("ä", "one")
        });
        assert_eq!(SavedFeeds::parse(&feeds.to_json()), feeds);
    }

    #[test]
    fn what_is_damaged_is_left_out() {
        for text in [
            "[]",
            "{}",
            r#"{"v": 3}"#,
            r#"{"v": 2}"#,
            r#"{"v": 2, "feeds": [5, {}]}"#,
            r#"{"v": 1, "savedAt": null}"#,
        ] {
            let file = serde_json::from_str(text).unwrap();
            assert_eq!(SavedFeeds::parse(&file), SavedFeeds::default(), "{text}");
        }
        let file = json!({ "v": 2, "feeds": [null, feed("", "all").to_json()] });
        assert_eq!(SavedFeeds::parse(&file).0, [feed("", "all")]);
    }
}
