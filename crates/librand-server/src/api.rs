//! Routes, and the checks every request passes first.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Query, Request, State};
use axum::http::header::{CACHE_CONTROL, COOKIE, HOST, ORIGIN, SET_COOKIE};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::App;
use crate::auth::{SESSION_COOKIE, SESSION_TTL_S, now};
use crate::body::Body;
use crate::error::{ApiError, done};
use crate::item::link_purpose;
use crate::{assets, library, media, rolls};

/// How much of a refused request is read, in bytes, and for how long. The page sends less.
const REFUSED_BODY: usize = 64 << 10;
const REFUSED_BODY_WAIT: Duration = Duration::from_secs(5);
const LOGIN_FAIL_DELAY: Duration = Duration::from_secs(1);

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(assets::index))
        .route("/static/{*path}", get(assets::file))
        .route("/api/auth", get(auth))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/state", get(library::state))
        .route("/api/settings", post(library::set_settings))
        .route("/api/count", post(library::count))
        .route("/api/roll", post(rolls::roll))
        .route(
            "/api/history",
            get(rolls::past_rolls).delete(rolls::clear_history),
        )
        .route("/api/history/{index}", get(rolls::get_roll))
        .route("/api/layout", post(rolls::set_layout))
        .route("/api/feed", post(rolls::feed))
        .route("/api/items", post(rolls::items))
        .route("/api/lengths", post(rolls::lengths))
        .route("/api/karma/reset", post(rolls::reset_karma))
        .route("/api/scan", get(library::scan_status).post(library::scan))
        .route("/api/browse", get(library::browse))
        .route("/api/folders", post(library::add_folder))
        .route("/api/folders/remove", post(library::remove_folder))
        .route("/api/thumbs/clear", post(media::clear_thumbs))
        .route("/api/thumbs/stats", get(media::thumb_stats))
        .route("/api/media/{id}", delete(media::remove))
        .route("/api/media/{id}/thumb", get(media::thumb))
        .route("/api/media/{id}/file/{name}", get(media::file))
        .fallback(async || ApiError::missing("Not Found"))
        .method_not_allowed_fallback(async || {
            ApiError::refused(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed")
        })
        .layer(from_fn_with_state(Arc::clone(&app), guard))
        .with_state(app)
}

/// Refuses writes from other sites, then everything under `/api/` without a login. Runs
/// before routing decides anything, so new routes are guarded, too.
async fn guard(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    if !request.method().is_safe() && is_cross_site(request.headers()) {
        let error = ApiError::refused(StatusCode::FORBIDDEN, "Cross-site request refused");
        return refuse(request, error).await;
    }
    let path = request.uri().path();
    let is_open = !path.starts_with("/api/") || path == "/api/auth" || path == "/api/login";
    if !is_open && !has_link(&app, request.uri()) && !has_session(&app, request.headers()) {
        let error = ApiError::refused(StatusCode::UNAUTHORIZED, "Login required");
        return refuse(request, error).await;
    }
    // Ask every time: an update shows at once and costs one small answer.
    let is_page = path == "/" || path.starts_with("/static/");
    let mut response = next.run(request).await;
    if is_page {
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    response
}

/// Answers without a handler, but only once the body has arrived: the connection is closed
/// while a part is missing, and the client may then never see the answer.
async fn refuse(request: Request, error: ApiError) -> Response {
    let body = axum::body::to_bytes(request.into_body(), REFUSED_BODY);
    // Whether it could be read does not matter.
    let _ = tokio::time::timeout(REFUSED_BODY_WAIT, body).await;
    error.into_response()
}

/// Browsers send `Origin` with every cross-site write.
fn is_cross_site(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(ORIGIN).filter(|origin| !origin.is_empty()) else {
        return false;
    };
    let site = origin.to_str().ok().and_then(|origin| {
        let (_, rest) = origin.split_once("://")?;
        rest.split(['/', '?', '#']).next()
    });
    let host = headers.get(HOST).and_then(|host| host.to_str().ok());
    site.is_none() || site != host
}

fn has_session(app: &App, headers: &HeaderMap) -> bool {
    if !app.auth_required {
        return true;
    }
    let cookies = headers.get_all(COOKIE).iter();
    let token = cookies
        .flat_map(|cookies| cookies.as_bytes().split(|byte| *byte == b';'))
        .filter_map(|cookie| str::from_utf8(cookie).ok()?.split_once('='))
        .rfind(|(name, _)| name.trim() == SESSION_COOKIE);
    token.is_some_and(|(_, token)| app.signer.verify("session", token.trim(), now()))
}

/// Whether the URL is a player link with a valid token for that very file.
fn has_link(app: &App, uri: &Uri) -> bool {
    let path = uri.path();
    path.starts_with("/api/media/")
        && path.contains("/file/")
        && query_value(uri, "t").is_some_and(|token| {
            let purpose = link_purpose(media_id_text(path));
            app.signer.verify(&purpose, &token, now())
        })
}

/// The id in `/api/media/{id}...`, as it is written there. The guard and the handlers both
/// use this, so a token never opens another file than the one it was checked for.
pub fn media_id_text(path: &str) -> &str {
    path.split('/').nth(3).unwrap_or_default()
}

/// The last value given for `name` in the query string.
pub fn query_value(uri: &Uri, name: &str) -> Option<String> {
    let Query(pairs) = Query::<Vec<(String, String)>>::try_from_uri(uri).ok()?;
    pairs
        .into_iter()
        .rfind(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// A number in a path.
pub fn path_number(text: &str) -> Result<i64, ApiError> {
    text.parse()
        .map_err(|_| ApiError::Invalid(format!("not a whole number: {text:?}")))
}

async fn auth(State(app): State<Arc<App>>, headers: HeaderMap) -> Json<Value> {
    Json(json!({ "required": app.auth_required, "ok": has_session(&app, &headers) }))
}

#[derive(Deserialize)]
struct LoginBody {
    password: String,
}

async fn login(
    State(app): State<Arc<App>>,
    extensions: Extensions,
    Body(body): Body<LoginBody>,
) -> Result<Response, ApiError> {
    if !app.auth_required {
        return Ok(Json(done()).into_response());
    }
    let client = extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|client| client.ip());
    // Held during the delay, or many guesses at once would get around it.
    let _slot = app.login_slots.acquire().await;
    if !app.signer.check_password(&body.password) {
        tracing::warn!(?client, "failed login");
        tokio::time::sleep(LOGIN_FAIL_DELAY).await;
        return Err(ApiError::refused(
            StatusCode::UNAUTHORIZED,
            "Wrong password",
        ));
    }
    tracing::info!(?client, "login");
    let token = app.signer.sign("session", SESSION_TTL_S, now());
    Ok(with_session(&token, SESSION_TTL_S))
}

async fn logout() -> Response {
    with_session("", 0)
}

/// Not marked `Secure`: this server speaks plain HTTP, whatever a proxy in front of it
/// says it speaks.
fn with_session(token: &str, max_age: i64) -> Response {
    let cookie =
        format!("{SESSION_COOKIE}={token}; HttpOnly; Max-Age={max_age}; Path=/; SameSite=lax");
    ([(SET_COOKIE, cookie)], Json(done())).into_response()
}
