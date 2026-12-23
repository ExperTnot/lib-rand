//! Starting programs that live on without us.

use std::process::{Command, Stdio};

use crate::ShellError;

/// Start `command` without a console window or our stdio, and do not wait for it.
pub fn spawn_detached(mut command: Command) -> Result<(), ShellError> {
    tracing::info!(?command, "Starting");
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: Ctrl+C in our terminal must not end it.
        command.process_group(0);
    }
    let child = command.spawn().map_err(|source| ShellError::Spawn {
        program: command.get_program().to_string_lossy().into_owned(),
        source,
    })?;
    tracing::debug!(pid = child.id(), "Started");
    #[cfg(unix)]
    reap(child);
    Ok(())
}

/// Without someone waiting for it, an ended child stays around as a zombie.
#[cfg(unix)]
fn reap(mut child: std::process::Child) {
    let waiter = std::thread::Builder::new()
        .name("reap-child".into())
        .spawn(move || child.wait());
    if let Err(error) = waiter {
        tracing::debug!(%error, "Nobody waits for the child");
    }
}
