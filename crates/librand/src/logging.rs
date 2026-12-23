//! Log file `logs/librand.log`: 10 MB, five older files kept, in the line format of the
//! Python releases. The app's own crates log from `LIBRAND_LOG_LEVEL` (default DEBUG) up,
//! everything else from WARNING up.

use std::{
    backtrace::Backtrace,
    env, fmt as std_fmt,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    panic,
    path::{Path, PathBuf},
    sync::Arc,
};

use jiff::Zoned;
use parking_lot::Mutex;
use tracing::{Event, Level, Subscriber, level_filters::LevelFilter};
use tracing_subscriber::{
    Layer,
    filter::Targets,
    fmt::{
        self, FmtContext, FormatEvent, FormatFields, MakeWriter,
        format::{DefaultFields, Writer},
    },
    layer::SubscriberExt,
    registry::LookupSpan,
    util::SubscriberInitExt,
};

const MAX_BYTES: u64 = 10 * 1024 * 1024;
const BACKUPS: u32 = 5;
const OWN_CRATES: [&str; 3] = ["librand", "librand_core", "librand_shell"];

/// The log file: when a line would take it past the limit, it becomes `librand.log.1`.
struct RotatingFile {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    max_bytes: u64,
}

impl RotatingFile {
    fn open(path: PathBuf, max_bytes: u64) -> io::Result<Self> {
        let mut log = Self {
            path,
            file: None,
            size: 0,
            max_bytes,
        };
        log.reopen()?;
        Ok(log)
    }

    fn reopen(&mut self) -> io::Result<()> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    fn backup(&self, number: u32) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(format!(".{number}"));
        name.into()
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        for number in (1..BACKUPS).rev() {
            // Missing files are normal here.
            let _ = fs::rename(self.backup(number), self.backup(number + 1));
        }
        // Another program may hold the file; then the log simply goes on in it.
        let _ = fs::rename(&self.path, self.backup(1));
        self.reopen()
    }
}

impl Write for RotatingFile {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let len = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if self.size > 0 && self.size.saturating_add(len) > self.max_bytes {
            self.rotate()?;
        }
        let file = self.file.as_mut().ok_or(io::ErrorKind::NotFound)?;
        file.write_all(line)?;
        self.size = self.size.saturating_add(len);
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), File::flush)
    }
}

#[derive(Clone)]
struct SharedFile(Arc<Mutex<RotatingFile>>);

impl Write for SharedFile {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.0.lock().write(line)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().flush()
    }
}

impl MakeWriter<'_> for SharedFile {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

/// `2026-01-31 12:00:00.123 INFO    [main] librand::app: message`
struct LineFormat;

impl<S, N> FormatEvent<S, N> for LineFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> std_fmt::Result {
        let meta = event.metadata();
        let level = match *meta.level() {
            Level::ERROR => "ERROR",
            Level::WARN => "WARNING",
            Level::INFO => "INFO",
            Level::DEBUG => "DEBUG",
            Level::TRACE => "TRACE",
        };
        let thread = std::thread::current();
        write!(
            writer,
            "{} {level:<7} [{}] {}: ",
            Zoned::now().strftime("%Y-%m-%d %H:%M:%S.%3f"),
            thread.name().unwrap_or("?"),
            meta.target(),
        )?;
        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

fn level_from(name: &str) -> LevelFilter {
    match name.trim().to_ascii_uppercase().as_str() {
        "INFO" => LevelFilter::INFO,
        "WARNING" | "WARN" => LevelFilter::WARN,
        "ERROR" | "CRITICAL" | "FATAL" => LevelFilter::ERROR,
        _ => LevelFilter::DEBUG,
    }
}

fn targets(own: LevelFilter) -> Targets {
    Targets::new()
        .with_default(LevelFilter::WARN)
        .with_targets(OWN_CRATES.map(|name| (name, own)))
}

/// Starts logging to `dir/librand.log` and to stderr, and logs panics.
pub fn init(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join("librand.log");
    let file = SharedFile(Arc::new(Mutex::new(RotatingFile::open(
        path.clone(),
        MAX_BYTES,
    )?)));
    let level = level_from(&env::var("LIBRAND_LOG_LEVEL").unwrap_or_default());
    let layer = fmt::layer()
        .event_format(LineFormat)
        .fmt_fields(DefaultFields::new())
        .with_ansi(false);
    let started = tracing_subscriber::registry()
        .with(layer.with_writer(file).with_filter(targets(level)))
        .with(
            fmt::layer()
                .event_format(LineFormat)
                .fmt_fields(DefaultFields::new())
                .with_ansi(false)
                .with_writer(io::stderr)
                .with_filter(targets(level)),
        )
        .try_init();
    if started.is_err() {
        return Ok(()); // logging already runs in this process
    }
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        tracing::error!(target: "librand::crash", "{info}\n{}", Backtrace::force_capture());
        previous(info);
    }));
    tracing::info!("{}", "=".repeat(60));
    tracing::info!("lib-rand {} starting", env!("CARGO_PKG_VERSION"));
    tracing::info!("{} {}", env::consts::OS, env::consts::ARCH);
    tracing::info!("Log file: {} (level {level})", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_log_is_rotated_and_five_older_ones_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("librand.log");
        let mut log = RotatingFile::open(path.clone(), 10).unwrap();
        for number in 0..9 {
            log.write_all(format!("line {number}\n").as_bytes())
                .unwrap();
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "line 8\n");
        assert_eq!(fs::read_to_string(log.backup(1)).unwrap(), "line 7\n");
        assert_eq!(fs::read_to_string(log.backup(5)).unwrap(), "line 3\n");
        assert!(!log.backup(6).exists());
    }

    #[test]
    fn an_existing_log_is_continued() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("librand.log");
        fs::write(&path, "old\n").unwrap();
        let mut log = RotatingFile::open(path.clone(), 100).unwrap();
        log.write_all(b"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "old\nnew\n");
    }

    #[test]
    fn level_names_are_the_python_ones() {
        assert_eq!(level_from(""), LevelFilter::DEBUG);
        assert_eq!(level_from("nonsense"), LevelFilter::DEBUG);
        assert_eq!(level_from(" warning "), LevelFilter::WARN);
        assert_eq!(level_from("Critical"), LevelFilter::ERROR);
        assert_eq!(level_from("info"), LevelFilter::INFO);
    }

    #[test]
    fn only_the_own_crates_log_below_warning() {
        let filter = targets(LevelFilter::DEBUG);
        assert!(filter.would_enable("librand::app", &Level::DEBUG));
        assert!(filter.would_enable("librand_core::scan", &Level::DEBUG));
        assert!(!filter.would_enable("gpui::window", &Level::INFO));
        assert!(filter.would_enable("gpui::window", &Level::WARN));
    }
}
