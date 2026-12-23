//! How a library item looks to the page and to players.

use librand_core::MediaItem;
use librand_core::compat::{split_ext, to_int};
use librand_core::media::THUMB_VERSION;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::app::App;
use crate::auth::{LINK_TTL_S, now};
use crate::error::ApiError;

const TYPES: [(&str, &str); 16] = [
    (".mp4", "video/mp4"),
    (".m4v", "video/x-m4v"),
    (".mov", "video/quicktime"),
    (".3gp", "video/3gpp"),
    (".mp3", "audio/mpeg"),
    (".m4a", "audio/mp4"),
    (".aac", "audio/aac"),
    (".wav", "audio/wav"),
    (".flac", "audio/flac"),
    (".mkv", "video/x-matroska"),
    (".webm", "video/webm"),
    (".avi", "video/x-msvideo"),
    (".wmv", "video/x-ms-wmv"),
    (".ogg", "audio/ogg"),
    (".opus", "audio/opus"),
    (".ts", "video/mp2t"),
];

/// The items as the page shows them.
pub fn cards(app: &App, items: &[MediaItem]) -> Result<Vec<Value>, ApiError> {
    let shapes = app.thumbs.ratios_for(items)?;
    let lengths = app.thumbs.known_lengths(items)?;
    let card = |item: &MediaItem| card(app, item, shapes.get(&item.id), lengths.get(&item.id));
    Ok(items.iter().map(card).collect())
}

/// `shape` is that of the thumbnail (width / height): 0 = there is none, null = not made
/// yet. `length` is in seconds: 0 = the file does not tell, null = not read yet.
fn card(app: &App, item: &MediaItem, shape: Option<&f64>, length: Option<&f64>) -> Value {
    let (id, size) = (item.id, item.size);
    let place = app.root.relative(&item.path);
    let (folder, name) = place.rsplit_once('/').unwrap_or(("", &place));
    let ext = extension(&item.path);
    let mtime = to_int(&item.mtime.into()).unwrap_or(0);
    let link = link_name(file_name(&item.path));
    let purpose = link_purpose(&id.to_string());
    let token = app.signer.sign(&purpose, LINK_TTL_S, now());
    json!({
        "id": id,
        "title": &*item.title,
        "kind": item.kind,
        "size": size,
        "mtime": item.mtime,
        "ar": shape,
        "length": length,
        "ext": ext.trim_start_matches('.'),
        "name": name,
        "folder": folder,
        // Changes whenever the thumbnail does.
        "v": format!("{mtime}-{size}-{THUMB_VERSION}"),
        // A signed token, so that players can open it without a login.
        "file": format!("/api/media/{id}/file/{link}?t={token}"),
    })
}

/// What a player link is signed for.
#[must_use]
pub fn link_purpose(media_id: &str) -> String {
    format!("file:{media_id}")
}

#[must_use]
pub fn content_type(path: &str) -> &'static str {
    let ext = extension(path);
    let known = TYPES.iter().find(|(known, _)| *known == ext);
    known.map_or("application/octet-stream", |(_, name)| name)
}

fn extension(path: &str) -> String {
    split_ext(file_name(path)).1.to_lowercase()
}

#[must_use]
pub fn file_name(path: &str) -> &str {
    path.rsplit(std::path::is_separator)
        .next()
        .unwrap_or_default()
}

/// ASCII-only file name for player links.
///
/// iOS players get the stream URL percent-encoded inside their own URL scheme, and some
/// decode it twice: a name with spaces, `&`, `#` or accents then breaks. The server
/// ignores this part of the path (downloads still get the real name).
fn link_name(name: &str) -> String {
    let (stem, ext) = split_ext(name);
    let mut slug = String::new();
    let mut gap = false;
    for c in stem.nfkd().filter(char::is_ascii) {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            slug.push(c);
            gap = false;
        } else if !gap {
            slug.push('-');
            gap = true;
        }
    }
    let slug = slug.trim_matches(['-', '.']);
    let slug = match &slug[..slug.len().min(80)] {
        "" => "media",
        slug => slug,
    };
    let ext: String = ext
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if ext.is_empty() {
        slug.to_owned()
    } else {
        format!("{slug}.{ext}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_names_survive_double_decoding() {
        for (name, link) in [
            (
                "Ep 01 \u{2013} Caf\u{e9} & Co #1 (50%).MP4",
                "Ep-01-Cafe-Co-1-50.mp4",
            ),
            ("--..a..--.mp4", "a.mp4"),
            ("日本語.mp4", "media.mp4"),
            ("a. b - c.x_y", "a.-b---c.xy"),
            ("noext", "noext"),
        ] {
            assert_eq!(link_name(name), link);
        }
    }
}
