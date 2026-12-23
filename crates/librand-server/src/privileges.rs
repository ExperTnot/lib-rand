//! What an entrypoint script would do: a container starts as root, gives the config folder
//! to PUID:PGID and goes on as that user.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, lchown};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use nix::unistd::{Gid, Uid, geteuid, getresgid, getresuid, setgid, setgroups, setuid};

use crate::config::{Env, text};

const DEFAULT_ID: u32 = 568;

/// Does nothing unless started as root. Must run before other threads start.
pub fn drop_root(config_dir: &Path, env: Env<'_>) -> anyhow::Result<()> {
    if !geteuid().is_root() {
        return Ok(());
    }
    let (uid, gid) = (id(env, "PUID")?, id(env, "PGID")?);
    fs::create_dir_all(config_dir)
        .with_context(|| format!("could not create {}", config_dir.display()))?;
    give(config_dir, uid, gid)?;
    become_user(Uid::from_raw(uid), Gid::from_raw(gid)).with_context(|| {
        format!(
            "could not switch to user {uid}:{gid} (without the rights to do so, \
             start the container as that user)"
        )
    })
}

fn id(env: Env<'_>, name: &str) -> anyhow::Result<u32> {
    let value = text(env, name)?.unwrap_or_default();
    if value.is_empty() {
        return Ok(DEFAULT_ID);
    }
    // The largest number means "leave it as it is" to the system.
    match value.trim().parse() {
        Ok(id) if id != u32::MAX => Ok(id),
        _ => bail!("{name} is not a user or group number: {value:?}"),
    }
}

/// Gives the folder and everything in it to the user, unless it is theirs already.
fn give(folder: &Path, uid: u32, gid: u32) -> io::Result<()> {
    let folder = fs::canonicalize(folder)?;
    let meta = fs::metadata(&folder)?;
    if (meta.uid(), meta.gid()) == (uid, gid) {
        return Ok(());
    }
    let shown = folder.display();
    tracing::info!("lib-rand: giving {shown} to {uid}:{gid}");
    let mut failure = None;
    let mut pending = vec![folder.clone()];
    while let Some(path) = pending.pop() {
        let listed = list(&path).map(|children| pending.extend(children));
        // Links are changed themselves, never what they point to. The folder itself comes
        // last: its owner tells the next start that all of this was finished.
        let given = if path == folder {
            Ok(())
        } else {
            lchown(&path, Some(uid), Some(gid))
        };
        if let Err(error) = listed.and(given) {
            failure.get_or_insert((path, error));
        }
    }
    if let Err(error) = lchown(&folder, Some(uid), Some(gid)) {
        failure.get_or_insert((folder.clone(), error));
    }
    if let Some((path, error)) = failure {
        tracing::warn!(first = %path.display(), %error, "lib-rand: warning: could not chown {shown}");
    }
    Ok(())
}

/// What is in a folder; nothing for files and links.
fn list(path: &Path) -> io::Result<Vec<PathBuf>> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Ok(Vec::new());
    }
    fs::read_dir(path)?.map(|entry| Ok(entry?.path())).collect()
}

/// For good, and for the whole process.
fn become_user(uid: Uid, gid: Gid) -> anyhow::Result<()> {
    setgroups(&[]).context("setgroups")?;
    setgid(gid).context("setgid")?;
    setuid(uid).context("setuid")?;

    let (users, groups) = (getresuid()?, getresgid()?);
    let is_user = [users.real, users.effective, users.saved] == [uid; 3];
    let is_group = [groups.real, groups.effective, groups.saved] == [gid; 3];
    if !is_user || !is_group {
        bail!("the user did not change");
    }
    if !uid.is_root() && setuid(Uid::from_raw(0)).is_ok() {
        bail!("root rights could be taken back");
    }
    Ok(())
}
