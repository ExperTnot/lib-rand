//! Measures the app with large libraries. Windows are drawn, but never shown.
//!
//! ```text
//! cargo run -p librand --release --example bench -- fill --media FOLDER --data-dir D --cache-dir C
//! cargo run -p librand --release --example bench -- feed --data-dir D --cache-dir C
//! cargo run -p librand --release --example bench -- search
//! ```

mod hidden;

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use clap::{Parser, Subcommand};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, ScrollDelta, point, px, test::TestWindowExt as _,
};
use hidden::{Step, drive, open, open_new, pause, set};
use librand::{args::Args, backend::Backend, bounds::USUAL};
use librand_core::{Kind, Priority, ThumbOutcome, library::FoundFile, run_scan};
use serde_json::json;

#[derive(Parser)]
struct Options {
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Makes a library that has every file of a folder many times, with thumbnails
    Fill {
        #[arg(long)]
        media: PathBuf,
        #[arg(long, default_value_t = 500)]
        copies: usize,
        #[command(flatten)]
        places: Args,
    },
    /// Scrolls through the feed: time per frame, and memory
    Feed {
        #[arg(long, default_value_t = 30)]
        seconds: u64,
        /// Pixels per scroll step; 700 is about a page
        #[arg(long, default_value_t = 40)]
        step: u16,
        #[command(flatten)]
        places: Args,
    },
    /// Types into the search field of a library with this many items
    Search {
        #[arg(long, default_value_t = 100_000)]
        items: usize,
    },
}

fn configure(backend: &Backend, folders: &[String], view: &str) {
    let settings = [
        ("paths", json!(folders)),
        ("rescan_on_start", json!(false)),
        ("view", json!(view)),
        ("theme", json!("dark")),
    ];
    set(backend, settings);
}

fn fill(media: &Path, copies: usize, places: &Args) -> Step {
    let backend = open(places)?;
    let media = std::path::absolute(media)?;
    let folder = media.to_string_lossy().into_owned();
    let library = &backend.library;
    run_scan(library, std::slice::from_ref(&folder), &|_| {}, &|| false)?;
    let items = library.items()?;
    let mut folders = vec![folder.clone()];
    for item in items.iter() {
        let ThumbOutcome::Ready(thumb) = backend.thumbs.wait_for(item, Priority::Now) else {
            println!("no thumbnail for {}", item.path);
            continue;
        };
        for copy in 1..copies {
            let mut item = item.clone();
            item.path = item
                .path
                .replacen(&folder, &format!("{folder} {copy:03}"), 1)
                .into();
            fs::copy(&thumb, backend.thumbs.path_for(&item))?;
        }
    }
    for copy in 1..copies {
        let copied = format!("{folder} {copy:03}");
        let files = items.iter().map(|item| FoundFile {
            path: item.path.replacen(&folder, &copied, 1),
            kind: item.kind,
            title: item.title.to_string(),
            size: item.size,
            mtime: item.mtime,
        });
        library.upsert_many(&files.collect::<Vec<_>>())?;
        folders.push(copied);
    }
    configure(&backend, &folders, "feed");
    println!("{} items", library.total_count()?);
    Ok(())
}

fn memory() -> f64 {
    let used = memory_stats::memory_stats().map_or(0, |memory| memory.physical_mem);
    used as f64 / f64::from(1 << 20)
}

fn report(what: &str, mut times: Vec<Duration>) {
    if times.is_empty() {
        return;
    }
    times.sort_unstable();
    let at = |percent: usize| times[(times.len() - 1) * percent / 100].as_secs_f64() * 1000.0;
    println!(
        "{what}: {} times, median {:.2} ms, 95 % {:.2} ms, 99 % {:.2} ms, worst {:.2} ms",
        times.len(),
        at(50),
        at(95),
        at(99),
        at(100)
    );
}

async fn scroll_feed(mut cx: AsyncApp, window: AnyWindowHandle, seconds: u64, step: u16) -> Step {
    pause(&cx, 2000).await;
    println!("memory at the start: {:.0} MB", memory());
    let (started, mut noted) = (Instant::now(), 0);
    let mut frames = Vec::new();
    while started.elapsed() < Duration::from_secs(seconds) {
        let frame = Instant::now();
        cx.update_window(window, |_, window, cx| {
            let step = ScrollDelta::Pixels(point(px(0.0), px(-f32::from(step))));
            window.scroll("feed", step, cx);
        })?;
        frames.push(frame.elapsed());
        let second = started.elapsed().as_secs();
        if second > noted {
            // Freed textures are only let go with a flush. Showing a frame does that, which
            // never happens here; reading one back does it as well.
            cx.update_window(window, |_, window, _| window.render_to_image())??;
        }
        if second > noted && second.is_multiple_of(5) {
            println!("memory after {second} s: {:.0} MB", memory());
        }
        noted = second;
        pause(&cx, 7).await;
    }
    println!("scrolled {} pixels", frames.len() * usize::from(step));
    // Each step draws two frames: before the event and after it.
    report("a scroll step", frames);
    Ok(())
}

async fn type_queries(mut cx: AsyncApp, window: AnyWindowHandle) -> Step {
    pause(&cx, 2000).await;
    let count = |cx: &mut AsyncApp| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find("count").label().unwrap_or_default().to_owned()
        })
    };
    cx.update_window(window, |_, window, cx| window.press("ctrl-f", cx))?;
    let (mut keys, mut answers) = (Vec::new(), Vec::new());
    for query in ["mountains 0123", "4", " | 77", " holiday", "zzz"] {
        let before = count(&mut cx)?;
        for letter in query.chars() {
            let key = Instant::now();
            cx.update_window(window, |_, window, cx| {
                window.input(&letter.to_string(), cx);
            })?;
            keys.push(key.elapsed());
            pause(&cx, 60).await;
        }
        let asked = Instant::now();
        let mut slowest = Duration::ZERO;
        loop {
            let turn = Instant::now();
            pause(&cx, 1).await;
            let now = count(&mut cx)?;
            slowest = slowest.max(turn.elapsed());
            if now != before || asked.elapsed() > Duration::from_secs(3) {
                println!("“{query}”: {now} after {} ms", asked.elapsed().as_millis());
                break;
            }
        }
        answers.push(slowest);
    }
    report("a key with two frames", keys);
    report("the longest frame while counting", answers);
    println!("memory: {:.0} MB", memory());
    Ok(())
}

fn main() -> Step {
    match Options::parse().what {
        What::Fill {
            media,
            copies,
            places,
        } => fill(&media, copies, &places),
        What::Feed {
            seconds,
            step,
            places,
        } => {
            let backend = open(&places)?;
            while let Some(feed) = backend.saved_feed(|_| true) {
                backend.forget_feed(&feed.filters);
            }
            drive(backend, USUAL, move |cx, window| {
                scroll_feed(cx, window, seconds, step)
            });
            Ok(())
        }
        What::Search { items } => {
            let home = tempfile::tempdir()?;
            let backend = open_new(&home)?;
            let folder = home.path().join("media");
            let files: Vec<_> = (0..items)
                .map(|index| {
                    let title = format!("Holiday clip {index:06} in the mountains");
                    let year = format!("{}", 1990 + index % 40);
                    let path = folder.join(year).join(format!("{title}.mp4"));
                    FoundFile {
                        path: path.to_string_lossy().into_owned(),
                        kind: Kind::Video,
                        title,
                        size: 1,
                        mtime: 1.0,
                    }
                })
                .collect();
            backend.library.upsert_many(&files)?;
            configure(&backend, &[folder.to_string_lossy().into_owned()], "grid");
            drive(backend, USUAL, type_queries);
            Ok(())
        }
    }
}
