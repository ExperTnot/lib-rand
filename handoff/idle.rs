//! Temporary: sits idle with a roll or the feed, for measuring from outside.
#![allow(clippy::all, warnings)]
use gpui_kit::AppContext as _;
mod hidden;
use gpui_kit::test::TestWindowExt as _;
use hidden::{drive, open_new, pause, set};
use librand::bounds::USUAL;
use librand_core::run_scan;
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (media, view) = (args.next().ok_or_else(|| anyhow::anyhow!("two arguments"))?, args.next().ok_or_else(|| anyhow::anyhow!("two arguments"))?);
    let home = tempfile::tempdir()?;
    let backend = open_new(&home)?;
    set(&backend, [
        ("paths", json!([media])),
        ("theme", json!("dark")),
        ("view", json!(view)),
        ("rescan_on_start", json!(false)),
        ("grid_rows", json!(3)),
        ("grid_cols", json!(3)),
    ]);
    run_scan(&backend.library, &[media.clone()], &|_| {}, &|| false)?;
    drive(backend, USUAL, move |mut cx, window| async move {
        pause(&cx, 500).await;
        if view == "grid" {
            cx.update_window(window, |_, window, cx| window.press("ctrl-r", cx))?;
        }
        for _ in 0..60 {
            cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
            pause(&cx, 100).await;
        }
        pause(&cx, 24000).await;
        Ok(())
    });
    Ok(())
}
