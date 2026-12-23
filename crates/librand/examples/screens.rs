//! Takes a picture of every screen, with a real renderer but without showing a window.
//!
//! `cargo run -p librand --example screens -- --media FOLDER --out FOLDER [--theme light]`

mod hidden;

use std::path::PathBuf;

use anyhow::Context as _;
use clap::Parser;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Pixels, Size, Window, px,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use hidden::{Step, drive, open_new, pause, set};
use librand_core::run_scan;
use serde_json::json;

#[derive(Parser)]
struct Options {
    /// Folder with some audio and video files
    #[arg(long)]
    media: PathBuf,
    /// Folder for the pictures
    #[arg(long)]
    out: PathBuf,
    #[arg(long, default_value = "dark")]
    theme: String,
}

const NORMAL: Size<Pixels> = Size {
    width: px(1180.0),
    height: px(760.0),
};
const NARROW: Size<Pixels> = Size {
    width: px(700.0),
    height: px(900.0),
};

struct Tour {
    cx: AsyncApp,
    window: AnyWindowHandle,
    out: PathBuf,
    theme: String,
}

impl Tour {
    fn act(&mut self, act: impl FnOnce(&mut Window, &mut App)) -> Step {
        self.cx
            .update_window(self.window, |_, window, cx| act(window, cx))
    }

    async fn pause(&self, ms: u64) {
        pause(&self.cx, ms).await;
    }

    async fn press(&mut self, keys: &str) -> Step {
        for key in keys.split(' ') {
            self.act(|window, cx| window.press(key, cx))?;
            self.pause(150).await;
        }
        Ok(())
    }

    async fn click(&mut self, id: &'static str) -> Step {
        self.act(|window, cx| window.click(id, cx))?;
        self.pause(300).await;
        Ok(())
    }

    async fn click_label(&mut self, label: &str) -> Step {
        self.act(|window, cx| {
            let center = window.find_by_label(label).bounds().center();
            window.drag(center, center, cx);
        })?;
        self.pause(300).await;
        Ok(())
    }

    fn resize(&mut self, size: Size<Pixels>) -> Step {
        self.act(|window, _| window.resize(size))
    }

    async fn shoot(&mut self, name: &str) -> Step {
        self.act(|window, cx| window.render_frame(cx))?;
        self.pause(400).await;
        let image = self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.render_to_image()
        })??;
        let path = self.out.join(format!("rs-{}-{name}.png", self.theme));
        image
            .save(&path)
            .with_context(|| format!("could not write {}", path.display()))
    }

    async fn run(&mut self) -> Step {
        self.pause(400).await;
        self.shoot("empty").await?;
        self.press("ctrl-r").await?;
        self.pause(6000).await;
        self.press("home right").await?;
        self.shoot("grid").await?;
        self.resize(NARROW)?;
        self.pause(800).await;
        self.shoot("grid-narrow").await?;
        self.resize(NORMAL)?;
        self.pause(800).await;

        self.click("layout").await?;
        self.shoot("layout-menu").await?;
        self.press("escape").await?;
        for menu in ["File", "Library", "Roll", "View", "Help"] {
            self.click(menu).await?;
            self.shoot(&format!("menu-{}", menu.to_lowercase())).await?;
            self.press("escape").await?;
        }
        self.press("shift-f10").await?;
        self.shoot("card-menu").await?;
        self.press("escape").await?;

        self.press("ctrl-,").await?;
        self.pause(1500).await;
        for page in 0..5 {
            self.shoot(&format!("settings-{page}")).await?;
            self.press("down").await?;
        }
        self.press("up up up").await?;
        self.click("add-player").await?;
        self.shoot("player").await?;
        self.press("escape").await?;
        self.pause(500).await;
        self.press("escape").await?;
        self.pause(500).await;

        for (keys, name) in [("ctrl-i", "details"), ("f1", "shortcuts")] {
            self.press(keys).await?;
            self.shoot(name).await?;
            self.press("escape").await?;
            self.pause(500).await;
        }
        self.click("Help").await?;
        self.click_label("About lib·rand").await?;
        self.shoot("about").await?;
        self.press("escape").await?;
        self.pause(500).await;
        self.click("Roll").await?;
        self.click_label("Clear roll history…").await?;
        self.shoot("confirm").await?;
        self.press("escape").await?;
        self.pause(500).await;

        self.click("layout").await?;
        self.click_label("Feed, endless").await?;
        self.pause(3000).await;
        self.shoot("feed").await?;
        self.resize(NARROW)?;
        self.pause(1500).await;
        self.shoot("feed-narrow").await
    }
}

fn main() -> anyhow::Result<()> {
    let options = Options::parse();
    std::fs::create_dir_all(&options.out)?;
    let home = tempfile::tempdir()?;
    let media = std::path::absolute(&options.media)?;
    let backend = open_new(&home)?;
    let settings = [
        ("paths", json!([media])),
        ("theme", json!(options.theme)),
        ("rescan_on_start", json!(false)),
        ("grid_rows", json!(3)),
        ("grid_cols", json!(3)),
    ];
    set(&backend, settings);
    let folders = [media.to_string_lossy().into_owned()];
    run_scan(&backend.library, &folders, &|_| {}, &|| false)?;
    let (out, theme) = (options.out, options.theme);
    drive(backend, NORMAL, |cx, window| async move {
        let mut tour = Tour {
            cx,
            window,
            out,
            theme,
        };
        tour.run().await
    });
    Ok(())
}
