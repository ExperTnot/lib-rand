//! The tests of this crate, in one program.
#![allow(clippy::unwrap_used, reason = "tests may fail loudly")]

mod golden;
mod library;
mod thumbs;
mod wav;

use librand_core::{Kind, MediaItem};

fn item(id: i64, title: &str) -> MediaItem {
    MediaItem {
        id,
        path: format!("/m/{title}.mp4").into(),
        title: title.into(),
        kind: Kind::Video,
        size: 1,
        mtime: 1.0,
        last_picked: 0.0,
        pick_count: 0,
    }
}
