//! Finding media files on disk and keeping the library in step with them.

use std::collections::HashMap;
use std::fs::{self, DirEntry, FileType};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::compat::{norm_path, split_ext};
use crate::constants::{AUDIO_EXTS, VIDEO_EXTS};
use crate::library::{FoundFile, Kind, Library, LibraryError, MediaItem};
use crate::media::timestamp;

const WRITE_CHUNK: usize = 400;
const PROGRESS_EVERY: usize = 400;

/// What a file is, judged by its extension.
#[must_use]
pub fn media_kind(name: &str) -> Option<Kind> {
    let ext = split_ext(name).1.to_lowercase();
    if VIDEO_EXTS.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else if AUDIO_EXTS.contains(&ext.as_str()) {
        Some(Kind::Audio)
    } else {
        None
    }
}

/// What a scan did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOutcome {
    /// Media files found.
    pub processed: usize,
    /// Files added or updated in the library.
    pub changed: usize,
    /// Stale entries dropped.
    pub removed: usize,
    /// Items now in the library; `None` when the scan was stopped early.
    pub total: Option<u64>,
    /// Folders that could not be read. If there are any, nothing was dropped.
    pub unreadable: Vec<PathBuf>,
}

struct Scan<'a> {
    library: &'a Library,
    progress: &'a dyn Fn(&str),
    should_stop: &'a dyn Fn() -> bool,
    /// The library's entries whose files were not met yet.
    unseen: HashMap<Arc<str>, MediaItem>,
    writes: Vec<FoundFile>,
    /// Folders that could not be listed completely.
    unreadable: Vec<PathBuf>,
    processed: usize,
    changed: usize,
}

/// Indexes every media file below `roots`, then drops entries whose files are gone.
///
/// Nothing is dropped unless every folder was readable, so an unmounted share or a flaky
/// folder never wipes the index and its pick statistics.
pub fn run_scan(
    library: &Library,
    roots: &[String],
    progress: &dyn Fn(&str),
    should_stop: &dyn Fn() -> bool,
) -> Result<ScanOutcome, LibraryError> {
    let started = Instant::now();
    tracing::info!(?roots, "scan started");
    let indexed = library.read_items()?.into_iter();
    let mut scan = Scan {
        library,
        progress,
        should_stop,
        unseen: indexed.map(|item| (Arc::clone(&item.path), item)).collect(),
        writes: Vec::new(),
        unreadable: Vec::new(),
        processed: 0,
        changed: 0,
    };
    for root in roots {
        if should_stop() {
            break;
        }
        let root = norm_path(root);
        if Path::new(&root).is_dir() {
            progress(&format!("Scanning {root}"));
            scan.walk(root.into())?;
        } else {
            tracing::warn!(root, "scan root is not a folder, skipping");
            scan.unreadable.push(root.into());
        }
    }
    scan.write()?;

    let Scan {
        unseen,
        unreadable,
        processed,
        changed,
        ..
    } = scan;
    let stopped = should_stop();
    let mut removed = 0;
    let mut note = String::new();
    if !unreadable.is_empty() {
        let count = unreadable.len();
        let first = &unreadable[..count.min(5)];
        tracing::warn!(
            count,
            ?first,
            "keeping stale entries: some folders could not be read"
        );
        note = format!(" — {count} folder(s) unreadable, nothing removed");
    } else if !stopped {
        progress("Removing stale entries…");
        let stale: Vec<_> = unseen.into_keys().collect();
        if !stale.is_empty() {
            library.remove_paths(&stale)?;
        }
        removed = stale.len();
    }
    let total = if stopped {
        None
    } else {
        Some(library.total_count()?)
    };

    let elapsed = started.elapsed();
    tracing::info!(
        ?elapsed,
        processed,
        changed,
        removed,
        ?total,
        stopped,
        "scan finished"
    );
    progress(&format!(
        "Scan finished in {:.1}s — {processed} files found, {changed} updated, {removed} removed{note}",
        elapsed.as_secs_f64()
    ));
    Ok(ScanOutcome {
        processed,
        changed,
        removed,
        total,
        unreadable,
    })
}

impl Scan<'_> {
    /// Looks at every media file below `root`. Hidden and symlinked folders are skipped;
    /// symlinked files are followed.
    fn walk(&mut self, root: PathBuf) -> Result<(), LibraryError> {
        let mut pending = vec![root];
        while let Some(folder) = pending.pop() {
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) => {
                    tracing::warn!(path = %folder.display(), %error, "cannot read folder");
                    self.unreadable.push(folder);
                    continue;
                }
            };
            for entry in entries {
                if (self.should_stop)() {
                    return Ok(());
                }
                match entry {
                    Ok(entry) => pending.extend(self.visit(&entry)?),
                    Err(error) => {
                        tracing::warn!(path = %folder.display(), %error, "error while listing");
                        self.unreadable.push(folder);
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    /// Notes a media file. Returns the path of a folder that is to be walked, too.
    fn visit(&mut self, entry: &DirEntry) -> Result<Option<PathBuf>, LibraryError> {
        let path = entry.path();
        let name = entry.file_name();
        let (Some(name), Some(text)) = (name.to_str(), path.to_str()) else {
            tracing::warn!(path = %path.display(), "skipping a name that is not valid Unicode");
            return Ok(None);
        };
        let entry_type = entry.file_type().ok();
        let is_link = entry_type.is_some_and(|kind| kind.is_symlink());
        let is_folder = match entry_type {
            Some(kind) if is_link => is_junction(kind, &path),
            kind => Ok(kind.is_some_and(|kind| kind.is_dir())),
        };
        match is_folder {
            Ok(true) => return Ok((!name.starts_with('.')).then_some(path)),
            Ok(false) if is_link && path.is_dir() => return Ok(None),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(path = text, %error, "cannot examine this folder link");
                self.unreadable.push(path);
                return Ok(None);
            }
        }
        let Some(kind) = media_kind(name) else {
            return Ok(None);
        };
        // Directory listings already carry the metadata; only links need another look.
        let meta = if is_link {
            fs::metadata(&path)
        } else {
            entry.metadata()
        };
        let path = norm_path(text);
        let known = self.unseen.remove(path.as_str());
        let meta = match meta {
            Ok(meta) => meta,
            Err(error) => {
                tracing::warn!(path, %error, "cannot examine this file");
                return Ok(None);
            }
        };
        let size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
        let mtime = meta.modified().map(timestamp).unwrap_or_default();
        let is_current =
            |item: MediaItem| (item.kind, item.size, item.mtime) == (kind, size, mtime);
        if !known.is_some_and(is_current) {
            self.writes.push(FoundFile {
                path,
                kind,
                title: split_ext(name).0.to_owned(),
                size,
                mtime,
            });
            if self.writes.len() >= WRITE_CHUNK {
                self.write()?;
            }
        }
        self.processed += 1;
        if self.processed.is_multiple_of(PROGRESS_EVERY) {
            (self.progress)(&format!("Indexed {} files…", self.processed));
        }
        Ok(None)
    }

    fn write(&mut self) -> Result<(), LibraryError> {
        self.changed += self.library.upsert_many(&self.writes)?;
        self.writes.clear();
        Ok(())
    }
}

/// Junctions and mounted volumes count as ordinary folders, even while their target is
/// missing: the walk then reports them as unreadable, which protects their index entries.
/// Fails when a folder link cannot be told apart from them.
#[cfg(windows)]
fn is_junction(link: FileType, path: &Path) -> io::Result<bool> {
    use std::os::windows::fs::FileTypeExt;
    if !link.is_symlink_dir() {
        return Ok(false);
    }
    match junction::get_target(path) {
        Ok(_) => Ok(true),
        // Not an error of the system: the link is of another type.
        Err(error) if error.raw_os_error().is_none() => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(not(windows))]
fn is_junction(_link: FileType, _path: &Path) -> io::Result<bool> {
    Ok(false)
}
