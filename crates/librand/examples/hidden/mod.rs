//! The main window as the examples use it: drawn, but never shown.

use std::time::Duration;

use anyhow::Context as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Pixels, Size, WindowBounds, WindowOptions, px, size,
};
use librand::{
    actions,
    app::MainWindow,
    args::{Args, Paths},
    backend::Backend,
    icons::AppAssets,
};

pub type Step = anyhow::Result<()>;

/// Opens the files in these folders; never the ones of the installed app.
pub fn open(places: &Args) -> anyhow::Result<Backend> {
    anyhow::ensure!(
        places.data_dir.is_some() && places.cache_dir.is_some(),
        "both --data-dir and --cache-dir are needed"
    );
    Backend::open(Paths::resolve(places).context("no folder for the data")?)
}

/// Opens files in new folders inside `home`.
pub fn open_new(home: &tempfile::TempDir) -> anyhow::Result<Backend> {
    open(&Args {
        data_dir: Some(home.path().join("data")),
        cache_dir: Some(home.path().join("cache")),
    })
}

pub fn set(
    backend: &Backend,
    settings: impl IntoIterator<Item = (&'static str, serde_json::Value)>,
) {
    for (name, value) in settings {
        backend.settings.set(name, value);
    }
}

/// Opens the main window without showing it, runs `act` on it and ends.
pub fn drive<F>(
    backend: Backend,
    usual: Size<Pixels>,
    act: impl FnOnce(AsyncApp, AnyWindowHandle) -> F + 'static,
) where
    F: Future<Output = Step> + 'static,
{
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            actions::bind_keys(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, usual, cx)),
                focus: false,
                show: false,
                ..WindowOptions::default()
            };
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MainWindow::new(backend, window, cx))
            });
            cx.spawn(async move |cx| {
                let result = match opened.await {
                    Ok((window, _)) => {
                        // A hidden window gets its surface when its size changes.
                        for size in [size(px(700.0), px(700.0)), usual] {
                            let _ = cx.update_window(window, |_, window, _| window.resize(size));
                            pause(cx, 300).await;
                        }
                        act(cx.clone(), window).await
                    }
                    Err(error) => Err(error),
                };
                if let Err(error) = result {
                    eprintln!("Stopped: {error:#}");
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

pub async fn pause(cx: &AsyncApp, ms: u64) {
    let timer = cx.background_executor().timer(Duration::from_millis(ms));
    timer.await;
}
