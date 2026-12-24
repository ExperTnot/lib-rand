//! lib-rand: roll the dice on your media library.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use anyhow::Context as _;
use clap::Parser as _;
use gpui_kit::{App, AppContext as _, QuitMode, TitlebarOptions, WindowOptions};
use librand::{
    actions,
    app::{MainWindow, TITLE},
    args::{Args, Paths},
    backend::Backend,
    bounds,
    icons::AppAssets,
    logging,
};

fn main() -> ExitCode {
    let result = run(&Args::parse());
    let code = match &result {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!("lib-rand could not start: {error:#}");
            1
        }
    };
    tracing::info!("lib-rand exiting with code {code}");
    ExitCode::from(code)
}

fn run(args: &Args) -> anyhow::Result<()> {
    let paths = Paths::resolve(args).context("the system names no folder for app data")?;
    logging::init(&paths.logs())?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data = %paths.data.display(),
        cache = %paths.cache.display(),
        "lib-rand starting"
    );
    let backend = Backend::open(paths)?;
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(|cx| start(backend, cx));
    Ok(())
}

fn start(backend: Backend, cx: &mut App) {
    gpui_kit::init(cx);
    actions::bind_keys(cx);
    // The app ends itself once its files are written.
    cx.set_quit_mode(QuitMode::Explicit);
    let stored = backend.settings.get("win_bounds");
    let options = WindowOptions {
        window_bounds: Some(bounds::restore(stored.as_ref(), cx)),
        window_min_size: Some(bounds::SMALLEST),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..TitlebarOptions::default()
        }),
        app_id: Some("librand".to_owned()),
        ..WindowOptions::default()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        let view = cx.new(|cx| MainWindow::new(backend, window, cx));
        let closing = view.clone();
        window.on_window_should_close(cx, move |window, cx| {
            closing.update(cx, |view, cx| view.shut_down(window, cx));
            true
        });
        view
    });
    cx.spawn(async move |cx| {
        if let Err(error) = opened.await {
            tracing::error!("Could not open the window: {error:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}
