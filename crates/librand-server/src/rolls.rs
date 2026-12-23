//! Rolls with their history, and the feed.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use librand_core::{Batch, Filters, MediaItem, roll as rolling, unix_now};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::api::{Done, done, path_number};
use crate::app::App;
use crate::body::{self, Body};
use crate::error::{ApiError, Reply, blocking};
use crate::item::ItemJson;
use crate::library::FiltersBody;
use crate::settings;

/// Cards after a page whose thumbnails are made in advance.
const FEED_LOOKAHEAD: usize = 60;
const MAX_IDS: usize = 200;
const MAX_FEED_PAGE: usize = 60;
/// Longest seed and cursor of the feed, in characters.
const MAX_FEED_TEXT: usize = 32;

fn some_kind(filters: &Filters) -> Result<(), ApiError> {
    if filters.kinds().is_empty() {
        return Err(ApiError::bad("At least one media type must stay selected"));
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Rolled {
    index: usize,
    count: usize,
}

pub async fn roll(State(app): State<Arc<App>>, Body(filters): Body<FiltersBody>) -> Reply<Rolled> {
    let filters = Filters::from(filters);
    some_kind(&filters)?;
    blocking(move || make_roll(&app, &filters)).await.map(Json)
}

fn make_roll(app: &App, filters: &Filters) -> Result<Rolled, ApiError> {
    let conflict = |detail| Err(ApiError::refused(StatusCode::CONFLICT, detail));
    // Rolls and karma resets happen one after the other, each knowing the last one's picks.
    let mut history = app.history.lock();
    let pool = app.pools.filtered(filters)?;
    if pool.is_empty() {
        return conflict(if app.library.total_count()? > 0 {
            "No library items match the current search and filters."
        } else {
            "The library is empty. Add a folder first."
        });
    }
    let side = |key| settings::current(&app.settings, key);
    let (rows, cols) = rolling::valid_preset(&side("grid_rows"), &side("grid_cols"));
    let now = unix_now();
    let rolled = rolling::roll(
        &app.library,
        &app.settings,
        &pool,
        (rows, cols),
        filters,
        now,
        &mut rand::rng(),
    )?;
    let Some(rolled) = rolled else {
        return conflict("Nothing to roll");
    };
    app.pools.picked(&rolled.picks, now);
    let count = rolled.picks.len();
    let index = history.append(Batch {
        paths: rolled.picks.iter().map(|i| i.path.to_string()).collect(),
        rows,
        cols,
        info: rolled.info,
    })?;
    tracing::info!(roll = index + 1, pool = pool.len(), picks = count, "rolled");
    Ok(Rolled { index, count })
}

#[derive(Serialize)]
pub struct RollJson {
    index: usize,
    count: usize,
    rows: u32,
    cols: u32,
    info: Map<String, Value>,
    items: Vec<ItemJson>,
    /// How many of its files left the library.
    missing: usize,
}

/// `index` counts from the end when it is negative.
pub async fn get_roll(State(app): State<Arc<App>>, Path(index): Path<String>) -> Reply<RollJson> {
    let index = path_number(&index)?;
    let roll = blocking(move || {
        let (index, count, batch) = {
            let history = app.history.lock();
            let count = history.count();
            let index = match usize::try_from(index.unsigned_abs()) {
                Ok(back) if index < 0 => count.checked_sub(back),
                Ok(index) => Some(index),
                Err(_) => None,
            };
            index
                .and_then(|index| Some((index, count, history.batch(index)?.clone())))
                .ok_or_else(|| ApiError::missing("No such roll"))?
        };
        let items = app.library.items_for_paths(&batch.paths)?;
        Ok(RollJson {
            index,
            count,
            rows: batch.rows,
            cols: batch.cols,
            info: batch.info,
            missing: batch.paths.len() - items.len(),
            items: items.iter().map(|item| ItemJson::new(&app, item)).collect(),
        })
    });
    roll.await.map(Json)
}

pub async fn clear_history(State(app): State<Arc<App>>) -> Reply<Done> {
    done(blocking(move || Ok(app.history.lock().clear()?)).await)
}

pub async fn reset_karma(State(app): State<Arc<App>>) -> Reply<Done> {
    let reset = blocking(move || {
        let _rolls = app.history.lock();
        app.library.reset_karma()?;
        app.pools.forget();
        Ok(())
    });
    done(reset.await)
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

#[derive(Serialize)]
pub struct LayoutSet {
    ok: bool,
    memory: Value,
}

pub async fn set_layout(
    State(app): State<Arc<App>>,
    Body(body): Body<LayoutBody>,
) -> Reply<LayoutSet> {
    let (rows, cols) =
        settings::preset(body.rows, body.cols).ok_or_else(settings::unknown_layout)?;
    let memory = blocking(move || {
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
        Ok(memory)
    });
    Ok(Json(LayoutSet {
        ok: true,
        memory: memory.await?,
    }))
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

/// An item as the feed shows it.
#[derive(Serialize)]
pub struct Card {
    #[serde(flatten)]
    item: ItemJson,
    /// The cursor behind this item.
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    /// Its thumbnail's shape (width / height): 0 = there is none, null = not made yet.
    ar: Option<f64>,
}

#[derive(Serialize)]
pub struct FeedJson {
    items: Vec<Card>,
    more: bool,
    pool: usize,
}

/// Endless shuffle of the matching items; read-only (no history, no karma).
///
/// Thumbnails of this page and the next cards that do not exist yet are queued right away.
pub async fn feed(State(app): State<Arc<App>>, Body(body): Body<FeedBody>) -> Reply<FeedJson> {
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

    let feed = blocking(move || {
        let (page, ahead, pool) = app.pools.with_feed(body.seed, filters, |order| {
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
        upcoming.retain(|item| !shapes.contains_key(&item.id));
        app.thumbs.prefetch(&upcoming);
        let card = |(key, item): (String, MediaItem)| Card {
            ar: shapes.get(&item.id).copied(),
            item: ItemJson::new(&app, &item),
            key: Some(key),
        };
        Ok(FeedJson {
            items: page.items.into_iter().map(card).collect(),
            more: page.more,
            pool,
        })
    });
    feed.await.map(Json)
}

#[derive(Deserialize)]
pub struct IdsBody {
    #[serde(deserialize_with = "body::numbers")]
    ids: Vec<i64>,
}

#[derive(Serialize)]
pub struct ItemsJson {
    items: Vec<Card>,
}

/// Current data (with fresh player links) for known ids, in the given order.
pub async fn items(State(app): State<Arc<App>>, Body(body): Body<IdsBody>) -> Reply<ItemsJson> {
    if body.ids.len() > MAX_IDS {
        return Err(ApiError::Invalid(format!("more than {MAX_IDS} ids")));
    }
    let cards = blocking(move || {
        let items = app.library.items_by_ids(&body.ids)?;
        let shapes = app.thumbs.ratios_for(&items)?;
        let card = |item: &MediaItem| Card {
            item: ItemJson::new(&app, item),
            key: None,
            ar: shapes.get(&item.id).copied(),
        };
        Ok(items.iter().map(card).collect())
    });
    Ok(Json(ItemsJson {
        items: cards.await?,
    }))
}
