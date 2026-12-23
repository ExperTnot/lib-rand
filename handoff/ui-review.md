# lib·rand: UI review, phase 1

Written 2026-12-23 against commit 5e22593 (branch `rust-port`). No code was changed. Line numbers will move, because the Rust code is being simplified now, so every reference also names the function.

`W` = web, files in `librand/web/static`. `D` = desktop, files in `crates/librand/src`.

The screenshots and mock-ups named here are not in the repository. The web part is done; what
was decided is in [HANDOFF.md](../HANDOFF.md).

## 1. Versions

| Part | Version |
|---|---|
| App | 0.2.0 |
| Web | No framework: `index.html` (107 lines), `app.css` (493), `app.js` (2451), served by axum in `librand-web` |
| Desktop toolkit | gpui 0.3.0, through gpui-kit 1.1.0 |
| Component libraries | gpui-component 1.1.0, gpui-base 1.1.0 |
| Windows parts | gpui_platform_windows 0.3.0, gpui_renderer_d3d11 0.3.0 |
| Rust | 1.100 |

`gpui-fast` 0.1.24 is in `Cargo.lock` but is not used by the build. The repository has no CLAUDE.md, AGENTS.md, DESIGN.md or PRODUCT.md. `README.md` still describes the Python app. The tokens are the CSS variables at the top of `app.css` and `Palette` in `theme.rs`.

## 2. What was looked at

**Web, captured** (headless Edge, 21 test files, sizes 1440, 1280, 980, 900, 768, 760, 375, and a phone on its side at 812x375): no folders, no media, no rolls yet, grids of 1, 6, 9, 12 and 30, pages, search with matches, search without matches, feed (loaded, scrolled, no match, error), video player, audio player, card menu, a format marked as unplayable, layout menu, filters, roll details, all settings tabs, folder browser, confirm window, shortcuts, message at the bottom, scanning, server offline, login and wrong password, very long names, light theme.

**Desktop, captured** in dark and light: no roll yet, grid, narrow window, feed, all five menus, layout menu, card menu, five settings pages, player window, roll details, shortcuts, about, confirm. Dark only: keyboard focus, search, no match, smallest window (560x380).

Numbers and names for very large libraries (1.2 million items, 500 rolls) and the scanning state on the web were filled in by script to see the layout. They are not from a real library.

**Not captured or not checked**
- Real Safari, iPhone, Android, VLC or Infuse. Touch was simulated in Edge.
- Screen reader output. Only the roles and names in the code and page were checked.
- Desktop: scanning, no folders, missing files, errors, display scaling, dragging a card out, starting a player, removing an item (read in the code only).
- Linux and macOS, ultra-wide screens, 200 % zoom, and speed with thousands of items.
- The grid of 48. The test library has 21 items.

**Tools:** `impeccable detect` 4.13.20 ran locally on a copy of the web source, offline and not installed globally. It reported two things: 10px text for “Filter” and tight padding around Video/Audio. Its rules for contrast and text size do not run on source files. The other Impeccable commands were not used. The Vercel web interface guidelines were read; one fetch agent was used for that page, because no direct fetch tool was available. No other product was looked at as a reference.

## 3. What GPUI can do here

Paths are in the cargo registry folder of each crate. All were read in the source, not guessed.

| Need | Available | Where |
|---|---|---|
| Roles and labels | Yes | gpui `src/elements/div.rs`: `role` :1356, `aria_label` :1378, `aria_selected` :1440, `aria_expanded` :1446, `aria_toggled` :1452, `position_in_set` :1509. `Button::accessibility_label` in gpui-component `src/button/button.rs` :416. Windows gets them through AccessKit, gpui_platform_windows `src/window.rs` :1113 |
| Spoken announcements | Yes, with a component | `LiveRegion`, gpui-component `src/live_region.rs` |
| Reduced motion | Yes | `reduce_motion` gpui `src/app.rs` :1518; animations follow it, `src/elements/animation.rs` :326, :433. The Windows setting is read once at start by gpui-base `src/reduce_motion.rs`; a change while the app runs is not noticed |
| Moving, scaling, rotating | SVG, icons and paths only | `with_transformation` gpui `src/elements/svg.rs` :69; `Icon` gpui-component `src/icon.rs` :225. Not for `div`, so use opacity and colour |
| Tabular numbers | Yes, not used by the app yet | `font_features` gpui `src/styled.rs` :714 with `tnum`; pattern in gpui-component `src/time/time_field.rs` :19 (private there, copy the line) |
| Tooltips on hover | Yes | gpui `src/elements/div.rs` :721; `Button::tooltip` and `tooltip_with_action` (shows the shortcut) gpui-component `src/button/button.rs` :428, :451 |
| Tooltips on keyboard focus | **Not found** | gpui-component `src/tooltip.rs` :114 uses hover only. The text does reach screen readers as name or description (`button.rs` :831). Nothing important may live only in a tooltip |
| Visible keyboard focus | Yes, partly switched off | `focus_visible` gpui `src/elements/div.rs` :1341; `Theme.focus_ring` gpui-component `src/theme/mod.rs` :214. The app sets it to false (`apply_mode`, `theme.rs` :169) |
| Menus and title bar | Yes | `AppMenuBar` gpui-component `src/menu/app_menu_bar.rs`, `TitleBar` `src/title_bar.rs`, `NativeMenu` `src/native_menu`. On Windows `App::set_menus` only stores the menus |
| Ready parts for a redesign | Yes | gpui-component `setting/`, `sidebar`, `resizable`, `switch.rs`, `empty.rs`, `skeleton.rs`, `notification.rs` |

## 4. Words

| Concept | Words in use today | Proposal |
|---|---|---|
| Pick random items | Roll (button), Randomize (web name for screen readers, desktop menu, desktop shortcuts), “Roll the dice” | **Roll** |
| New order in the feed | Shuffle, Shuffle feed, Randomize (in the feed: shuffle) | **Shuffle** |
| How likely repeats are | Karmic dice, Dice (web tab), Randomness (desktop page, web details), Strategy (desktop details), karma, pool window, time-based cooldown, weight, half-life, chance | **Avoid repeats**, with “by number of recent items” and “by time” |
| How many recent items count | Window size, “Remember the last”, pool window | **Recent items to avoid** |
| How many cards | Layout, Per page, layout number | **Cards** |
| Where items come from | Library, pool, index, “items indexed” | **Library** |
| Read the folders again | Rescan, scan, index, re-index, “Library updated” | **Rescan** |
| One video or audio file | Item, media, pick, card, file, roll | **Item**; “card” only for how many are shown |
| What may be rolled | Filters, types, media types, kinds | **Filters**, with Video and Audio |
| Old rolls | Roll history, “4 / 4”, “Roll 1 of 1” | **Past rolls** |
| Settings pages | Look and Appearance; Play and Players; Dice and Randomness | **Appearance**, **Players**, **Avoid repeats** |
| Rescan at start | “Rescan on start” (web), “Scan when lib·rand starts” (desktop) | **Rescan when lib·rand starts** |
| Layout changes | “Layout changes” (web) and “Layout per roll” (desktop), both Sticky and Fixed | Removed in options A, B and C |
| Reset filters | Clear filters, Clear all, Clear search and filters | **Clear filters** |
| Play | Play here (web), Play (desktop) | **Play** |
| Match case value | Off and On (web), No and Yes (desktop) | Show it only when it is on |

## 5. Findings

High = blocks a task, breaks something or can lose work. Medium = slows down or misleads. Low = polish. “Measured” and “tested” were done in the running app; “code” was only read.

| # | Where | Problem and evidence | Effect for the user | Fix | Severity |
|---|---|---|---|---|---|
| 1 | W+D, search | Typing does not change the cards, and Enter only leaves the field (tested on the web). With “track” the count says 3 of 21 and the grid still shows “Sample clip” cards. `onKey` app.js:2233. `web/1440-search-track.png`, `desktop-extra/rs-dark-x-search-track.png` | Search looks broken until Roll is pressed | Enter rolls with the current search. Next to Roll: “3 items match” | High |
| 2 | W+D, search in a narrow window | The match count is hidden between 760 and 979px (web, `.count` app.css:147) and below 980px (desktop, `top_bar` toolbar.rs:82). `web/900-search-no-count.png` | No reaction to a search at all | Always show the count while a search or filter is active | High |
| 3 | W, server not reachable | One failed request ends the regular refresh: `refreshState` app.js:1089 returns without `schedulePoll` (tested). Settings then fails with a TypeError in `drawSettings` app.js:1291 (tested), and all controls stay active. `web/1440-offline-settings.png` | Scan progress freezes; Settings does nothing | Keep asking with growing pauses, disable what needs the server, show the error next to Retry | High |
| 4 | W, Back button | Back with the player or a window open leaves the page (tested). Search, roll, view and settings tab are not in the address. `openPlayer` app.js:1014, `sheet` :228, `setView` :1648 | On a phone the Back gesture closes the app instead of the video | Back closes the top layer first; keep state in the address | High |
| 5 | W, other browsers | .webm, .ogg, .opus and .mkv are blocked on every device with “Safari can't play .webm files”, also in Edge, which reports it can probably play them. `BROWSER_TYPES` librand-server item.rs:13, `cardMenu` app.js:963. `web/1440-unplayable-on-pc.png` | Playable files do not play, and the reason is wrong | Ask the browser (`canPlayType`), then decide. Text: “This browser can't play .webm files” | High |
| 6 | W, PC | VLC and Infuse buttons use iPhone links on every device (`vlcUrl`, `infuseUrl` app.js:864) | Buttons that most likely do nothing on a PC (not tried) | Show them only on iPhone and iPad; keep Copy link and Download elsewhere | Medium |
| 7 | D, card menu | “Remove from library” acts at once, without question or undo (code, `remove_from_library` app/cards.rs:261). The web asks | A slip removes the item until the next rescan | Undo in the message for 10 seconds, same on the web | High |
| 8 | W, confirm windows | Focus starts on the red button (tested, `confirmBox` app.js:256). `web/1440-confirm-over-settings.png` | Enter removes a folder | Focus Cancel, as the desktop does | High |
| 9 | W, keyboard | F5 rescans, Ctrl+R rolls, Ctrl+F, Ctrl+O and F1 are taken too. `onKey` app.js:2201 | The page cannot be reloaded by keyboard | R to roll and / to search; give the browser keys back. Desktop keeps its keys | Medium |
| 10 | W+D, windows on windows | Settings opens a confirm window, folder browser and shortcuts on top (web); a player window and confirm on top (desktop). `web/1440-folder-browser-over-settings.png`, `desktop/rs-dark-player.png` | Escape closes only one, and the place is lost | Open inside the settings page with Back; confirm in the row itself | Medium |
| 11 | W+D, settings | Web applies at once; desktop needs Save, but “Rescan now” and “Clear thumbnail cache” act at once there too (`footer` dialogs/settings.rs:404). Escape drops changes without a word | Unclear what is saved | Apply at once in both | Medium |
| 12 | D, no match | Roll stays active with 0 of 21; the reason appears for 5 seconds over the cards. `can_roll` app/rolls.rs:72. `desktop-extra/rs-dark-x-no-match-roll.png` | A dead end that explains itself too late | Same as the web: Roll disabled, and “0 items match” with Clear filters beside it | Medium |
| 13 | D, errors | A failed roll or count is only written to the log (code, `roll` app/rolls.rs:78, app/search.rs:59) | Roll seems to do nothing | Say what failed next to Roll, with Try again | Medium |
| 14 | W, touch | Under 44px (measured): search 30px high, Clear, Done, Add folder, Rescan and lists 32px, settings tabs 37px, switches 40x24, Roll on a tablet 41x32. app.css:89-94 | Missed taps | One rule for touch: at least 44px high | Medium |
| 15 | W, PC | One click only selects a card and the pointer shows a hand; playing needs a double click (tested, `bindDom` app.js:2322) | A card looks like a link and does not react like one | Web: one click plays. Desktop keeps double click | Medium |
| 16 | W+D, pages | Pages appear only when the number of cards is lowered after a roll. Then there are two pairs of arrows and two “x / y”. `pageCount` app.js:474, `page_navigation` toolbar.rs:365. `web/1440-pages.png`, `web/900-search-no-count.png` | Two counters that look the same | A roll always shows all its cards; the number applies to the next roll | Medium |
| 17 | W+D, Video and Audio | On and off differ mostly by a faint background (measured 1.24:1 dark, 1.08:1 light). Turning both off gives a message that vanishes. `setKind` app.js:359, `kind_filters` toolbar.rs:236 | Hard to see what is filtered | Check boxes. The last active one cannot be turned off, and says why | Medium |
| 18 | D, keyboard | The first Tab in Settings shows no focus at all; elsewhere it is a 1px line (seen). The folder list has no arrow keys, the player list no focus (code, `folder_list` library.rs:75, `player_list` players.rs:53). `desktop-extra/rs-dark-x-settings-focus-1.png` | Lost position; players cannot be edited by keyboard | One clear focus ring everywhere; arrow keys in lists | Medium |
| 19 | W, structure for screen readers | The main page has no heading and no skip link; each card is a list option with a button inside (`cardHTML` app.js:539). Password has only a placeholder (index.html:96) | Harder to move around | A heading, grid roles, a visible Password label | Medium |
| 20 | W, motion | Cards appear one after another on every roll (up to 0.28s delay with 21 cards, measured) and the dice spins for 0.5s. app.css:169, :199-203 | Waiting on the most repeated action | Swap the cards at once; keep only the press feedback | Medium |
| 21 | W+D, file sizes | The web counts in 1024, the desktop in 1000. The same file: 93.4 KB and 95.6 KB. `fmtSize` app.js:67, `file_size` format.rs:30 | Two sizes for one file | One rule | Low |
| 22 | W, scanning | The scan line makes the bar jump from 49 to 71px (measured) with a moving gradient. app.css:171. `web/1440-scanning.png` | Cards move while you aim | Show it in place of the item count | Low |
| 23 | W+D, contrast | Small grey text on the light page 4.33:1; switched-off switches 1.58:1 and 1.61:1 (measured, web) | Hard to read or see | Slightly darker grey; a border on the switch | Medium |
| 24 | W, text size and capitals | 10px “Filter”, 10.5px badge, capital section titles (app.css:221, :407) | Hard to read | 12px minimum, normal case | Low |
| 25 | W+D, settings text | “Theme” under “THEME”; counts repeated in About; ffmpeg, container, “~0% chance, ramping back”. `drawSettings` app.js:1291, `randomness_page` randomness.rs:81. `web/1440-settings-random.png` | Much to read, little to decide | Delete, or say it in plain words | Medium |
| 26 | D, small windows | Menu, bar and roll arrows take about 117 of 380px; Roll and layout lose their text. `desktop-extra/rs-dark-x-min.png` | Little room for cards; the main button has no word | Menus in the title bar; keep the word Roll | Low |
| 27 | D, light theme | Cards without a picture stay almost black; card colours are fixed in card.rs (`placeholder` :216, `badge` :315). `desktop/rs-light-grid.png` | Looks unfinished while pictures load | Take them from the palette | Low |
| 28 | D, card tooltip | Every card shows title, path and “Double-click to play · drag into a player” on hover (`render` card.rs:114) | Covers the next card, repeats the title | Only the full title, when it is cut off | Low |
| 29 | W+D, separators | `·` between folder, type and size (`itemSub` app.js:103) | Against your text rules | Two lines, or a comma | Low |

## 6. What works and should stay

- Cards fit the window without scrolling at every size tested (1 to 30 on a PC, 6, 9 and 12 on a phone). No sideways scrolling anywhere.
- Fast start: the theme is set before the first paint, and space for pictures is reserved.
- Web: windows keep the focus inside and give it back; one Tab stop for all cards with arrow keys inside; reduced motion is respected; numbers do not jump; phone safe areas; feed returns to its old place.
- Desktop: roles and names on the controls, shortcuts shown in the menus, Cancel focused in confirm windows, work off the main thread, window size remembered, theme follows Windows.
- One clear main button, Roll, in both.
- Empty screens each have one action.

## 7. Small fixes, in order of impact

These fit every option and can be done first.

1. Enter in the search rolls, and the match count is always visible (1, 2, 12)
2. Web recovers from a lost connection (3)
3. Back closes the player or window first (4, first half)
4. Play what this browser can play; iPhone links only on iPhone and iPad (5, 6)
5. Undo for “Remove from library”; Cancel focused on the web (7, 8)
6. Errors on the desktop shown next to Roll (13)
7. Reload keys given back to the browser; one click plays on the web (9, 15)
8. Touch size, contrast and visible focus (14, 17, 18, 23)
9. One set of words and shorter settings text (section 4, 24, 25, 29)
10. No card animation, no jumping bar, same file sizes (20, 21, 22)
11. Page structure for screen readers; light card colours; shorter tooltip (19, 27, 28)

Windows on windows, Save or no Save, pages and state in the address (4, 10, 11, 16, 26) belong to the redesign.

## 8. Three options

| | A: grid with a side panel | B: one continuous wall | C: one at a time |
|---|---|---|---|
| Idea | Grid stays; search, filters, Roll and past rolls in one panel | The feed is the only screen | A roll opens large on its first item |
| Today's grid that fits the window | Kept | Given up | Becomes a list |
| Avoiding repeats | Works as today | Stops working: the feed never uses it (librand-core roll.rs:234) | Works as today |
| Past rolls | A readable list | Gone | Kept behind the list |
| Pages, Sticky and Fixed | Gone | Gone | Gone |
| Server | One new read-only call that lists past rolls | No change | No change expected |
| Settings keys left without effect | `layout_memory` | `layout_memory`, `grid_rows`, `grid_cols`, `karma_mode` and related | `layout_memory` |
| Work | Medium | Medium | Large; desktop needs its own player to be worth it |
| Risk | Low | High for the main use | Medium to high |

**Recommendation: A.** It solves the biggest problem (search, filters and Roll do not look connected), keeps the grid chosen today, and gives both apps the same structure. The feed stays as the second tab. From C, “Next” in the web player already exists and stays.

Settings in all three: one page, applied at once, nothing opening on top.

Details to settle when building A: past rolls are stored by position and at most 500 are kept, so a roll's number in the address can shift once old ones drop out. Reload and Back are fine; long-lived links are not. The panel needs to collapse in narrow windows. A custom title bar on Windows must be checked for snapping and scaling before the menus move into it.

## 9. Decisions needed

1. Which option: A, B or C?
2. May pages and Sticky/Fixed go away? The key `layout_memory` would stay stored but do nothing.
3. May the web server get one new read-only call for the list of past rolls (option A)?
4. Is “Avoid repeats” fine in place of “Karmic dice”, or is that name to stay?
5. May the web give F5 and Ctrl+R back to the browser, and play on one click?
6. May the desktop settings drop Save and Cancel and apply at once?
7. File sizes in 1000 or 1024 steps? Windows Explorer uses 1024.
