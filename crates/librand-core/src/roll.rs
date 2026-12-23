//! The karmic roll and the endless feed.

use std::collections::HashMap;
use std::sync::Arc;

use blake2::digest::consts::U8;
use blake2::{Blake2b, Digest};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rand::Rng;
use serde_json::{Value, json};

use crate::compat::{float_general, hex, to_int};
use crate::constants::{DEFAULT_PRESET, GRID_PRESETS};
use crate::karma::{KarmaMode, KarmicSampler};
use crate::library::{Library, LibraryError, MediaItem};
use crate::search::Filters;
use crate::store::{Batch, SettingsStore};

const TIMES: char = '\u{d7}';

/// A layout as text, such as `2×3`.
#[must_use]
pub fn preset_text(rows: u32, cols: u32) -> String {
    format!("{rows}{TIMES}{cols}")
}

/// The stored layout if it is one of [`GRID_PRESETS`], else [`DEFAULT_PRESET`].
#[must_use]
pub fn valid_preset(rows: &Value, cols: &Value) -> (u32, u32) {
    let side = |value| u32::try_from(to_int(value)?).ok();
    side(rows)
        .zip(side(cols))
        .filter(|preset| GRID_PRESETS.contains(preset))
        .unwrap_or(DEFAULT_PRESET)
}

/// Number of recent picks to hold back: a share of the library when `unit` is
/// `"percent"`, else `value` itself. At least 1.
fn pool_window(value: i64, unit: &str, total: usize) -> u32 {
    let window = if unit == "percent" {
        let percent = value.clamp(1, 100) as f64;
        let share = (total as f64 * percent / 100.0).round_ties_even();
        to_int(&share.into()).unwrap_or(i64::MAX)
    } else {
        value
    };
    u32::try_from(window.max(1)).unwrap_or(u32::MAX)
}

fn window_setting(settings: &SettingsStore) -> (i64, String) {
    (
        settings.int_or("pool_window_value", 20),
        settings.text_or("pool_window_unit", "percent"),
    )
}

/// The sampler described by the settings, knowing the recent picks among `items`, which
/// are all that the library has.
#[must_use]
pub fn make_sampler(settings: &SettingsStore, items: &[MediaItem]) -> KarmicSampler {
    let (value, unit) = window_setting(settings);
    let mut sampler = KarmicSampler::new(
        KarmaMode::from_setting(&settings.text_or("karma_mode", "pool")),
        settings.float_or("half_life_hours", 6.0).max(0.05),
        pool_window(value, &unit, items.len()),
    );
    if sampler.mode == KarmaMode::Pool {
        sampler.recent_ranks = recent_pick_ranks(items, sampler.pool_window);
    }
    sampler
}

/// Ids of the `limit` most recent picks with their rank, 0 being the latest.
fn recent_pick_ranks(items: &[MediaItem], limit: u32) -> HashMap<i64, u32> {
    let mut picked: Vec<&MediaItem> = items.iter().filter(|item| item.last_picked > 0.0).collect();
    picked.sort_by(|a, b| b.last_picked.total_cmp(&a.last_picked));
    picked.iter().map(|item| item.id).zip(0..limit).collect()
}

/// The randomness settings in words, as stored with each roll.
#[must_use]
pub fn randomness_description(settings: &SettingsStore, sampler: &KarmicSampler) -> String {
    if sampler.mode == KarmaMode::Time {
        let hours = float_general(settings.float_or("half_life_hours", 6.0));
        return format!("Time cooldown — half-life {hours} h");
    }
    let (value, unit) = window_setting(settings);
    let unit = if unit == "percent" {
        "% of library"
    } else {
        "rolls"
    };
    format!(
        "Pool window — last {value} {unit} (≈{} items)",
        sampler.pool_window
    )
}

/// A finished roll.
#[derive(Clone, Debug)]
pub struct Roll {
    pub picks: Vec<MediaItem>,
    /// The roll as the history keeps it.
    pub batch: Batch,
}

/// Picks `rows * cols` of the items that `filters` let through and records the picks at
/// `now` (Unix seconds). `None` when there is nothing to pick from.
pub fn roll(
    library: &Library,
    settings: &SettingsStore,
    filters: &Filters,
    (rows, cols): (u32, u32),
    now: f64,
    rng: &mut impl Rng,
) -> Result<Option<Roll>, LibraryError> {
    let items = library.items()?;
    let pool: Vec<&MediaItem> = filters.select(&items).collect();
    let sampler = make_sampler(settings, &items);
    let wanted = usize::try_from(rows.saturating_mul(cols)).unwrap_or(usize::MAX);
    let picks = sampler.sample(&pool, wanted, now, rng);
    let pool = pool.len();
    // Let go of, or the library would have to copy its items to note the picks.
    drop(items);
    if picks.is_empty() {
        return Ok(None);
    }
    let ids: Vec<i64> = picks.iter().map(|item| item.id).collect();
    library.record_picks(&ids, now)?;
    let info = [
        ("query", json!(filters.query)),
        ("ignore_case", json!(filters.ignore_case)),
        ("audio", json!(filters.audio)),
        ("video", json!(filters.video)),
        (
            "randomness",
            json!(randomness_description(settings, &sampler)),
        ),
        ("layout", json!(preset_text(rows, cols))),
        ("rolled", json!(local_time(now))),
        ("pool_size", json!(pool)),
    ];
    let batch = Batch {
        paths: picks.iter().map(|item| item.path.to_string()).collect(),
        rows,
        cols,
        info: info
            .map(|(key, value)| (key.to_owned(), value))
            .into_iter()
            .collect(),
    };
    tracing::info!(pool, picks = picks.len(), rows, cols, "rolled");
    Ok(Some(Roll { picks, batch }))
}

/// `YYYY-mm-dd HH:MM:SS` in the local time zone.
fn local_time(now: f64) -> String {
    to_int(&now.floor().into())
        .and_then(|secs| Timestamp::from_second(secs).ok())
        .map(|time| {
            time.to_zoned(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

/// One page of the feed.
#[derive(Clone, Debug)]
pub struct FeedPage {
    /// Each item with its key; the last key is the cursor for the next page.
    pub items: Vec<(String, MediaItem)>,
    /// Whether the cycle has items after this page.
    pub more: bool,
}

/// An endless shuffle of a pool: a stable order per seed and cycle, paged by key.
///
/// A cursor (a key) instead of an offset keeps pages disjoint when items are added or
/// removed mid-session. The order of the current cycle is cached, so paging through a
/// large library hashes it once per cycle. The feed never touches history or karma.
#[derive(Clone, Debug)]
pub struct FeedOrder {
    pool: Arc<[MediaItem]>,
    seed: String,
    /// The sorted cycle: each key with its item's position in the pool.
    sorted: Option<(u64, Vec<(FeedKey, usize)>)>,
}

type FeedKey = [u8; 8];

fn feed_key(seed: &str, cycle: u64, id: i64) -> FeedKey {
    Blake2b::<U8>::digest(format!("{seed}:{cycle}:{id}")).into()
}

impl FeedOrder {
    #[must_use]
    pub fn new(pool: impl Into<Arc<[MediaItem]>>, seed: impl Into<String>) -> Self {
        Self {
            pool: pool.into(),
            seed: seed.into(),
            sorted: None,
        }
    }

    #[must_use]
    pub fn pool(&self) -> &[MediaItem] {
        &self.pool
    }

    /// Continues the same shuffle over a changed pool.
    pub fn set_pool(&mut self, pool: impl Into<Arc<[MediaItem]>>) {
        self.pool = pool.into();
        self.sorted = None;
    }

    /// Up to `limit` items of `cycle` that come after the key `after` (from the start of
    /// the cycle when `None` or empty).
    pub fn page(&mut self, cycle: u64, after: Option<&str>, limit: usize) -> FeedPage {
        let Self { pool, seed, sorted } = self;
        if sorted
            .as_ref()
            .is_some_and(|(sorted_cycle, _)| *sorted_cycle != cycle)
        {
            *sorted = None;
        }
        let (_, order) = sorted.get_or_insert_with(|| {
            let keyed =
                |(index, item): (usize, &MediaItem)| (feed_key(seed, cycle, item.id), index);
            let mut order: Vec<_> = pool.iter().enumerate().map(keyed).collect();
            order.sort_unstable();
            (cycle, order)
        });
        let start = match after {
            Some(after) if !after.is_empty() => {
                order.partition_point(|(key, _)| hex(key).as_str() <= after)
            }
            _ => 0,
        };
        let end = start.saturating_add(limit).min(order.len());
        let items = order[start..end]
            .iter()
            .map(|(key, index)| (hex(key), pool[*index].clone()))
            .collect();
        FeedPage {
            items,
            more: end < order.len(),
        }
    }
}
