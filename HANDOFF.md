# Handoff: Rust port of lib·rand

Written 2026-12-23. Everything is on the branch `rust-port`, which has no Python left; `main` is still the
Python version. Delete this file when the port is finished.

## Goal

Two efficient native programs, `librand-web` (server, in Docker) and `librand` (desktop, Windows and
Linux). No Python and no scripts in the app or its source; a container start script would be allowed but
is not needed. The container has to be a drop-in upgrade over the Python one, on the same `/config`.

## Where it stands

| Part | State |
|---|---|
| Core, server, Docker image | Done, simplified, checked |
| Web page redesign | Done, checked in headless Edge only |
| Desktop app and its redesign | Done, checked with tests and pictures only, not yet by hand |
| Python version and its tests | Removed; the server's contract tests are Rust tests now |
| Switch from Python to Rust | Happens when `rust-port` is merged into `main` |

Last checks:

- Windows, on `80aa28a`, the code this version of the file was added to: 202 tests passed, 1 skipped (it
  would overwrite the clipboard); fmt, clippy, deny and machete clean.
- Linux, on GitHub: everything passed on `24b1bf5`, the state before the desktop redesign. **The redesign
  had not finished on Linux** when this was written.
- Docker upgrade Python, Rust, Python on `685f461`: settings, library, past rolls, feed and thumbnails
  identical; old logins and player links keep working; image 199 MB instead of 383 MB. The server has only
  changed a little since then, but the root `Dockerfile` (moved) and the shorter `.dockerignore` have **not
  been built yet**. A local build was stopped before it finished.
- The first run on GitHub failed in three Windows tests, because `TEMP` is a short path (`RUNNER~1`) there.
  Fixed in the tests and reproduced locally; the Windows job with the fix was **still running**.

`ci.yml` runs on every push to `rust-port` and publishes `ghcr.io/<owner>/<repo>:rust-beta` when its checks
pass. **A push to `main` publishes `latest`**, so merging is the switch-over.

## Continue on another machine

```sh
git clone https://github.com/ExperTnot/lib-rand.git     # or: git fetch
cd lib-rand && git switch rust-port
```

- **Rust:** install rustup; `rust-toolchain.toml` picks the version. On Windows also the Visual Studio
  Build Tools with C++. Linux packages: see `.github/workflows/ci.yml`.
- **Tools:** `cargo install --locked cargo-nextest cargo-deny cargo-machete` and `ffmpeg` on the `PATH`.

```sh
cargo app                  # desktop app; --profile fast for optimised code
cargo web                  # web app
cargo t                    # tests
cargo lint                 # clippy
cargo fmt --check && cargo deny check && cargo machete
```

`cargo app` opens the real library of that machine. To leave it alone, pass temporary `--data-dir` and
`--cache-dir`. In WSL, build on the Linux file system, not below `/mnt`.

To go on with an AI agent, tell it: "Read HANDOFF.md and go on with the first open point."

## To do, in order

1. Look at the newest `CI` run on GitHub: both `check` jobs and `image`. Failed tests are shown as
   annotations on the page of the run. One test only really runs there, because it needs the right to make
   symbolic links: `windows_links_are_followed_for_files_only`.
2. Upgrade in Docker once more with the new `Dockerfile`: Python image, Rust image, Python image on the
   same `/config`. The script is in the history: `git show 77d0dfd:handoff/upgrade_test.py`. The Python
   image is built from `Dockerfile` of `main`.
3. Known gap in the desktop app: adding or removing a folder **while a scan runs** does not start another
   scan, so the change only shows after the next one. `start_scan` in `crates/librand/src/app/library.rs`
   returns early; the scanner of the core could queue another pass. It was like this before the redesign.
4. By hand, on the desktop: drag a card into a player, double-click to play, Open with, Show in folder,
   Copy > File, the file pickers in the settings, a screen with 150% scaling. On Linux: open the window.
5. By hand, on the NAS: run `rust-beta` on another port with a **copy** of `/config`. Try the page on a
   phone or tablet (VLC and Infuse links, on-screen keyboard), in Firefox and in Safari.
6. Switch over: merge `rust-port` into `main`. The container keeps its image name, `latest`.
7. Later: ffmpeg 7.1 to 9.1 in the image. Server tests on Linux for unreadable folders, names that are not
   Unicode, and a folder added twice through a link.

## Decisions already made

**Both apps**
- The number of cards is chosen (1, 2, 4, 6, 9, 12, 16, ...) and fitted to the window. The rule is
  `fit_grid` in `crates/librand-core/src/layout.rs`; `fitCards` in the page's `app.js` is the same.
- One compact bar: search with the match count, Video/Audio, number of cards or Feed, Roll, back and
  forward, Past rolls, Settings. **No permanent side panel**, it takes too much room.
- Past rolls open on demand over the cards, with the details and "Use its search and filters" inside.
- No pages and no Sticky/Fixed. A roll shows all its cards; a new number applies from the next roll. The
  setting `layout_memory` stays stored and is ignored.
- "Avoid repeats" instead of "Karmic dice". The review of the old design, with the word list, is in the
  history: `git show 80aa28a:handoff/ui-review.md`.
- Settings apply at once. Questions appear in place with Cancel focused. Removing an item asks nothing and
  can be undone for 10 seconds. File sizes in 1024 steps.
- The two apps need not look exactly alike.

**Web:** one click plays, Back closes what is open, F5 and Ctrl+R belong to the browser, `R` rolls, `/`
searches, `?` shows the shortcuts.

**Desktop:** a click selects, double-click or Enter plays. Menus, dragging, Open with, Show in folder and
the player choice stay, and so do F5, Ctrl+R, Ctrl+F, Ctrl+O and F1. New: Ctrl+H opens Past rolls. A
removed item leaves the library after the 10 seconds, or at the next removal, roll, scan or closing.

**Technical**
- UI toolkit: GPUI through `gpui-kit`, with the feature `gpui-fast`. That is a published fork by the makers
  of `gpui-component`. It stops idle and minimised windows from drawing all the time (about 1.6% of a core
  before, 0 to 0.26% now) and costs about 3.6 MB of program size, 12 to 23 MB of memory and 1 ms per scroll
  step. To go back to official GPUI, revert `8d1481b`.
- Build profiles: `release` (thin LTO, one codegen unit) for shipping, `fast` for optimised code that
  rebuilds in seconds, `dev` for everything else. CI switches incremental builds off.
- The Rust and Python versions read and write the same files, in both directions, so going back stays possible.
  Odd-looking details are deliberate: floats written the way Python does, the thumbnail and feed keys
  (SHA-1, BLAKE2), the order of `chown` with `/config` last, SQLite's temporary tables in memory.
- The page of the server is in `crates/librand-server/static`.

## What the cleanup brought

| Lines | Before | Now |
|---|---|---|
| Core, server, desktop, shell | 19,722 | 17,438, with 700 new lines of server tests |
| Web page | 3,051 | 2,448 |

| | Before | Now |
|---|---|---|
| Roll from the whole library | 53 ms | 8 ms |
| Roll with a search | 61 to 65 ms | 15 to 16 ms |
| Rescan | 121 to 143 ms | 73 to 79 ms |
| Server memory after rolls | 74 MB | 61 MB |
| Web: next roll while thumbnails load | 1.6 to 3.3 s | about 7 ms |

## Rules for testing

- Never let tests or measurements use the real data folders (`%APPDATA%\librand`, `%LOCALAPPDATA%\librand`,
  `~/.local/share/librand`). Use temporary ones.
- `crates/librand/examples` draws real pictures and measures without showing a window: `screens`, `bench`.
