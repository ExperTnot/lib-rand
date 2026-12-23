//! The page and its files, built into the program.

use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::{Embed, EmbeddedFile};

use crate::error::ApiError;

#[derive(Embed)]
#[folder = "../../librand/web/static"]
struct Assets;

pub async fn index(headers: HeaderMap) -> Response {
    serve("index.html", &headers)
}

pub async fn file(uri: Uri, headers: HeaderMap) -> Response {
    serve(
        uri.path().strip_prefix("/static/").unwrap_or_default(),
        &headers,
    )
}

fn serve(name: &str, headers: &HeaderMap) -> Response {
    // Only names from the list: debug builds read from the disk.
    let known = Assets::iter().any(|known| known == name);
    let Some(file) = known.then(|| Assets::get(name)).flatten() else {
        return ApiError::missing("Not Found").into_response();
    };
    let etag = etag(&file);
    if is_current(headers, &etag) {
        return (StatusCode::NOT_MODIFIED, [(ETAG, etag)]).into_response();
    }
    (
        [(CONTENT_TYPE, content_type(name).to_owned()), (ETAG, etag)],
        file.data,
    )
        .into_response()
}

fn etag(file: &EmbeddedFile) -> String {
    let hash = file.metadata.sha256_hash();
    let digits: String = hash[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("\"{digits}\"")
}

fn is_current(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|tag| tag == "*" || tag.trim_start_matches("W/") == etag)
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("webmanifest") => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_has_a_type() {
        for name in Assets::iter() {
            assert_ne!(content_type(&name), "application/octet-stream", "{name}");
        }
    }
}
