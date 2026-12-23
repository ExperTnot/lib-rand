//! Command line and the folders the app works in.

use std::{env, path::PathBuf};

use clap::Parser;

/// Roll the dice on your media library.
#[derive(Debug, Clone, Default, Parser)]
#[command(name = "librand", version)]
pub struct Args {
    /// Folder for the library, settings, history and logs
    #[arg(long, value_name = "DIR")]
    pub data_dir: Option<PathBuf>,
    /// Folder for cached thumbnails
    #[arg(long, value_name = "DIR")]
    pub cache_dir: Option<PathBuf>,
}

/// Where the app keeps its files; the same places as the Python releases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl Paths {
    /// The folders from the command line, else the ones Qt used for organisation
    /// `librand` and application `lib-rand`. `None` when the system names none.
    #[must_use]
    pub fn resolve(args: &Args) -> Option<Self> {
        let (data, cache) = default_dirs(|name| env::var_os(name).map(PathBuf::from));
        Some(Self {
            data: args.data_dir.clone().or(data)?,
            cache: args.cache_dir.clone().or(cache)?,
        })
    }

    #[must_use]
    pub fn settings(&self) -> PathBuf {
        self.data.join("settings.json")
    }

    #[must_use]
    pub fn library(&self) -> PathBuf {
        self.data.join("library.db")
    }

    #[must_use]
    pub fn history(&self) -> PathBuf {
        self.data.join("history.json")
    }

    #[must_use]
    pub fn feed(&self) -> PathBuf {
        self.data.join("feed.json")
    }

    #[must_use]
    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }
}

/// The variable with the home folder.
const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
/// The variable with the folder for data, and where that is in the home folder.
const DATA: (&str, &str) = if cfg!(windows) {
    ("APPDATA", r"AppData\Roaming")
} else {
    ("XDG_DATA_HOME", ".local/share")
};
/// The same for the cache.
const CACHE: (&str, &str) = if cfg!(windows) {
    ("LOCALAPPDATA", r"AppData\Local")
} else {
    ("XDG_CACHE_HOME", ".cache")
};

fn default_dirs(var: impl Fn(&str) -> Option<PathBuf>) -> (Option<PathBuf>, Option<PathBuf>) {
    let app_dir = |(name, fallback): (&str, &str)| {
        let base = var(name)
            .filter(|dir| dir.is_absolute())
            .or_else(|| Some(var(HOME)?.join(fallback)))?;
        Some(base.join("librand").join("lib-rand"))
    };
    let cache = app_dir(CACHE);
    let cache = if cfg!(windows) {
        cache.map(|dir| dir.join("cache"))
    } else {
        cache
    };
    (app_dir(DATA), cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn flags_win_over_the_default_folders() {
        let args = Args::parse_from(["librand", "--data-dir", "d", "--cache-dir", "c"]);
        let paths = Paths::resolve(&args).unwrap();
        assert_eq!(paths.data, Path::new("d"));
        assert_eq!(paths.cache, Path::new("c"));
        assert_eq!(paths.feed(), Path::new("d").join("feed.json"));
    }

    #[cfg(windows)]
    #[test]
    fn default_folders_are_the_ones_of_the_qt_app() {
        let vars = |name: &str| match name {
            "APPDATA" => Some(PathBuf::from(r"C:\U\AppData\Roaming")),
            "LOCALAPPDATA" => Some(PathBuf::from(r"C:\U\AppData\Local")),
            _ => None,
        };
        let (data, cache) = default_dirs(vars);
        assert_eq!(
            data.unwrap(),
            Path::new(r"C:\U\AppData\Roaming\librand\lib-rand")
        );
        assert_eq!(
            cache.unwrap(),
            Path::new(r"C:\U\AppData\Local\librand\lib-rand\cache")
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn default_folders_are_the_ones_of_the_qt_app() {
        let home = |name: &str| (name == "HOME").then(|| PathBuf::from("/home/u"));
        let (data, cache) = default_dirs(home);
        assert_eq!(
            data.unwrap(),
            Path::new("/home/u/.local/share/librand/lib-rand")
        );
        assert_eq!(cache.unwrap(), Path::new("/home/u/.cache/librand/lib-rand"));

        // Like Qt, a relative XDG folder is ignored.
        let xdg = |name: &str| match name {
            "HOME" => Some(PathBuf::from("/home/u")),
            "XDG_DATA_HOME" => Some(PathBuf::from("/data")),
            "XDG_CACHE_HOME" => Some(PathBuf::from("relative")),
            _ => None,
        };
        let (data, cache) = default_dirs(xdg);
        assert_eq!(data.unwrap(), Path::new("/data/librand/lib-rand"));
        assert_eq!(cache.unwrap(), Path::new("/home/u/.cache/librand/lib-rand"));
    }
}
