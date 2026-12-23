//! How a library item looks to the page and to players.

use librand_core::compat::{split_ext, to_int};
use librand_core::media::THUMB_VERSION;
use librand_core::{Kind, MediaItem};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::app::App;
use crate::auth::{LINK_TTL_S, now};

/// What iOS Safari plays natively; everything else goes to VLC/Infuse.
const BROWSER_TYPES: [(&str, &str); 9] = [
    (".mp4", "video/mp4"),
    (".m4v", "video/x-m4v"),
    (".mov", "video/quicktime"),
    (".3gp", "video/3gpp"),
    (".mp3", "audio/mpeg"),
    (".m4a", "audio/mp4"),
    (".aac", "audio/aac"),
    (".wav", "audio/wav"),
    (".flac", "audio/flac"),
];
const OTHER_TYPES: [(&str, &str); 7] = [
    (".mkv", "video/x-matroska"),
    (".webm", "video/webm"),
    (".avi", "video/x-msvideo"),
    (".wmv", "video/x-ms-wmv"),
    (".ogg", "audio/ogg"),
    (".opus", "audio/opus"),
    (".ts", "video/mp2t"),
];

#[derive(Serialize)]
pub struct ItemJson {
    id: i64,
    title: String,
    kind: Kind,
    size: i64,
    ext: String,
    name: String,
    folder: String,
    playable: bool,
    /// Changes whenever the thumbnail does.
    v: String,
    /// Relative stream URL with a signed token, so players can open it without a login.
    file: String,
}

impl ItemJson {
    pub fn new(app: &App, item: &MediaItem) -> Self {
        let place = app.root.relative(&item.path);
        let (folder, name) = place.rsplit_once('/').unwrap_or(("", &place));
        let ext = extension(&item.path);
        let token = app
            .signer
            .sign(&link_purpose(&item.id.to_string()), LINK_TTL_S, now());
        Self {
            id: item.id,
            title: item.title.to_string(),
            kind: item.kind,
            size: item.size,
            ext: ext.trim_start_matches('.').to_owned(),
            name: name.to_owned(),
            folder: folder.to_owned(),
            playable: find(&BROWSER_TYPES, &ext).is_some(),
            v: format!(
                "{}-{}-{THUMB_VERSION}",
                to_int(&item.mtime.into()).unwrap_or(0),
                item.size
            ),
            file: format!(
                "/api/media/{}/file/{}?t={token}",
                item.id,
                link_name(file_name(&item.path))
            ),
        }
    }
}

/// What a player link is signed for.
#[must_use]
pub fn link_purpose(media_id: &str) -> String {
    format!("file:{media_id}")
}

#[must_use]
pub fn content_type(path: &str) -> &'static str {
    let ext = extension(path);
    find(&BROWSER_TYPES, &ext)
        .or_else(|| find(&OTHER_TYPES, &ext))
        .unwrap_or("application/octet-stream")
}

fn find(types: &[(&str, &'static str)], ext: &str) -> Option<&'static str> {
    types
        .iter()
        .find(|(known, _)| *known == ext)
        .map(|(_, name)| *name)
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
