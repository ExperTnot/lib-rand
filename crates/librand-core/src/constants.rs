//! File types, layouts and default settings.

use std::ops::RangeInclusive;

use serde_json::{Map, Value, json};

/// Lower-case extensions indexed as video.
#[rustfmt::skip]
pub const VIDEO_EXTS: &[&str] = &[
    ".mp4", ".m4v", ".mkv", ".avi", ".webm", ".mov", ".wmv", ".flv",
    ".mpg", ".mpeg", ".mpe", ".ts", ".m2ts", ".mts", ".vob", ".3gp",
    ".ogv", ".divx", ".asf", ".rm", ".rmvb", ".f4v", ".mxf",
];

/// Lower-case extensions indexed as audio.
#[rustfmt::skip]
pub const AUDIO_EXTS: &[&str] = &[
    ".mp3", ".flac", ".wav", ".ogg", ".oga", ".opus", ".m4a", ".aac",
    ".wma", ".aiff", ".aif", ".ape", ".wv", ".mpc", ".tta", ".ac3",
    ".dts", ".amr", ".au", ".ra",
];

/// Roll layouts as (rows, columns).
#[rustfmt::skip]
pub const GRID_PRESETS: [(u32, u32); 10] = [
    (1, 1), (1, 2), (2, 2), (2, 3), (3, 3), (3, 4), (4, 4), (4, 5), (5, 6), (6, 8),
];

/// Used when a stored layout is not one of [`GRID_PRESETS`].
pub const DEFAULT_PRESET: (u32, u32) = GRID_PRESETS[3];

/// Thumbnail quality names and their widths in pixels.
pub const THUMB_QUALITY: [(&str, u32); 4] = [
    ("Small", 256),
    ("Medium", 384),
    ("Large", 512),
    ("Extra large", 768),
];

/// Automatic rescan choices and their intervals in seconds.
pub const RESCAN_INTERVALS: [(&str, u32); 5] = [
    ("Off", 0),
    ("Every minute", 60),
    ("Every 5 minutes", 300),
    ("Every 15 minutes", 900),
    ("Every hour", 3600),
];

/// How long a feed is kept while nobody uses it, in seconds; 0 is until the next shuffle.
pub const FEED_KEEP: [(&str, u32); 3] = [
    ("Until I shuffle", 0),
    ("1 day", 86_400),
    ("2 hours", 7_200),
];

/// What `half_life_hours` may be.
pub const HALF_LIFE_HOURS: RangeInclusive<f64> = 0.05..=100_000.0;

/// The most that `pool_window_value` may be as a number of items.
pub const MAX_POOL_WINDOW: u32 = 100_000;

pub const MAX_HISTORY_BATCHES: usize = 500;

/// The settings a new installation starts with.
#[must_use]
pub fn default_settings() -> Map<String, Value> {
    let value = json!({
        "paths": [],
        "ignore_case": true,
        "filter_audio": true,
        "filter_video": true,
        "grid_rows": 2,
        "grid_cols": 3,
        "karma_mode": "pool",
        "half_life_hours": 6.0,
        "pool_window_value": 20,
        "pool_window_unit": "percent",
        "theme": "system",
        "thumb_width": 512,
        "card_details": "hover",
        "feed_keep_sec": 0,
        "rescan_on_start": true,
        "rescan_interval_sec": 0,
        "native_video_thumbs": true,
        "ffmpeg_path": "",
        "ffprobe_path": "",
        "custom_players": [],
        "default_player": "",
        "tap_action": "browser",
        "thumb_prepare": false,
    });
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}
