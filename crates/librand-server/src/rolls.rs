//! Rolls with their history, and the feed.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use librand_core::{Batch, Filters, MediaItem, roll as rolling, unix_now};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::path_number;
use crate::app::App;
use crate::body::{self, Body};
use crate::error::{ApiError, Reply, done, reply};
use crate::item::item_json;
use crate::library::FiltersBody;
use crate::settings;

/// Cards after a page whose thumbnails are made in advance.
const FEED_LOOKAHEAD: usize = 60;
const MAX_IDS: usize = 200;
/// Most files read for one request.
const MAX_LENGTHS: usize = 10;
const MAX_FEED_PAGE: usize = 60;
/// Longest seed and cursor of the feed, in characters.
const MAX_FEED_TEXT: usize = 32;

fn some_kind(filters: &Filters) -> Result<(), ApiError> {
    if filters.kinds().is_empty() {
        return Err(ApiError::bad("At least one media type must stay selected"));
    }
    Ok(())
}

pub async fn roll(State(app): State<Arc<App>>, Body(filters): Body<FiltersBody>) -> Reply {
    let filters = Filters::from(filters);
    some_kind(&filters)?;
    reply(move || {
        // Rolls and karma resets happen one after the other, each knowing the last one's
        // picks.
        let mut history = app.history.lock();
        let side = |key| settings::current(&app.settings, key);
        let preset = rolling::valid_preset(&side("grid_rows"), &side("grid_cols"));
        let rolled = rolling::roll(
            &app.library,
            &app.settings,
            &filters,
            preset,
            unix_now(),
            &mut rand::rng(),
        )?;
        let Some(rolled) = rolled else {
            let detail = if app.library.total_count()? > 0 {
                "No library items match the current search and filters."
            } else {
                "The library is empty. Add a folder first."
            };
            return Err(ApiError::refused(StatusCode::CONFLICT, detail));
        };
        let index = history.append(rolled.batch)?;
        Ok(json!({ "index": index, "count": rolled.picks.len() }))
    })
    .await
}

/// `index` counts from the end when it is negative.
pub async fn get_roll(State(app): State<Arc<App>>, Path(index): Path<String>) -> Reply {
    let index = path_number(&index)?;
    reply(move || {
        let (index, count, batch) = {
            let history = app.history.lock();
            let batches = history.batches();
            let count = batches.len();
            let index = match usize::try_from(index.unsigned_abs()) {
                Ok(back) if index < 0 => count.checked_sub(back),
                Ok(index) => Some(index),
                Err(_) => None,
            };
            index
                .and_then(|index| Some((index, count, batches.get(index)?.clone())))
                .ok_or_else(|| ApiError::missing("No such roll"))?
        };
        let items = app.library.items_for_paths(&batch.paths)?;
        let lengths = app.thumbs.known_lengths(&items)?;
        let shown = items
            .iter()
            .map(|item| item_json(&app, item, lengths.get(&item.id)));
        Ok(json!({
            "index": index,
            "count": count,
            "rows": batch.rows,
            "cols": batch.cols,
            "info": batch.info,
            "items": shown.collect::<Vec<_>>(),
            // How many of its files left the library.
            "missing": batch.paths.len() - items.len(),
        }))
    })
    .await
}

/// All stored rolls without their items, the newest first; read-only. What an old roll
/// does not know is null.
pub async fn past_rolls(State(app): State<Arc<App>>) -> Reply {
    reply(move || {
        let history = app.history.lock();
        let rolls = history.batches().iter().enumerate().rev();
        let rolls = rolls.map(|(index, Batch { paths, info, .. })| {
            json!({
                "index": index,
                "rolled": info.get("rolled"),
                "query": info.get("query"),
                "ignore_case": info.get("ignore_case"),
                "video": info.get("video"),
                "audio": info.get("audio"),
                "items": paths.len(),
            })
        });
        Ok(json!({ "rolls": rolls.collect::<Vec<_>>() }))
    })
    .await
}

pub async fn clear_history(State(app): State<Arc<App>>) -> Reply {
    reply(move || {
        app.history.lock().clear()?;
        Ok(done())
    })
    .await
}

pub async fn reset_karma(State(app): State<Arc<App>>) -> Reply {
    reply(move || {
        let _rolls = app.history.lock();
        app.library.reset_karma()?;
        Ok(done())
    })
    .await
}

#[derive(Deserialize)]
pub struct LayoutBody {
    #[serde(deserialize_with = "body::number")]
    rows: i64,
    #[serde(deserialize_with = "body::number")]
    cols: i64,
    /// The roll on the screen, if any.
    #[serde(default = "no_batch", deserialize_with = "body::number")]
    batch: i64,
}

fn no_batch() -> i64 {
    -1
}

pub async fn set_layout(State(app): State<Arc<App>>, Body(body): Body<LayoutBody>) -> Reply {
    let (rows, cols) =
        settings::preset(body.rows, body.cols).ok_or_else(settings::unknown_layout)?;
    reply(move || {
        let memory = settings::current(&app.settings, "layout_memory");
        let mut history = app.history.lock();
        if let Ok(batch) = usize::try_from(body.batch)
            && memory != "creation"
        {
            history.set_batch_layout(batch, rows, cols)?;
        }
        app.settings.set_many([
            ("grid_rows".to_owned(), rows.into()),
            ("grid_cols".to_owned(), cols.into()),
        ]);
        Ok(json!({ "ok": true, "memory": memory }))
    })
    .await
}

#[derive(Deserialize)]
pub struct FeedBody {
    #[serde(flatten)]
    filters: FiltersBody,
    seed: String,
    #[serde(default, deserialize_with = "body::number")]
    cycle: i64,
    #[serde(default)]
    after: Option<String>,
    #[serde(default = "feed_page", deserialize_with = "body::number")]
    limit: i64,
}

fn feed_page() -> i64 {
    24
}

/// An item as the feed shows it. `key` is the cursor behind it, `shape` that of its
/// thumbnail (width / height): 0 = there is none, null = not made yet.
fn card(
    app: &App,
    item: &MediaItem,
    key: Option<&str>,
    shape: Option<&f64>,
    length: Option<&f64>,
) -> Value {
    let mut card = item_json(app, item, length);
    if let Some(key) = key {
        card["key"] = json!(key);
    }
    card["ar"] = json!(shape);
    card
}

/// Endless shuffle of the matching items; read-only (no history, no karma).
///
/// Thumbnails of this page and the next cards that do not exist yet are queued right away.
pub async fn feed(State(app): State<Arc<App>>, Body(body): Body<FeedBody>) -> Reply {
    let invalid = |what: &str| ApiError::Invalid(format!("{what} is out of range"));
    let characters = |text: &String| text.chars().count();
    let limit = usize::try_from(body.limit)
        .ok()
        .filter(|limit| (1..=MAX_FEED_PAGE).contains(limit))
        .ok_or_else(|| invalid("limit"))?;
    let cycle = u64::try_from(body.cycle).map_err(|_| invalid("cycle"))?;
    if !(1..=MAX_FEED_TEXT).contains(&characters(&body.seed)) {
        return Err(invalid("seed"));
    }
    if body.after.as_ref().map_or(0, characters) > MAX_FEED_TEXT {
        return Err(invalid("after"));
    }
    let filters = Filters::from(body.filters);
    some_kind(&filters)?;

    reply(move || {
        let (page, ahead, pool) = app.feeds.with(body.seed, filters, |order| {
            let page = order.page(cycle, body.after.as_deref(), limit);
            let ahead = match page.items.last() {
                Some((key, _)) if page.more => order.page(cycle, Some(key), FEED_LOOKAHEAD).items,
                _ => Vec::new(),
            };
            (page, ahead, order.pool().len())
        })?;
        let mut upcoming: Vec<MediaItem> = page
            .items
            .iter()
            .chain(&ahead)
            .map(|(_, item)| item.clone())
            .collect();
        let shapes = app.thumbs.ratios_for(&upcoming)?;
        let lengths = app.thumbs.known_lengths(&upcoming)?;
        upcoming.retain(|item| !shapes.contains_key(&item.id));
        app.thumbs.prefetch(&upcoming);
        let cards = page.items.iter();
        let cards = cards.map(|(key, item)| {
            let (shape, length) = (shapes.get(&item.id), lengths.get(&item.id));
            card(&app, item, Some(key), shape, length)
        });
        Ok(json!({ "items": cards.collect::<Vec<_>>(), "more": page.more, "pool": pool }))
    })
    .await
}

#[derive(Deserialize)]
pub struct IdsBody {
    #[serde(deserialize_with = "body::numbers")]
    ids: Vec<i64>,
}

/// Current data (with fresh player links) for known ids, in the given order.
pub async fn items(State(app): State<Arc<App>>, Body(body): Body<IdsBody>) -> Reply {
    if body.ids.len() > MAX_IDS {
        return Err(ApiError::Invalid(format!("more than {MAX_IDS} ids")));
    }
    reply(move || {
        let items = app.library.items_by_ids(&body.ids)?;
        let shapes = app.thumbs.ratios_for(&items)?;
        let lengths = app.thumbs.known_lengths(&items)?;
        let cards = items.iter();
        let cards = cards.map(|item| {
            let (shape, length) = (shapes.get(&item.id), lengths.get(&item.id));
            card(&app, item, None, shape, length)
        });
        Ok(json!({ "items": cards.collect::<Vec<_>>() }))
    })
    .await
}

/// How long the items play, by id: 0 when a file does not tell. Reads the files.
pub async fn lengths(State(app): State<Arc<App>>, Body(body): Body<IdsBody>) -> Reply {
    if body.ids.len() > MAX_LENGTHS {
        return Err(ApiError::Invalid(format!("more than {MAX_LENGTHS} ids")));
    }
    reply(move || {
        let mut items = app.library.items_by_ids(&body.ids)?;
        items.retain(|item| app.root.contains(&item.path));
        let lengths: HashMap<i64, f64> = items
            .iter()
            .map(|item| (item.id, app.thumbs.length(item).unwrap_or(0.0)))
            .collect();
        Ok(json!({ "lengths": lengths }))
    })
    .await
}
