//! Settings of the server process: command line first, then `LIBRAND_*` variables.

use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use librand_core::compat::hex;
use rand::RngExt;

const MIN_SECRET_LEN: usize = 32;
const DEFAULT_PORT: u16 = 8765;
pub const ANY_HOST: &str = "0.0.0.0";

#[derive(clap::Args, Debug, Default)]
pub struct Options {
    /// Media root folder [env: LIBRAND_MEDIA_ROOT] [default: /media]
    #[arg(long, global = true)]
    pub media: Option<OsString>,
    /// Folder for settings, index and thumbnails [env: LIBRAND_CONFIG] [default: /config]
    #[arg(long, global = true)]
    pub config: Option<OsString>,
    /// Address to listen on [env: LIBRAND_HOST] [default: 0.0.0.0]
    #[arg(long, global = true)]
    pub host: Option<String>,
    /// Port to listen on [env: LIBRAND_PORT] [default: 8765]
    #[arg(long, global = true)]
    pub port: Option<u16>,
}

#[derive(Clone)]
pub struct Config {
    pub config_dir: PathBuf,
    pub media_root: PathBuf,
    /// Empty: everyone is let in.
    pub password: String,
    pub secret: String,
}

/// Looks up an environment variable.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// A variable that must be readable text: a garbled password must not count as none.
pub fn text(env: Env<'_>, name: &str) -> anyhow::Result<Option<String>> {
    match env(name).map(OsString::into_string) {
        None => Ok(None),
        Some(Ok(value)) => Ok(Some(value)),
        Some(Err(_)) => bail!("{name} is not valid UTF-8"),
    }
}

/// An empty option counts as not given; an empty variable means the current folder.
fn folder(option: Option<&OsStr>, env: Env<'_>, name: &str, default: &str) -> PathBuf {
    let value = option
        .filter(|value| !value.is_empty())
        .map(OsStr::to_owned)
        .or_else(|| env(name))
        .unwrap_or_else(|| default.into());
    if value.is_empty() {
        ".".into()
    } else {
        value.into()
    }
}

#[must_use]
pub fn config_dir(options: &Options, env: Env<'_>) -> PathBuf {
    folder(options.config.as_deref(), env, "LIBRAND_CONFIG", "/config")
}

/// Where to listen.
pub fn address(options: &Options, env: Env<'_>) -> anyhow::Result<(String, u16)> {
    let host = match &options.host {
        Some(host) if !host.is_empty() => host.clone(),
        _ => text(env, "LIBRAND_HOST")?
            .filter(|host| !host.is_empty())
            .unwrap_or_else(|| ANY_HOST.to_owned()),
    };
    let port = match (options.port, text(env, "LIBRAND_PORT")?) {
        (Some(port), _) if port != 0 => port,
        (_, Some(port)) => port
            .trim()
            .parse()
            .with_context(|| format!("LIBRAND_PORT is not a port number: {port:?}"))?,
        (_, None) => DEFAULT_PORT,
    };
    Ok((host, port))
}

impl Config {
    /// Also creates the config folder and, unless one is given, the signing key in it.
    pub fn load(options: &Options, env: Env<'_>) -> anyhow::Result<Self> {
        let config_dir = config_dir(options, env);
        let media_root = folder(
            options.media.as_deref(),
            env,
            "LIBRAND_MEDIA_ROOT",
            "/media",
        );
        fs::create_dir_all(&config_dir)
            .with_context(|| format!("could not create {}", config_dir.display()))?;
        let password = text(env, "LIBRAND_PASSWORD")?.unwrap_or_default();
        let secret = match text(env, "LIBRAND_SECRET")? {
            Some(secret) if !secret.is_empty() => secret,
            _ => load_secret(&config_dir.join("secret.key")),
        };
        Ok(Self {
            config_dir,
            media_root,
            password,
            secret,
        })
    }

    #[must_use]
    pub fn cache_dir(&self) -> PathBuf {
        self.config_dir.join("cache")
    }
}

/// A per-install signing key, created on first start and kept in the config folder.
fn load_secret(path: &Path) -> String {
    match fs::read(path) {
        Ok(data) => {
            let stored = data.is_ascii().then(|| String::from_utf8(data).ok());
            let stored = stored.flatten().map(|text| text.trim().to_owned());
            match stored {
                Some(secret) if secret.len() >= MIN_SECRET_LEN => return secret,
                _ => tracing::warn!(path = %path.display(), "unusable key, making a new one"),
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read the key, making a new one");
        }
    }
    let secret = hex(&rand::rng().random::<[u8; 32]>());
    if let Err(error) = store_secret(path, &secret) {
        tracing::warn!(path = %path.display(), %error, "could not store the key; sessions end on restart");
    }
    secret
}

/// Only the owner may read the file, from the first byte on.
fn store_secret(path: &Path, secret: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(secret.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.into())
        }
    }

    #[test]
    fn options_beat_variables_and_empty_options_do_not_count() {
        let vars = env(&[("LIBRAND_HOST", "10.0.0.1"), ("LIBRAND_PORT", " 80 ")]);
        let given = Options {
            host: Some("::1".into()),
            port: Some(9),
            ..Options::default()
        };
        assert_eq!(address(&given, &vars).unwrap(), ("::1".into(), 9));
        let empty = Options {
            host: Some(String::new()),
            port: Some(0),
            ..Options::default()
        };
        assert_eq!(address(&empty, &vars).unwrap(), ("10.0.0.1".into(), 80));
        let nothing = address(&Options::default(), &env(&[("LIBRAND_HOST", "")]));
        assert_eq!(nothing.unwrap(), (ANY_HOST.into(), 8765));
        assert!(address(&Options::default(), &env(&[("LIBRAND_PORT", "")])).is_err());

        let option = Some(OsStr::new(""));
        let vars = env(&[("A", "/from-env"), ("B", "")]);
        assert_eq!(folder(option, &vars, "A", "/x"), Path::new("/from-env"));
        assert_eq!(folder(None, &vars, "B", "/x"), Path::new("."));
        assert_eq!(folder(option, &vars, "C", "/x"), Path::new("/x"));
    }

    #[test]
    fn an_empty_secret_variable_means_the_key_file() {
        let dir = tempfile::tempdir().unwrap();
        let options = Options {
            config: Some(dir.path().join("made/for me").into()),
            ..Options::default()
        };
        let vars = [("LIBRAND_SECRET", "")];
        let first = Config::load(&options, &env(&vars)).unwrap();
        assert_eq!(first.secret.len(), 64);
        let again = Config::load(&options, &env(&vars)).unwrap();
        assert_eq!(again.secret, first.secret);
        let given = Config::load(&options, &env(&[("LIBRAND_SECRET", "short")])).unwrap();
        assert_eq!(given.secret, "short");
    }

    #[test]
    fn a_stored_key_is_kept_or_replaced_and_options_beat_variables() {
        let dir = tempfile::tempdir().unwrap();
        let (key, wrong) = (dir.path().join("secret.key"), dir.path().join("wrong"));
        let options = Options {
            config: Some(dir.path().into()),
            media: Some("/right".into()),
            ..Options::default()
        };
        let wrong_text = wrong.to_str().unwrap();
        let load = |secret| {
            let folders = ["LIBRAND_CONFIG", "LIBRAND_MEDIA_ROOT"].map(|name| (name, wrong_text));
            let vars = [folders[0], folders[1], ("LIBRAND_SECRET", secret)];
            Config::load(&options, &env(&vars)).unwrap()
        };
        assert_eq!(load("given").media_root, Path::new("/right"));
        assert!(!key.exists() && !wrong.exists());
        let kept = "k".repeat(40);
        fs::write(&key, format!("{kept}\r\n")).unwrap();
        assert_eq!(load("").secret, kept);
        let garbled = [b"\xef\xbb\xbf\xff".as_slice(), &[b'k'; 64]].concat();
        for unusable in [b"short".as_slice(), &garbled] {
            fs::write(&key, unusable).unwrap();
            let secret = load("").secret;
            assert!(secret.len() == 64 && secret.bytes().all(|c| c.is_ascii_hexdigit()));
            assert_eq!(fs::read_to_string(&key).unwrap(), secret);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&key).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
