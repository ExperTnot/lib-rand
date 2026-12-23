//! The settings the page may read and change.

use librand_core::SettingsStore;
use librand_core::compat::{is_truthy, to_float, to_int};
use librand_core::constants::{GRID_PRESETS, RESCAN_INTERVALS, THUMB_QUALITY, default_settings};
use serde_json::{Map, Value, json};

use crate::error::ApiError;

const FLAGS: [&str; 5] = [
    "ignore_case",
    "filter_audio",
    "filter_video",
    "rescan_on_start",
    "thumb_prepare",
];
const CHOICES: [(&str, &[&str]); 6] = [
    ("layout_memory", &["sticky", "creation"]),
    ("karma_mode", &["pool", "time"]),
    ("pool_window_unit", &["percent", "count"]),
    ("theme", &["system", "dark", "light"]),
    ("card_details", &["hover", "always", "never"]),
    ("tap_action", &["browser", "vlc", "infuse", "menu"]),
];
const NUMBERS: [&str; 6] = [
    "grid_rows",
    "grid_cols",
    "half_life_hours",
    "pool_window_value",
    "thumb_width",
    "rescan_interval_sec",
];

const MAX_HALF_LIFE_HOURS: u16 = 24 * 365;

/// The setting, or its default when it is missing or null.
#[must_use]
pub fn current(settings: &SettingsStore, key: &str) -> Value {
    settings
        .get(key)
        .filter(|value| !value.is_null())
        .or_else(|| match key {
            "tap_action" => Some(json!("browser")),
            "thumb_prepare" => Some(json!(false)),
            _ => default_settings().get(key).cloned(),
        })
        .unwrap_or_default()
}

/// Everything the page knows about.
#[must_use]
pub fn all(settings: &SettingsStore) -> Map<String, Value> {
    let choices = CHOICES.iter().map(|(key, _)| *key);
    FLAGS
        .into_iter()
        .chain(choices)
        .chain(NUMBERS)
        .map(|key| (key.to_owned(), current(settings, key)))
        .collect()
}

/// Checks and tidies values sent by the page. One bad value refuses them all.
pub fn validate(
    settings: &SettingsStore,
    values: Map<String, Value>,
) -> Result<Map<String, Value>, ApiError> {
    let clean = values
        .into_iter()
        .map(|(key, value)| validate_one(&key, &value).map(|value| (key, value)))
        .collect::<Result<Map<_, _>, _>>()?;
    if clean.contains_key("grid_rows") || clean.contains_key("grid_cols") {
        let side = |key| {
            let value = clean.get(key).cloned();
            to_int(&value.unwrap_or_else(|| current(settings, key))).unwrap_or(0)
        };
        if preset(side("grid_rows"), side("grid_cols")).is_none() {
            return Err(unknown_layout());
        }
    }
    Ok(clean)
}

/// The layout if there is such a one.
#[must_use]
pub fn preset(rows: i64, cols: i64) -> Option<(u32, u32)> {
    let preset = (u32::try_from(rows).ok()?, u32::try_from(cols).ok()?);
    GRID_PRESETS.contains(&preset).then_some(preset)
}

#[must_use]
pub fn unknown_layout() -> ApiError {
    ApiError::bad("Unknown layout")
}

fn validate_one(key: &str, value: &Value) -> Result<Value, ApiError> {
    let invalid = || ApiError::bad(format!("Invalid value for {key}"));
    if FLAGS.contains(&key) {
        return Ok(is_truthy(value).into());
    }
    if let Some((_, choices)) = CHOICES.iter().find(|(name, _)| *name == key) {
        let known = value.as_str().is_some_and(|text| choices.contains(&text));
        return known.then(|| value.clone()).ok_or_else(invalid);
    }
    if !NUMBERS.contains(&key) {
        return Err(ApiError::bad(format!("Unknown setting {key}")));
    }
    if key == "half_life_hours" {
        let hours = to_float(value).filter(|hours| hours.is_finite());
        let hours = hours.ok_or_else(invalid)?;
        // The limit is stored as a whole number, as it always was.
        return Ok(if hours >= f64::from(MAX_HALF_LIFE_HOURS) {
            MAX_HALF_LIFE_HOURS.into()
        } else {
            hours.max(0.05).into()
        });
    }
    let number = saturating_int(value).ok_or_else(invalid)?;
    Ok(match key {
        "pool_window_value" => number.clamp(1, 100_000).into(),
        "thumb_width" => THUMB_QUALITY
            .iter()
            .map(|(_, width)| *width)
            .min_by_key(|width| i64::from(*width).abs_diff(number))
            .into(),
        "rescan_interval_sec" => {
            let known = |(_, seconds): &(_, u32)| i64::from(*seconds) == number;
            if RESCAN_INTERVALS.iter().any(known) {
                number.into()
            } else {
                0.into()
            }
        }
        _ => number.into(),
    })
}

/// Like [`to_int`], with numbers beyond 64 bits as the largest there is.
fn saturating_int(value: &Value) -> Option<i64> {
    to_int(value).or_else(|| {
        let number = value.as_f64()?;
        Some(if number > 0.0 { i64::MAX } else { i64::MIN })
    })
}
