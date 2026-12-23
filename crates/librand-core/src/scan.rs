//! Finding media files on disk and keeping the library in step with them.

use std::fs::{self, DirEntry, Metadata, ReadDir};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::compat::{norm_path, split_ext};
use crate::constants::{AUDIO_EXTS, VIDEO_EXTS};
use crate::library::{FoundFile, Kind, Library, LibraryError};
use crate::media::timestamp;

const WRITE_CHUNK: usize = 400;
const SEEN_CHUNK: usize = 2000;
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

/// A media file met by [`MediaWalker`].
#[derive(Clone, Debug, PartialEq)]
pub struct WalkedFile {
    pub name: String,
    pub path: String,
    pub kind: Kind,
    /// Size and modification time; `None` when the file could not be examined.
    pub stat: Option<(i64, f64)>,
}

/// Iterates over the media files below a folder. Hidden and symlinked folders are
/// skipped; symlinked files are followed.
#[derive(Debug)]
pub struct MediaWalker {
    pending: Vec<PathBuf>,
    current: Option<(PathBuf, ReadDir)>,
    unreadable: Vec<PathBuf>,
}

enum EntryType {
    Folder,
    /// Not followed: a folder behind a symbolic link.
    LinkedFolder,
    File,
}

impl MediaWalker {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            pending: vec![root.into()],
            current: None,
            unreadable: Vec::new(),
        }
    }

    /// Folders that could not be listed completely so far.
    #[must_use]
    pub fn unreadable(&self) -> &[PathBuf] {
        &self.unreadable
    }

    fn visit(&mut self, entry: &DirEntry) -> Option<WalkedFile> {
        let path = entry.path();
        let name = entry.file_name();
        let (Some(name), Some(text)) = (name.to_str(), path.to_str()) else {
            tracing::warn!(path = %path.display(), "skipping a name that is not valid Unicode");
            return None;
        };
        let entry_type = match entry_type(entry, &path) {
            Ok(entry_type) => entry_type,
            Err(error) => {
                tracing::warn!(path = text, %error, "cannot examine this folder link");
                self.unreadable.push(path);
                return None;
            }
        };
        match entry_type {
            EntryType::Folder => {
                if !name.starts_with('.') {
                    self.pending.push(path);
                }
                return None;
            }
            EntryType::LinkedFolder => return None,
            EntryType::File => {}
        }
        let kind = media_kind(name)?;
        let stat = match file_metadata(entry, &path) {
            Ok(meta) => Some((
                i64::try_from(meta.len()).unwrap_or(i64::MAX),
                meta.modified().map(timestamp).unwrap_or_default(),
            )),
            Err(error) => {
                tracing::warn!(path = text, %error, "cannot examine this file");
                None
            }
        };
        Some(WalkedFile {
            name: name.to_owned(),
            path: norm_path(text),
            kind,
            stat,
        })
    }
}

impl Iterator for MediaWalker {
    type Item = WalkedFile;

    fn next(&mut self) -> Option<WalkedFile> {
        loop {
            let Some((folder, entries)) = &mut self.current else {
                let folder = self.pending.pop()?;
                match fs::read_dir(&folder) {
                    Ok(entries) => self.current = Some((folder, entries)),
                    Err(error) => {
                        tracing::warn!(path = %folder.display(), %error, "cannot read folder");
                        self.unreadable.push(folder);
                    }
                }
                continue;
            };
            match entries.next() {
                Some(Ok(entry)) => {
                    if let Some(file) = self.visit(&entry) {
                        return Some(file);
                    }
                }
                Some(Err(error)) => {
                    tracing::warn!(path = %folder.display(), %error, "error while listing");
                    self.unreadable
                        .extend(self.current.take().map(|(folder, _)| folder));
                }
                None => self.current = None,
            }
        }
    }
}

fn is_link(entry: &DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| kind.is_symlink())
}

/// Directory listings already carry the metadata; only links need another look.
fn file_metadata(entry: &DirEntry, path: &Path) -> io::Result<Metadata> {
    if is_link(entry) {
        fs::metadata(path)
    } else {
        entry.metadata()
    }
}

/// Fails when a folder link cannot be told apart from an ordinary folder.
fn entry_type(entry: &DirEntry, path: &Path) -> io::Result<EntryType> {
    if is_link(entry) {
        return link_type(entry, path);
    }
    let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
    Ok(if is_folder {
        EntryType::Folder
    } else {
        EntryType::File
    })
}

fn symbolic_link_type(path: &Path) -> EntryType {
    if path.is_dir() {
        EntryType::LinkedFolder
    } else {
        EntryType::File
    }
}

#[cfg(not(windows))]
fn link_type(_entry: &DirEntry, path: &Path) -> io::Result<EntryType> {
    Ok(symbolic_link_type(path))
}

/// Junctions and mounted volumes count as ordinary folders, even while their target is
/// missing: the walk then reports them as unreadable, which protects their index entries.
#[cfg(windows)]
fn link_type(entry: &DirEntry, path: &Path) -> io::Result<EntryType> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

    let is_folder = entry
        .metadata()
        .is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0);
    if !is_folder {
        return Ok(EntryType::File);
    }
    match junction::get_target(path) {
        Ok(_) => Ok(EntryType::Folder),
        // Not an error of the system: the link is of another type.
        Err(error) if error.raw_os_error().is_none() => Ok(symbolic_link_type(path)),
        Err(error) => Err(error),
    }
}

/// What a scan did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanOutcome {
    /// Media files found.
    pub processed: usize,
    /// Files added or updated in the library.
    pub changed: usize,
    /// Stale entries dropped.
    pub removed: usize,
    /// Items now in the library; `None` when the scan was stopped early.
    pub total: Option<u64>,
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
    let seen = library.begin_scan()?;
    let mut marks: Vec<String> = Vec::new();
    let mut writes: Vec<FoundFile> = Vec::new();
    let mut unreadable: Vec<PathBuf> = Vec::new();
    let mut processed = 0;
    let mut changed = 0;

    for root in roots {
        if should_stop() {
            break;
        }
        let root = norm_path(root);
        if !Path::new(&root).is_dir() {
            tracing::warn!(root, "scan root is not a folder, skipping");
            unreadable.push(root.into());
            continue;
        }
        progress(&format!("Scanning {root}"));
        let mut walker = MediaWalker::new(root);
        while !should_stop() {
            let Some(file) = walker.next() else { break };
            marks.push(file.path.clone());
            let Some((size, mtime)) = file.stat else {
                continue;
            };
            let title = split_ext(&file.name).0.to_owned();
            writes.push(FoundFile {
                path: file.path,
                kind: file.kind,
                title,
                size,
                mtime,
            });
            processed += 1;
            if writes.len() >= WRITE_CHUNK {
                changed += library.upsert_many(&writes)?;
                writes.clear();
            }
            if marks.len() >= SEEN_CHUNK {
                seen.mark(&marks)?;
                marks.clear();
            }
            if processed % PROGRESS_EVERY == 0 {
                progress(&format!("Indexed {processed} files…"));
            }
        }
        unreadable.extend_from_slice(walker.unreadable());
    }

    seen.mark(&marks)?;
    changed += library.upsert_many(&writes)?;
    let stopped = should_stop();
    let removed = if stopped {
        0
    } else if unreadable.is_empty() {
        progress("Removing stale entries…");
        seen.remove_unseen()?
    } else {
        tracing::warn!(
            count = unreadable.len(),
            first = ?&unreadable[..unreadable.len().min(5)],
            "keeping stale entries: some folders could not be read"
        );
        0
    };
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
    let note = if unreadable.is_empty() {
        String::new()
    } else {
        format!(
            " — {} folder(s) unreadable, nothing removed",
            unreadable.len()
        )
    };
    progress(&format!(
        "Scan finished in {:.1}s — {processed} files found, {changed} updated, {removed} removed{note}",
        elapsed.as_secs_f64()
    ));
    Ok(ScanOutcome {
        processed,
        changed,
        removed,
        total,
    })
}
