//! Log lines on standard output, in local time.

use std::fmt;
use std::io::{self, IsTerminal};

use jiff::ZonedDateTime;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;

use crate::config::Env;

struct LocalTime;

impl FormatTime for LocalTime {
    fn format_time(&self, writer: &mut Writer<'_>) -> fmt::Result {
        write!(
            writer,
            "{}",
            ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S.%3f")
        )
    }
}

/// Reads `LIBRAND_LOG_LEVEL`, which takes the level names of Python; anything else means
/// INFO.
pub fn start(env: Env<'_>) {
    let name = env("LIBRAND_LOG_LEVEL").unwrap_or_default();
    tracing_subscriber::fmt()
        .with_max_level(level(&name.to_string_lossy()))
        .with_writer(io::stdout)
        .with_ansi(io::stdout().is_terminal())
        .with_timer(LocalTime)
        .with_thread_names(true)
        .init();
}

fn level(name: &str) -> LevelFilter {
    match name.trim().to_uppercase().as_str() {
        "CRITICAL" | "FATAL" | "ERROR" => LevelFilter::ERROR,
        "WARNING" | "WARN" => LevelFilter::WARN,
        "DEBUG" => LevelFilter::DEBUG,
        "NOTSET" | "TRACE" => LevelFilter::TRACE,
        _ => LevelFilter::INFO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_level_names() {
        assert_eq!(level(" warning "), LevelFilter::WARN);
        assert_eq!(level("CRITICAL"), LevelFilter::ERROR);
        assert_eq!(level("NOTSET"), LevelFilter::TRACE);
        assert_eq!(level(""), LevelFilter::INFO);
        assert_eq!(level("nonsense"), LevelFilter::INFO);
    }
}
