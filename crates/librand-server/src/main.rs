//! lib-rand web app: the same library, search and karmic dice, served to a browser.

mod api;
mod app;
mod assets;
mod auth;
mod body;
mod config;
mod error;
mod feeds;
mod files;
mod health;
mod item;
mod library;
mod logging;
mod media;
mod paths;

#[cfg(target_os = "linux")]
mod privileges;
mod rolls;
mod serve;
mod settings;
#[cfg(test)]
mod tests;

use std::env;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

use anyhow::Context;
use clap::Parser;
use librand_core::ThumbOptions;

use crate::app::App;
use crate::config::{Config, Env, Options};

/// musl's allocator is slow with several threads.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Threads that answer requests. Disk and database work has threads of its own.
const MAX_WORKERS: usize = 4;

#[derive(Parser)]
#[command(name = "librand-web", version, about = "lib·rand web app")]
struct Cli {
    #[command(flatten)]
    options: Options,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Exit successfully if the server of this machine or container answers
    Healthcheck,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let env = |name: &str| env::var_os(name);
    let result = match cli.command {
        Some(Command::Healthcheck) => {
            config::address(&cli.options, &env).and_then(|(host, port)| health::check(&host, port))
        }
        None => run(&cli.options, &env),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("librand-web: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(options: &Options, env: Env<'_>) -> anyhow::Result<()> {
    logging::start(env);
    // While this is the only thread, and before any file is made.
    #[cfg(target_os = "linux")]
    privileges::drop_root(&config::config_dir(options, env), env)?;

    let (host, port) = config::address(options, env)?;
    let config = Config::load(options, env)?;
    tracing::info!(
        "lib·rand web on http://{host}:{port} (media {}, config {}, password {})",
        config.media_root.display(),
        config.config_dir.display(),
        if config.password.is_empty() {
            "off"
        } else {
            "on"
        },
    );
    let app = Arc::new(App::open(&config, ThumbOptions::default())?);
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(cores.min(MAX_WORKERS))
        .thread_name("web")
        .enable_all()
        .build()
        .context("could not start the runtime")?;
    let result = runtime.block_on(serve::listen_and_serve(&host, port, app));
    // Whatever still hangs on a slow disk ends with the process.
    runtime.shutdown_background();
    result
}
