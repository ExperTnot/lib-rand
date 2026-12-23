//! Handing files and folders to the desktop.

use std::path::Path;

use crate::{ShellError, sys};

/// Show a file in the file manager, selected where the platform can do that.
pub fn reveal_in_file_manager(path: &Path) -> Result<(), ShellError> {
    tracing::info!(path = %path.display(), "Reveal in file manager");
    sys::reveal(path)
}

/// Open a file with the program the system has set for it.
pub fn open_with_default(path: &Path) -> Result<(), ShellError> {
    tracing::info!(path = %path.display(), "Open with system default");
    sys::open(path)
}

/// Open a folder in the file manager, creating it first if it is missing.
pub fn open_folder(path: &Path) -> Result<(), ShellError> {
    tracing::info!(path = %path.display(), "Open folder");
    std::fs::create_dir_all(path).map_err(|source| ShellError::CreateFolder {
        path: path.to_owned(),
        source,
    })?;
    sys::open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_folder_reports_a_folder_it_cannot_create() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        let error = open_folder(&file.join("sub")).unwrap_err();
        assert!(matches!(error, ShellError::CreateFolder { .. }), "{error}");
    }
}
