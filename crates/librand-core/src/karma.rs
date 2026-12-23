//! The karmic dice: weighted sampling without replacement that avoids recent picks.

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

/// Draws items so that recently and often picked ones come up less.
#[derive(Clone, Debug)]
pub struct KarmicSampler {
    pub mode: KarmaMode,
    pub half_life_hours: f64,
    /// Number of recent picks that are held back ([`KarmaMode::Pool`]), at least 1.
    pub pool_window: u32,
    pub popularity_penalty: f64,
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
            popularity_penalty: POPULARITY_PENALTY,
            recent_ranks: HashMap::new(),
        }
    }

    fn base_weight(&self, item: &MediaItem, now: f64) -> f64 {
        if self.mode == KarmaMode::Time {
            let age_hours = ((now - item.last_picked) / 3600.0).max(0.0);
            let x = age_hours / self.half_life_hours - 1.0;
            let freshness = 1.0 / (1.0 + (-4.0 * x).exp());
            return 0.002 + 0.998 * freshness;
        }
        match self.recent_ranks.get(&item.id) {
            Some(&rank) if rank < self.pool_window => {
                let t = f64::from(rank) / f64::from((self.pool_window - 1).max(1));
                let smoothstep = t * t * (3.0 - 2.0 * t);
                0.001 + 0.999 * smoothstep
            }
            _ => 1.0,
        }
    }

    /// The item's share in the draw at time `now` (Unix seconds).
    #[must_use]
    pub fn weight(&self, item: &MediaItem, now: f64) -> f64 {
        let mut weight = self.base_weight(item, now);
        if self.popularity_penalty > 0.0 && item.pick_count != 0 {
            weight /= 1.0 + self.popularity_penalty * item.pick_count as f64;
        }
        weight.max(MIN_WEIGHT)
    }

    /// Draws up to `n` different items, in the order they were drawn.
    pub fn sample(
        &self,
        items: &[MediaItem],
        n: usize,
        now: f64,
        rng: &mut impl Rng,
    ) -> Vec<MediaItem> {
        if n == 0 || items.is_empty() {
            return Vec::new();
        }
        let mut weights: Vec<f64> = items.iter().map(|item| self.weight(item, now)).collect();
        let mut pool: Vec<usize> = (0..items.len()).collect();
        let mut picked = Vec::with_capacity(n.min(items.len()));
        while picked.len() < n && !pool.is_empty() {
            let roll = rng.random::<f64>() * precise_sum(&weights);
            let mut acc = 0.0;
            let chosen = weights
                .iter()
                .position(|weight| {
                    acc += weight;
                    roll <= acc
                })
                .unwrap_or(pool.len() - 1);
            picked.push(items[pool.remove(chosen)].clone());
            weights.remove(chosen);
        }
        picked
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
