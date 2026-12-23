# Plan for the desktop redesign (`crates/librand`)

Nothing of this is built yet. The plan was made against `685f461` and not tried out.
`crates/librand-server/static/app.js` is the reference for behaviour and wording: see `EMPTIES`,
`fmtTime`, `openPast`, `pastRow`, `removeItem`, `commitRemoval`, `askFirst`, `drawSettings` and
`fmtSize`. The approved decisions and the rules are in [HANDOFF.md](../HANDOFF.md).

"Before" screenshots: check out `685f461` and run
`cargo run -p librand --example screens -- --media FOLDER --out FOLDER [--theme light]`.

## Steps, in order

Paths are under `crates/librand/src` unless stated.

**1. Base: `theme.rs`, `format.rs`, `card.rs`, `icons.rs`, `toast.rs`**
- Theme: `focus_ring = true` (`apply_mode` turns it off today). Labels: "Same as the device", Dark, Light.
- Sizes: one function in 1024 steps in place of `file_size` and `cache_size`. Whole numbers for bytes
  and from 100 up, otherwise one decimal, up to TB. Remove `card_meta`.
- Cards without a picture: palette colours, no shade. Remove `path_hue` and the gradient. The tooltip is
  only the path.
- Icons: remove `layout_icon`, `layout_svg` and unused variants.
- Toasts: drop those that repeat what is visible (filters cleared, search applied, at least one media
  type, removed from index).

**2. Rolls without pages: `app/rolls.rs`, `app.rs`, `deck.rs`, `grid.rs`, `backend.rs`, `prefs.rs`**
- Remove `items`, `page`, `preset`, the pages, storing the layout per roll, `RollOutcome` and
  `Backend::set_batch_layout`.
- The number of cards is the stored `grid_rows` x `grid_cols`, read only for the next roll. A roll shows
  all its cards and the grid scrolls. Page Up and Page Down scroll in both views.
- `can_roll` means that something matches. No match leads to a recount. A failed roll or count shows a
  toast; today it is only logged.
- Enter in the search drops the debounce, recounts and rolls.

**3. Bar and menus: `app/toolbar.rs`, `app/menus.rs`, `app/search.rs`, `actions.rs`, `dialogs/shortcuts.rs`**
- Order: search with "N items" or "No matches" inside at the right, clear when not empty, match case;
  Video and Audio check boxes; "9 cards" or "Feed"; Roll ("Shuffle" in the feed); space; previous and
  next; Past rolls; ffmpeg warning only when it is missing; Settings.
- Narrow, below about 900 px: icons for Video, Audio and Past rolls, and "9". Roll keeps its word. At
  560 px the controls need about 334 px, which leaves about 226 px for the search.
- Removed: brand icon, "1 / 1", scan label and bottom bar. The scan line becomes an overlay on the bar's
  lower edge, so nothing moves.
- Switching off the last media type switches to the other one.
- Five menus stay. File: Settings, Open data folder, Open log folder, Quit. Library: Add folder, Rescan.
  Roll: Roll or Shuffle, Previous roll, Next roll, Past rolls. View: Cards, Theme, Search. Help: Keyboard
  shortcuts, About. The two resets go to Settings only.
- Keys: add `r`, `/` and `?`. Ctrl+H opens Past rolls and replaces Ctrl+I. F5, Ctrl+R, Ctrl+F, Ctrl+O, F1
  and Alt+arrows stay.

**4. Past rolls: new `app/past.rs`; delete `details.rs`**
- A `PopupMenu` opened through the existing `OpenMenu`/`Place` (`Place::Past`), newest first, with a check
  at the shown roll.
- Row: time ("Today 16:05", "Yesterday ...", "16 Oct 18:33", with the year if it differs, "Unknown time"),
  search and filters joined with ", ", "N cards".
- Under the shown roll: "Picked from N items.", "N items no longer in the library." and "Use its search
  and filters", the last one only when they differ from the current ones.
- Move the parsing of stored info to filters here from `details.rs`.

**5. Undo for removal: `app/cards.rs`, `app/library.rs`, `app.rs`, `deck.rs`, `feed_model.rs`**
- `MainWindow` holds one pending removal (path, id, 10 s timer). `commit_removal()` runs at the timer, the
  next removal, a roll, a scan, and in `shut_down` before the last `jobs.run`. Afterwards recount and
  refresh the feed. A failure shows a toast.
- The card stays in place with "Removed from the library" and Undo. Enter undoes. No play, menu, copy or
  drag on it. Remove `Deck::remove`, `FeedModel::remove` and its test.

**6. Settings: new `app/settings_page.rs` and `app/player_form.rs`**
- Delete `dialogs/settings.rs` with its submodules, `command.rs`, `confirm.rs`, and `Question`, `Known`,
  `Event` and the draft.
- One scrolling page, about 640 px wide, reading `MainWindow.prefs` directly and applied at once.
- Library: folders, Add folder, Rescan now, counts, the two rescan options. Avoid repeats. Players: form in
  place. Thumbnails: quality, ffmpeg, ffprobe, Explorer thumbnails, stored thumbnails. General: theme,
  "File type and size", Past rolls Clear. Leave out "Make all thumbnails in advance": the desktop has no
  preparer.
- Questions appear in place with Cancel focused. One `FocusHandle` is used by Cancel while asking and by
  the original button afterwards.
- Text fields are stored by one idempotent `apply_fields` on blur, Enter and closing. An invalid value
  shows an error under the field and is not stored. Valid: whole numbers from 1 to 100,000 (100 for %),
  hours from 0.05, paths empty or an existing file.
- Changing the folders starts a scan. Removing or renaming a player also updates `default_player`.
- `Counts` gets videos and audio from `Library::kind_counts()`.

**7. Rest: `app/empty.rs`, `dialogs.rs`, `dialogs/about.rs`, `images.rs`**
- Empty screens: the web texts, no icons. A button only for "No folders yet" (Add folder), "No videos or
  music found" (Open settings) and "No matches" (Clear search and filters).
- Dialogs: title and X, close with Escape or a click outside, no Close button. About loses its tagline.
- Decode thumbnails with `Priority::Low`. Rolls already run in `Jobs`, separate from thumbnail requests.

**8. Screens and checks**
- `crates/librand/examples/screens.rs`: dark and light, three sizes, and 150% with
  `Window::set_scale_factor(1.5)`.
- fmt, clippy, nextest, machete. Then look at the result critically and remove what is still unnecessary.

## Toolkit facts and pitfalls (gpui-kit, gpui-component, gpui-base 1.1.0; gpui-fast 0.1.24)

- The key context `Librand && !Input && !PopupMenu` works, because `Not` checks the whole stack. Dialogs
  render outside the main window's element, so these keys don't fire there.
- On Windows, bind `?` and `/` directly, not as Shift combinations. This also covers German layouts.
- Enter in a single-line input propagates, and a `Dialog` turns it into `on_ok`. Return `false` there to
  keep it open.
- Dialogs scroll by themselves and keep the focus when a focused control disappears.
- `Button::dropdown_menu` needs no entity. Its menus scroll and handle the arrow keys, Enter and Escape.
- Menus are not virtualised: check the speed with 500 past rolls (`MAX_HISTORY_BATCHES`).
- `Checkbox` has a label, children, a tooltip and an accessibility label.
- `resolve_tool` falls back to a copy beside the app or on `PATH` when the configured file is missing. The
  status text must say which one is used.
- Library ids can be reused, so identify a pending removal by path as well.
- `roll::roll` returns `Option<Roll { picks, batch }>`. There are 10 presets, from 1 to 48 cards.
- In examples, `AsyncApp::update_window` needs `use gpui_kit::AppContext as _`.

## UI tests (`crates/librand/tests/ui`)

Rewrite the tests that check pages, Sticky/Fixed, Save and Cancel, confirm dialogs, "10 of 40", the bottom
bar and roll details. They are in `rolls.rs`, `dialogs.rs`, `toolbar.rs`, `search.rs`, `menus.rs` and
`library.rs`. Add:

- Enter in the search rolls, also before the debounce has ended
- a roll shows all its cards; a new number applies from the next roll
- the past rolls list, and "Use its search and filters"
- settings apply at once; invalid fields are not stored; questions focus Cancel
- undo; commit after 10 s, at the next roll, at a scan and at closing
- `R`, `/` and `?` work, but not while a text field has the focus
- the bar at 560 px and at full width
- a roll finishes while thumbnails are blocked (needs a blocking maker in `support.rs`)
- old settings and history files still load, and `layout_memory` survives

Unit tests: time and description of a past roll, and the size format.

## Measured before the redesign

`685f461`, release build, hidden window, 21 files, 3x3 cards, one run with both views at the same time:

| View | CPU over 14 s idle | Working set | Private memory |
|---|---|---|---|
| Rolls | 16 ms | 105 MB | 114 MB |
| Feed | 219 ms | 97 MB | 119 MB |

The feed's higher number was not looked into; measure it again first. To measure, copy
[idle.rs](idle.rs) to `crates/librand/examples/`, build it in release mode, start it with a media folder
and `grid` or `feed`, wait 12 s, read the CPU time of the process, wait 14 s and read it again. Do not
commit it there: it switches the lints off.

`crates/librand` and `crates/librand-shell` had 12,759 lines including assets.
