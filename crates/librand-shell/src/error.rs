use std::{io, path::PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    #[error("{0} is only available on Windows")]
    Unsupported(&'static str),
    #[error("the player has no command")]
    EmptyCommand,
    #[error("could not start {program}: {source}")]
    Spawn { program: String, source: io::Error },
    #[error("could not create {}: {source}", path.display())]
    CreateFolder { path: PathBuf, source: io::Error },
    #[error("not a usable path: {}: {source}", path.display())]
    Path { path: PathBuf, source: io::Error },
    /// A Windows call failed; `code` is its `HRESULT`.
    #[error("{call} failed: 0x{code:08X} {message}")]
    Windows {
        call: &'static str,
        code: u32,
        message: String,
    },
}
