//! The karmic dice: weighted sampling without replacement that avoids recent picks.

use std::borrow::Borrow;
use std::collections::HashMap;

use rand::{Rng, RngExt};

use crate::library::MediaItem;

const MIN_WEIGHT: f64 = 0.0005;
const POPULARITY_PENALTY: f64 = 0.02;

/// How a pick loses and regains its chance to be rolled again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KarmaMode {
    /// The most recent picks (by rank) are pushed out; the weight ramps back to full at
    /// the edge of the window.
    Pool,
    /// The weight recovers over time around a half-life.
    Time,
}

impl KarmaMode {
    /// Reads the `karma_mode` setting; anything unknown means [`KarmaMode::Pool`].
    #[must_use]
    pub fn from_setting(text: &str) -> Self {
        if text == "time" {
            Self::Time
        } else {
            Self::Pool
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pool => "pool",
            Self::Time => "time",
        }
    }
}

/// The chance of the pick of this `rank` (0 is the latest) while the last `window` ones are
/// held back; 1 is the chance of an item that was not picked lately.
#[must_use]
pub fn chance_by_rank(rank: f64, window: f64) -> f64 {
    if rank >= window {
        return 1.0;
    }
    let t = (rank / (window - 1.0).max(1.0)).min(1.0);
    let smoothstep = t * t * (3.0 - 2.0 * t);
    0.001 + 0.999 * smoothstep
}

/// The chance of an item this many half-lives after it was picked.
#[must_use]
pub fn chance_by_age(half_lives: f64) -> f64 {
    let freshness = 1.0 / (1.0 + (-4.0 * (half_lives - 1.0)).exp());
    0.002 + 0.998 * freshness
}

/// Draws items so that recently and often picked ones come up less.
#[derive(Clone, Debug)]
pub struct KarmicSampler {
    pub mode: KarmaMode,
    pub half_life_hours: f64,
    /// Number of recent picks that are held back ([`KarmaMode::Pool`]), at least 1.
    pub pool_window: u32,
    /// Item id to rank, 0 being the most recent pick.
    pub recent_ranks: HashMap<i64, u32>,
}

impl KarmicSampler {
    #[must_use]
    pub fn new(mode: KarmaMode, half_life_hours: f64, pool_window: u32) -> Self {
        Self {
            mode,
            half_life_hours,
            pool_window: pool_window.max(1),
            recent_ranks: HashMap::new(),
        }
    }

    fn base_weight(&self, item: &MediaItem, now: f64) -> f64 {
        if self.mode == KarmaMode::Time {
            let age_hours = ((now - item.last_picked) / 3600.0).max(0.0);
            return chance_by_age(age_hours / self.half_life_hours);
        }
        self.recent_ranks.get(&item.id).map_or(1.0, |&rank| {
            chance_by_rank(rank.into(), self.pool_window.into())
        })
    }

    /// The item's share in the draw at time `now` (Unix seconds).
    #[must_use]
    pub fn weight(&self, item: &MediaItem, now: f64) -> f64 {
        let penalty = 1.0 + POPULARITY_PENALTY * item.pick_count as f64;
        (self.base_weight(item, now) / penalty).max(MIN_WEIGHT)
    }

    /// Draws up to `n` different items, in the order they were drawn.
    pub fn sample(
        &self,
        items: &[impl Borrow<MediaItem>],
        n: usize,
        now: f64,
        rng: &mut impl Rng,
    ) -> Vec<MediaItem> {
        // Drawn items stay in the list, with no weight left.
        let mut weights: Vec<f64> = items
            .iter()
            .map(|item| self.weight(item.borrow(), now))
            .collect();
        let mut total = precise_sum(&weights);
        let mut draw = || {
            let roll = rng.random::<f64>() * total;
            let mut acc = 0.0;
            let mut last = None;
            for (index, weight) in weights.iter().enumerate().filter(|(_, w)| **w > 0.0) {
                acc += weight;
                last = Some(index);
                if roll <= acc {
                    break;
                }
            }
            total -= std::mem::take(&mut weights[last?]);
            Some(items[last?].borrow().clone())
        };
        (0..n).map_while(|_| draw()).collect()
    }
}

/// Compensated (Neumaier) sum, so a large pool adds up without drift.
fn precise_sum(values: &[f64]) -> f64 {
    let (mut sum, mut lost) = (0.0_f64, 0.0_f64);
    for &value in values {
        let next = sum + value;
        lost += if sum.abs() >= value.abs() {
            (sum - next) + value
        } else {
            (value - next) + sum
        };
        sum = next;
    }
    if lost.is_finite() { sum + lost } else { sum }
}
