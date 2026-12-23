//! Players, file manager and Windows shell integration.
//!
//! Everything here has the same signature on every platform: what only Windows
//! can do returns [`ShellError::Unsupported`] elsewhere, so callers need no `cfg`.

mod error;
mod files;
mod players;
mod process;
#[cfg(any(not(windows), test))]
#[cfg_attr(
    windows,
    allow(dead_code, reason = "on Windows only its command tests are used")
)]
mod unix;
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "the shell's COM interfaces have no safe wrapper; all of them are used from here"
)]
mod win;

#[cfg(not(windows))]
use unix as sys;
#[cfg(windows)]
use win as sys;

use std::path::Path;

pub use error::ShellError;
pub use files::{open_folder, open_with_default, reveal_in_file_manager};
pub use players::{CustomPlayer, Player, detect_players, launch, merge_custom_players};

/// How a drag started with [`start_file_drag`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOutcome {
    /// Cancelled, or the target did not take the file.
    Cancelled,
    Copied,
    Linked,
    /// The target reported another `DROPEFFECT`, given here as it came.
    Other(u32),
}

/// A picture as rows of 8-bit RGB, top row first, without padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    /// `width * height * 3` bytes.
    pub rgb: Vec<u8>,
}

/// Drag a file out of the window `hwnd` with the shell's own data object, which
/// offers exactly what Explorer offers. A data object built from a URL also
/// carries `UniformResourceLocatorW`; MPC-HC prefers that one and then fails to
/// open `file:///...`.
///
/// Call it on the window's thread while the left button is down. It blocks until
/// the file is dropped or the drag is cancelled. On an error no drag took place
/// and the caller can fall back to its toolkit's drag.
pub fn start_file_drag(hwnd: isize, path: &Path) -> Result<DragOutcome, ShellError> {
    sys::start_file_drag(hwnd, path)
}

/// Put a file on the clipboard like Explorer's Copy does.
///
/// Call it on the UI thread: should another program block the hand-over to the
/// system, the file stays available only as long as that thread keeps OLE alive.
pub fn copy_file_to_clipboard(path: &Path) -> Result<(), ShellError> {
    sys::copy_file_to_clipboard(path)
}

/// The thumbnail Explorer shows for a file, at most `width` wide and never
/// enlarged. Fails if Explorer only has an icon for it.
///
/// Can take as long as decoding the file does, so call it on a worker thread.
/// Transparent parts come out on black.
pub fn explorer_thumbnail(path: &Path, width: u32) -> Result<Thumbnail, ShellError> {
    sys::explorer_thumbnail(path, width)
}
