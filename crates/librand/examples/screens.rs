//! Takes a picture of every screen, with a real renderer but without showing a window.
//!
//! `cargo run -p librand --example screens -- --media FOLDER --out FOLDER [--theme light]`

mod hidden;

use std::path::PathBuf;

use anyhow::Context as _;
use clap::Parser;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Pixels, ScrollDelta, Size, Window, point, px,
    test::{TestQueryExt as _, TestWindowExt},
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
const TALL: Size<Pixels> = Size {
    width: px(560.0),
    height: px(900.0),
};
const SQUARE: Size<Pixels> = Size {
    width: px(800.0),
    height: px(800.0),
};
const SMALLEST: Size<Pixels> = librand::bounds::SMALLEST;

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
        self.act(TestWindowExt::render_frame)?;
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

    /// Shoots in every size of the window.
    async fn shoot_sizes(&mut self, name: &str) -> Step {
        self.shoot(name).await?;
        for (size, suffix) in [(TALL, "tall"), (SQUARE, "square"), (SMALLEST, "small")] {
            self.resize(size)?;
            self.pause(1200).await;
            self.shoot(&format!("{name}-{suffix}")).await?;
        }
        self.resize(NORMAL)?;
        self.pause(1200).await;
        Ok(())
    }

    /// Shoots what a key or a click opens, and closes it.
    async fn shoot_open(&mut self, name: &str) -> Step {
        self.pause(500).await;
        self.shoot(name).await?;
        self.press("escape").await?;
        self.pause(500).await;
        Ok(())
    }

    async fn run(&mut self) -> Step {
        self.pause(400).await;
        self.shoot("empty").await?;
        self.press("/").await?;
        self.act(|window, cx| window.input("beach | track", cx))?;
        self.press("enter escape escape r").await?;
        // The cards ask for their thumbnails when they are drawn.
        self.act(TestWindowExt::render_frame)?;
        self.pause(6000).await;
        self.press("home right").await?;
        self.shoot_sizes("grid").await?;

        for menu in ["File", "Library", "Roll", "View", "Help"] {
            self.click(menu).await?;
            self.shoot_open(&format!("menu-{}", menu.to_lowercase()))
                .await?;
        }
        self.click("cards").await?;
        self.shoot_open("cards-menu").await?;
        self.click("past-rolls").await?;
        self.shoot_open("past-rolls").await?;
        self.press("r").await?;
        self.pause(3000).await;
        self.press("/ escape home shift-f10").await?;
        self.shoot("card-menu").await?;
        self.click_label("Remove from library").await?;
        self.shoot("removed").await?;
        self.press("f1").await?;
        self.shoot_open("shortcuts").await?;
        self.click("Help").await?;
        self.click_label("About lib-rand").await?;
        self.shoot_open("about").await?;

        self.press("ctrl-,").await?;
        self.shoot_sizes("settings").await?;
        self.click("add-player").await?;
        self.shoot("settings-player").await?;
        self.click("cancel-player").await?;
        self.click("reset-chances").await?;
        self.click("confirm").await?;
        self.shoot("message").await?;
        self.pause(4000).await; // it is gone before the next picture
        self.act(|window, cx| {
            let down = ScrollDelta::Pixels(point(px(0.0), px(-5000.0)));
            window.scroll("settings-page", down, cx);
        })?;
        self.pause(300).await;
        self.click("clear-rolls").await?;
        self.shoot_open("settings-end").await?;

        self.press("/").await?;
        self.act(|window, cx| window.input("nothing like this", cx))?;
        self.pause(500).await;
        self.shoot("no-match").await?;
        self.press("escape escape").await?;

        self.click("cards").await?;
        self.click_label("Feed").await?;
        self.pause(3000).await;
        self.shoot_sizes("feed").await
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
