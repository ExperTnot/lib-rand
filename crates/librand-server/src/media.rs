//! Single items: the file, its thumbnail, removal; and the thumbnail cache.

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use librand_core::thumbs::ThumbStats;
use librand_core::{MediaItem, PrepareState, Priority, ThumbOutcome};
use serde::Serialize;
use tokio::sync::oneshot;

use crate::api::{Done, done, media_id_text, path_number, query_value};
use crate::app::App;
use crate::body::parse_flag;
use crate::error::{ApiError, Reply, blocking};
use crate::files::{self, Wanted};
use crate::item::{content_type, file_name};

fn media_id(uri: &Uri) -> Result<i64, ApiError> {
    path_number(media_id_text(uri.path()))
}

/// The item, if its file really is below the media root.
fn find(app: &App, id: i64) -> Result<MediaItem, ApiError> {
    let item = app
        .library
        .items_by_ids(&[id])?
        .pop()
        .ok_or_else(|| ApiError::missing("Not in the library"))?;
    if app.root.contains(&item.path) {
        Ok(item)
    } else {
        Err(ApiError::refused(
            StatusCode::FORBIDDEN,
            "Outside the media folder",
        ))
    }
}

pub async fn remove(State(app): State<Arc<App>>, uri: Uri) -> Reply<Done> {
    let id = media_id(&uri)?;
    done(
        blocking(move || {
            let item = find(&app, id)?;
            Ok(app.library.remove_paths(&[item.path])?)
        })
        .await,
    )
}

pub async fn file(
    State(app): State<Arc<App>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let id = media_id(&uri)?;
    let download = match query_value(&uri, "download") {
        None => false,
        Some(text) => parse_flag(&text)
            .ok_or_else(|| ApiError::Invalid(format!("not a boolean: {text:?}")))?,
    };
    let wanted = Wanted { method, headers };
    blocking(move || {
        let item = find(&app, id)?;
        let mut response = files::send(Path::new(&*item.path), content_type(&item.path), &wanted)?;
        let kind = if download { "attachment" } else { "inline" };
        if let Ok(value) = files::disposition(kind, file_name(&item.path)).parse() {
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, value);
        }
        Ok(response)
    })
    .await
}

pub async fn thumb(
    State(app): State<Arc<App>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let id = media_id(&uri)?;
    let (sender, outcome) = oneshot::channel();
    // The request holds no thread while it waits. When the client gives up, the job stays:
    // others may wait for it, and it will be asked for again.
    blocking(move || {
        let item = find(&app, id)?;
        app.thumbs.request(&item, Priority::Now, move |outcome| {
            let _ = sender.send(outcome);
        });
        Ok(())
    })
    .await?;
    let Ok(ThumbOutcome::Ready(path)) = outcome.await else {
        let cache = [(CACHE_CONTROL, "private, max-age=600")];
        return Ok((StatusCode::NO_CONTENT, cache).into_response());
    };
    let wanted = Wanted { method, headers };
    let mut response = blocking(move || files::send(&path, "image/jpeg", &wanted)).await?;
    response.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=604800"),
    );
    Ok(response)
}

#[derive(Serialize)]
pub struct Removed {
    removed: u64,
}

pub async fn clear_thumbs(State(app): State<Arc<App>>) -> Reply<Removed> {
    let removed = blocking(move || {
        let removed = app.thumbs.clear()?;
        app.preparer.poke();
        Ok(removed)
    });
    Ok(Json(Removed {
        removed: removed.await?,
    }))
}

#[derive(Serialize)]
pub struct CacheState {
    #[serde(flatten)]
    stats: ThumbStats,
    prepare: PrepareState,
}

pub async fn thumb_stats(State(app): State<Arc<App>>) -> Reply<CacheState> {
    let state = blocking(move || {
        Ok(CacheState {
            stats: app.thumbs.stats()?,
            prepare: app.preparer.state(),
        })
    });
    state.await.map(Json)
}
