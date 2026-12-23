//! Paths below the media root, and the check that nothing outside it is ever reached.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use librand_core::compat::norm_case;

/// Why a path sent by a browser is refused; shown to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("Invalid path")]
    Invalid,
    #[error("Path is outside the media folder")]
    Outside,
}

/// Maps between absolute paths on disk and `/`-separated paths relative to the root.
#[derive(Debug)]
pub struct MediaRoot {
    root: PathBuf,
}

impl MediaRoot {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            root: real_path(root).unwrap_or_else(|_| root.to_owned()),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// The real place of a relative path, which need not exist.
    pub fn resolve(&self, relative: &str) -> Result<PathBuf, PathError> {
        let relative = relative.replace('\\', "/");
        let relative = relative.trim_matches('/');
        if relative.contains('\0') {
            return Err(PathError::Invalid);
        }
        if relative.is_empty() {
            return Ok(self.root.clone());
        }
        let target = real_path(&self.root.join(relative)).map_err(|_| PathError::Invalid)?;
        match below(&self.root, &target) {
            Some(_) => Ok(target),
            None => Err(PathError::Outside),
        }
    }

    /// The path below the root ("" for the root itself), or the whole path when it is
    /// somewhere else.
    #[must_use]
    pub fn relative(&self, absolute: &str) -> String {
        match below(&self.root, Path::new(absolute)) {
            Some(parts) => parts
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
            None => absolute.to_owned(),
        }
    }

    /// Whether the file is really below the root, wherever links lead.
    #[must_use]
    pub fn contains(&self, absolute: &str) -> bool {
        real_path(Path::new(absolute)).is_ok_and(|real| below(&self.root, &real).is_some())
    }
}

/// The form in which folders are compared: links resolved, case ignored on Windows.
#[must_use]
pub fn identity(path: &Path) -> String {
    let real = real_path(path);
    norm_case(&real.as_deref().unwrap_or(path).to_string_lossy())
}

/// The components of `path` after `root`; `None` when it is not below it.
fn below<'a>(root: &Path, path: &'a Path) -> Option<Vec<&'a OsStr>> {
    let mut rest = path.components();
    for part in root.components() {
        let same = rest.next().is_some_and(|found| {
            found == part
                || norm_case(&found.as_os_str().to_string_lossy())
                    == norm_case(&part.as_os_str().to_string_lossy())
        });
        if !same {
            return None;
        }
    }
    let names = rest.map(|part| match part {
        Component::Normal(name) => Some(name),
        _ => None,
    });
    names.collect()
}

/// `path` made absolute with every link resolved, spelled as Python's `os.path.realpath`
/// does. Parts that do not exist are kept as they are. Fails when a link leads nowhere
/// that can be determined.
#[cfg(windows)]
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let text = path
        .to_str()
        .filter(|text| !text.contains('\0'))
        .ok_or(io::ErrorKind::InvalidInput)?;
    let path = std::path::absolute(librand_core::compat::norm_path(text))?;
    let mut head = path.as_path();
    let mut tail: Vec<&OsStr> = Vec::new();
    loop {
        match fs::canonicalize(head) {
            Ok(real) => {
                let mut real = without_prefix(real);
                real.extend(tail.iter().rev());
                return Ok(real);
            }
            Err(error) if is_link(head) => return Err(error),
            Err(_) => {}
        }
        let (Some(parent), Some(name)) = (head.parent(), head.file_name()) else {
            return Ok(path);
        };
        tail.push(name);
        head = parent;
    }
}

#[cfg(windows)]
fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink())
}

/// Drops the `\\?\` that `canonicalize` puts in front, unless the path means something
/// else without it (such as a name that ends with a dot).
#[cfg(windows)]
fn without_prefix(real: PathBuf) -> PathBuf {
    let plain = real.to_str().and_then(plain_spelling);
    match plain.map(PathBuf::from) {
        Some(plain) if fs::canonicalize(&plain).is_ok_and(|again| again == real) => plain,
        _ => real,
    }
}

/// The root of a share ends with a separator, like that of a drive.
#[cfg(windows)]
fn plain_spelling(text: &str) -> Option<String> {
    let rest = text.strip_prefix(r"\\?\")?;
    match rest.strip_prefix(r"UNC\") {
        Some(share) if share.matches('\\').count() == 1 => Some(format!(r"\\{share}\")),
        Some(share) => Some(format!(r"\\{share}")),
        None => (rest.as_bytes().get(1) == Some(&b':')).then(|| rest.to_owned()),
    }
}

#[cfg(not(windows))]
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut walk = Walk::default();
    walk.follow(PathBuf::from("/"), &path, 0)
}

#[cfg(not(windows))]
#[derive(Default)]
struct Walk {
    /// Where each link met so far leads; `None` while it is being followed.
    links: std::collections::HashMap<PathBuf, Option<PathBuf>>,
}

#[cfg(not(windows))]
impl Walk {
    /// More links in links than any system follows.
    const MAX_DEPTH: usize = 40;

    fn follow(&mut self, mut at: PathBuf, path: &Path, depth: usize) -> io::Result<PathBuf> {
        if depth > Self::MAX_DEPTH {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        for part in path.components() {
            let name = match part {
                Component::Normal(name) => name,
                Component::ParentDir => {
                    at.pop();
                    continue;
                }
                Component::RootDir => {
                    at = PathBuf::from("/");
                    continue;
                }
                Component::CurDir | Component::Prefix(_) => continue,
            };
            let next = at.join(name);
            at = match self.links.get(&next) {
                Some(Some(known)) => known.clone(),
                // A link that leads to itself: nothing can be opened through it.
                Some(None) => next,
                None => match fs::read_link(&next) {
                    Ok(target) => {
                        self.links.insert(next.clone(), None);
                        let real = self.follow(at, &target, depth + 1)?;
                        self.links.insert(next, Some(real.clone()));
                        real
                    }
                    Err(_) => next,
                },
            };
        }
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn plain_spellings_are_those_of_python() {
        for (verbatim, plain) in [
            (r"\\?\Z:\", Some(r"Z:\")),
            (r"\\?\C:\a b\c", Some(r"C:\a b\c")),
            (r"\\?\UNC\nas\media", Some(r"\\nas\media\")),
            (r"\\?\UNC\nas\media\", Some(r"\\nas\media\")),
            (r"\\?\UNC\nas\media\shows", Some(r"\\nas\media\shows")),
            (r"\\?\Volume{1}\x", None),
        ] {
            assert_eq!(plain_spelling(verbatim).as_deref(), plain, "{verbatim}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn share_roots_contain_their_folders_whatever_the_case() {
        for root in [r"\\nas\media", r"\\nas\media\"] {
            let root = MediaRoot { root: root.into() };
            assert_eq!(root.relative(r"\\NAS\Media\Shows\a.mp4"), "Shows/a.mp4");
            assert_eq!(root.relative(r"\\nas\media\"), "");
            assert_eq!(root.relative(r"\\nas\media2\a"), r"\\nas\media2\a");
        }
    }

    #[test]
    fn missing_parts_are_kept_and_dots_resolved() {
        let dir = tempfile::tempdir().unwrap();
        let base = real_path(dir.path()).unwrap();
        fs::create_dir(base.join("a")).unwrap();
        let path = dir.path().join("a/../a/./no/such/../file");
        assert_eq!(
            real_path(&path).unwrap(),
            base.join("a/no/file").components().collect::<PathBuf>()
        );
    }
}
