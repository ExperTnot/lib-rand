//! Linux (and macOS) side: everything goes through the desktop's opener.

use std::{path::Path, process::Command};

use crate::{DragOutcome, ShellError, Thumbnail, process::spawn_detached};

const OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

fn open_command(path: &Path) -> Command {
    let mut command = Command::new(OPENER);
    command.arg(path);
    command
}

/// `xdg-open` cannot select a file, so it gets the folder.
fn reveal_command(path: &Path) -> Command {
    if cfg!(target_os = "macos") {
        let mut command = Command::new(OPENER);
        command.arg("-R").arg(path);
        return command;
    }
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => open_command(Path::new(".")),
        Some(parent) => open_command(parent),
        None => open_command(path),
    }
}

pub fn open(path: &Path) -> Result<(), ShellError> {
    spawn_detached(open_command(path))
}

pub fn reveal(path: &Path) -> Result<(), ShellError> {
    spawn_detached(reveal_command(path))
}

pub fn start_file_drag(_hwnd: isize, _path: &Path) -> Result<DragOutcome, ShellError> {
    Err(ShellError::Unsupported("dragging with a shell data object"))
}

pub fn copy_file_to_clipboard(_path: &Path) -> Result<(), ShellError> {
    Err(ShellError::Unsupported("copying a shell data object"))
}

pub fn explorer_thumbnail(_path: &Path, _width: u32) -> Result<Thumbnail, ShellError> {
    Err(ShellError::Unsupported("the Explorer thumbnail"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(command: &Command) -> Vec<&Path> {
        command.get_args().map(Path::new).collect()
    }

    #[test]
    fn open_passes_the_path_as_one_argument() {
        let command = open_command(Path::new("/media/a, b & c.mp4"));
        assert_eq!(command.get_program(), OPENER);
        assert_eq!(args(&command), [Path::new("/media/a, b & c.mp4")]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn reveal_opens_the_folder() {
        let folder_for = |path: &str| {
            let command = reveal_command(Path::new(path));
            assert_eq!(command.get_program(), "xdg-open");
            args(&command)[0].to_owned()
        };
        assert_eq!(folder_for("/my media/clip.mp4"), Path::new("/my media"));
        assert_eq!(folder_for("clip.mp4"), Path::new("."));
        assert_eq!(folder_for("/"), Path::new("/"));
    }

    #[test]
    fn windows_only_functions_say_so() {
        let path = Path::new("clip.mp4");
        let unsupported = |error| matches!(error, ShellError::Unsupported(_));
        assert!(start_file_drag(0, path).is_err_and(unsupported));
        assert!(copy_file_to_clipboard(path).is_err_and(unsupported));
        assert!(explorer_thumbnail(path, 320).is_err_and(unsupported));
    }
}
