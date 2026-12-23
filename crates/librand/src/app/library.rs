//! Folders, scans, and the tools and players that are installed.

use std::{sync::Arc, time::Duration};

use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::{AppContext as _, Context, PathPromptOptions, SharedString, Window};
use librand_core::{
    ScanEvent, ScanOutcome, Scanner,
    compat::{norm_case, norm_path},
};
use librand_shell::{Player, detect_players, merge_custom_players};

use super::{MainWindow, View};
use crate::{backend::Backend, format::thousands, prefs};

const STARTING: &str = "Starting scan…";

enum Message {
    Progress(String),
    Finished(Option<ScanOutcome>),
}

/// The scanner, with its news forwarded to the window.
pub(super) fn scanner(backend: &Arc<Backend>, cx: &mut Context<MainWindow>) -> Arc<Scanner> {
    let (sender, mut inbox) = mpsc::unbounded();
    let settings = Arc::clone(&backend.settings);
    let scanner = Scanner::new(
        Arc::clone(&backend.library),
        move || settings.texts("paths"),
        move |event| {
            let message = match event {
                ScanEvent::Progress(text) => Message::Progress(text.to_owned()),
                ScanEvent::Finished(outcome) => Message::Finished(outcome),
            };
            // Fails only when the window is gone.
            let _ = sender.unbounded_send(message);
        },
    );
    cx.spawn(async move |this, cx| {
        while let Some(message) = inbox.next().await {
            let received = this.update(cx, |this, cx| match message {
                Message::Progress(text) => this.on_scan_progress(text.into(), cx),
                Message::Finished(outcome) => this.on_scan_done(outcome, cx),
            });
            if received.is_err() {
                break;
            }
        }
    })
    .detach();
    Arc::new(scanner)
}

impl MainWindow {
    pub(super) fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            tracing::info!("A scan is running already");
            return;
        }
        self.scan = Some(STARTING.into());
        // After the settings are written, because the scanner reads the folders there.
        let scanner = Arc::clone(&self.scanner);
        self.jobs.post(move || {
            scanner.start();
        });
        if self.view == View::Grid && self.batches.is_empty() {
            self.show_empty_state(cx);
        }
        cx.notify();
    }

    fn on_scan_progress(&mut self, text: SharedString, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            self.scan = Some(text);
            self.refresh_scan_note(cx);
            cx.notify();
        }
    }

    fn on_scan_done(&mut self, outcome: Option<ScanOutcome>, cx: &mut Context<Self>) {
        self.scan = None;
        self.recount(cx);
        let changed = outcome.is_none_or(|outcome| outcome.changed + outcome.removed > 0);
        match self.view {
            View::Feed => self.refresh_feed_pool(cx),
            View::Grid if self.batches.is_empty() || changed => self.render_roll(cx),
            View::Grid => {}
        }
        match outcome {
            Some(outcome) => {
                tracing::info!(?outcome, "Scan done");
                // A scan that was stopped has no total.
                if let Some(total) = outcome.total.map(thousands) {
                    self.show_toast(format!("Library updated: {total} items."), 3500, cx);
                }
            }
            None => self.show_toast("The scan failed. See the log for details.", 6000, cx),
        }
        cx.notify();
    }

    /// Scans again and again when the settings ask for it.
    pub(super) fn schedule_rescans(&mut self, cx: &mut Context<Self>) {
        let seconds = u64::try_from(self.prefs.int("rescan_interval_sec")).unwrap_or_default();
        self.tasks.rescan = (seconds > 0).then(|| {
            let executor = cx.background_executor().clone();
            cx.spawn(async move |this, cx| {
                loop {
                    executor.timer(Duration::from_secs(seconds)).await;
                    if this.update(cx, |this, cx| this.start_scan(cx)).is_err() {
                        break;
                    }
                }
            })
        });
    }

    pub(super) fn add_folder(&mut self, window: &Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder = match answer.await {
                Ok(Ok(Some(folders))) => folders.into_iter().next(),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "Could not ask for a folder");
                    None
                }
                Ok(Ok(None)) | Err(_) => None,
            };
            if let Some(folder) = folder {
                let _ = this.update(cx, |this, cx| {
                    this.add_library_folder(&folder.to_string_lossy(), cx);
                });
            }
        })
        .detach();
    }

    fn add_library_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        tracing::info!(folder, "Adding a folder");
        let key = |folder: &str| norm_case(&norm_path(folder));
        let mut folders = self.prefs.texts("paths");
        if folders.iter().any(|known| key(known) == key(folder)) {
            self.show_toast("That folder is already in your library.", 4000, cx);
            return;
        }
        folders.push(folder.to_owned());
        self.change_settings([("paths".to_owned(), folders.into())], cx);
        self.start_scan(cx);
    }

    /// Looks for ffmpeg; the toolbar warns when it is missing.
    pub(super) fn find_tools(&mut self, cx: &mut Context<Self>) {
        let thumbs = Arc::clone(&self.thumbs);
        let tools = self.jobs.run(move || thumbs.tools());
        self.tasks.tools = Some(cx.spawn(async move |this, cx| {
            if let Some((ffmpeg, _)) = tools.await {
                let _ = this.update(cx, |this, cx| {
                    this.ffmpeg_missing = ffmpeg.is_none();
                    cx.notify();
                });
            }
        }));
    }

    pub(super) fn find_players(&mut self, cx: &mut Context<Self>) {
        let players = cx.background_spawn(async { detect_players() });
        self.tasks.players = Some(cx.spawn(async move |this, cx| {
            let players = players.await;
            let _ = this.update(cx, |this, _| this.detected = players);
        }));
    }

    /// The installed players and those the user added.
    pub(super) fn players(&self) -> Vec<Player> {
        let custom = prefs::custom_players(self.prefs.values());
        merge_custom_players(self.detected.clone(), &custom)
    }
}
