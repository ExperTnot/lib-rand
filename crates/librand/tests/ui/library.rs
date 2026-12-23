//! Folders and scanning.

use std::{fs, thread, time::Duration};

use gpui_kit::TestAppContext;
use serde_json::json;

use crate::support::{Home, Ui};

/// Scans run on a thread of their own.
fn wait_until(ui: &mut Ui<'_>, ready: impl Fn(&mut Ui<'_>) -> bool) {
    for _ in 0..500 {
        ui.settle();
        if ready(ui) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing happened");
}

#[gpui_kit::test]
fn a_new_folder_is_scanned_and_missing_files_go(cx: &mut TestAppContext) {
    let media = tempfile::tempdir().unwrap();
    for name in ["one.mp4", "two.mkv", "three.mp3", "notes.txt"] {
        fs::write(media.path().join(name), "x").unwrap();
    }
    let home = Home::new();
    let mut ui = home.open(cx);
    ui.press("ctrl-o");
    let folder = media.path().to_owned();
    ui.cx.simulate_path_prompt_response(|_| Some(vec![folder]));
    wait_until(&mut ui, |ui| {
        ui.toast().as_deref() == Some("Library updated: 3 items.")
    });
    assert_eq!(ui.label("count"), "3 items");
    assert_eq!(home.setting("paths").as_array().unwrap().len(), 1);
    ui.press("ctrl-r");
    let mut titles = ui.cards();
    titles.sort();
    assert_eq!(titles, ["one", "three", "two"]);

    fs::remove_file(media.path().join("one.mp4")).unwrap();
    ui.press("f5");
    wait_until(&mut ui, |ui| {
        ui.has("count") && ui.label("count") == "2 items"
    });
    assert_eq!(ui.cards().len(), 2);
}

#[gpui_kit::test]
fn a_folder_added_during_a_scan_is_scanned_too(cx: &mut TestAppContext) {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Enough that the first scan still runs when the second folder comes.
    for index in 0..1000 {
        fs::write(first.path().join(format!("{index}.mp4")), "x").unwrap();
    }
    fs::write(second.path().join("late.mp4"), "x").unwrap();
    let home = Home::new();
    let mut ui = home.open(cx);
    for folder in [&first, &second] {
        ui.press("ctrl-o");
        let folder = folder.path().to_owned();
        ui.cx.simulate_path_prompt_response(|_| Some(vec![folder]));
    }
    wait_until(&mut ui, |ui| {
        ui.has("count") && ui.label("count") == "1,001 items"
    });
}

#[gpui_kit::test]
fn the_library_is_scanned_at_the_start_when_wanted(cx: &mut TestAppContext) {
    let media = tempfile::tempdir().unwrap();
    fs::write(media.path().join("one.mp4"), "x").unwrap();
    let home = Home::new();
    home.set(json!({ "paths": [media.path()], "rescan_on_start": true }));
    let mut ui = home.open(cx);
    wait_until(&mut ui, |ui| {
        ui.has("count") && ui.label("count") == "1 item"
    });
}

#[gpui_kit::test]
fn a_scan_tells_which_folder_it_could_not_read(cx: &mut TestAppContext) {
    let home = Home::with_library();
    let mut ui = home.open(cx);
    ui.press("f5");
    wait_until(&mut ui, |ui| ui.toast().is_some());
    let folder = home.setting("paths")[0].as_str().unwrap().to_owned();
    assert!(ui.toast().unwrap().contains(&folder), "{:?}", ui.toast());
    assert_eq!(ui.label("count"), "40 items");
}

#[gpui_kit::test]
fn the_card_menu_tells_length_and_date(cx: &mut TestAppContext) {
    // 65 seconds of silence.
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for number in [1000_u32, 1000, 0x0008_0001] {
        wav.extend(number.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(65_000_u32.to_le_bytes());
    wav.resize(wav.len() + 65_000, 128);
    let length = u32::try_from(wav.len() - 8).unwrap();
    wav[4..8].copy_from_slice(&length.to_le_bytes());
    let media = tempfile::tempdir().unwrap();
    let song = media.path().join("song.wav");
    fs::write(&song, wav).unwrap();
    // Noon in London, so that it is that day nearly everywhere.
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_764_763_200);
    let file = fs::File::options().write(true).open(&song).unwrap();
    file.set_modified(time).unwrap();
    let home = Home::new();
    home.set(json!({ "paths": [media.path()], "rescan_on_start": true }));
    let mut ui = home.open(cx);
    wait_until(&mut ui, |ui| {
        ui.has("count") && ui.label("count") == "1 item"
    });
    ui.press("r");
    wait_until(&mut ui, |ui| {
        ui.press("home shift-f10");
        let known = ui.has_label("WAV, 63.5 KB, 1:05");
        assert!(ui.has_label("Changed 3 Dec 2025"));
        ui.press("escape");
        known
    });
}
