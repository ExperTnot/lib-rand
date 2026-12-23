# Handoff: Rust port of lib·rand

Written 2026-12-23. Everything is on the branch `rust-port`; `main` is still the Python version. Delete
this file and `handoff/` when the port is finished.

## Goal

Two efficient native programs, `librand-web` (server, in Docker) and `librand` (desktop, Windows and
Linux). No Python and no scripts in the app or its source; a container start script would be allowed but
is not needed. The container has to be a drop-in upgrade over the Python one, on the same `/config`.

## Where it stands

| Part | State |
|---|---|
| Core, server, Docker image | Done, simplified, checked |
| Web page redesign | Done, checked in headless Edge only |
| Desktop app | Works, code simplified, **still has the old design** |
| Desktop redesign | **Next step.** Approved and planned, no code yet |
| Switch from Python to Rust | Not started |

Last checks of `685f461`, the code this file was added to:

- Windows: 182 tests passed, 1 skipped (it would overwrite the clipboard); fmt, clippy, deny and machete
  clean.
- Linux in a container, desktop app included: 165 tests passed, clippy clean. Not tried in a real window.
- Contract tests against the Rust server, with handover to the Python server and back: all pass.
- Docker upgrade old, new, old: settings, library, past rolls, feed and thumbnails identical; old logins
  and player links keep working; image 199 MB instead of 383 MB.
- The GitHub workflow `rust.yml` had never run before this push. It runs on every push to `rust-port` and
  publishes `ghcr.io/<owner>/<repo>:rust-beta` when its checks pass. `latest` stays the Python version.

## Continue on another machine

```sh
git clone https://github.com/ExperTnot/lib-rand.git     # or: git fetch
cd lib-rand && git switch rust-port
```

- **Rust:** install rustup; `rust-toolchain.toml` picks the version. On Windows also the Visual Studio
  Build Tools with C++. Linux packages: see `.github/workflows/rust.yml`.
- **Tools:** `cargo install --locked cargo-nextest cargo-deny cargo-machete` and `ffmpeg` on the `PATH`.
- **Contract tests:** `uv sync --extra web --group dev`, then see `tests/contract/README.md`.

```sh
cargo app                  # desktop app; --profile fast for optimised code
cargo web                  # web app
cargo t                    # tests
cargo lint                 # clippy
cargo fmt --check && cargo deny check && cargo machete
```

`cargo app` opens the real library of that machine. To leave it alone, pass temporary `--data-dir` and
`--cache-dir`. In WSL, build on the Linux file system, not below `/mnt`.

To go on with an AI agent, tell it: "Read HANDOFF.md and handoff/desktop-redesign.md, then do the desktop
redesign."

## To do, in order

1. Look at the first run of the `Rust` workflow on GitHub and fix what fails there.
2. **Desktop redesign:** [handoff/desktop-redesign.md](handoff/desktop-redesign.md).
3. Final check of everything on Windows and Linux. Run the upgrade test again if the server or the core
   changed: [handoff/upgrade_test.py](handoff/upgrade_test.py).
4. By hand, on the desktop: drag a card into a player, double-click to play, Open with, Show in folder,
   Copy > File.
5. By hand, on the NAS: run `rust-beta` on another port with a **copy** of `/config`. Try the page on a
   phone or tablet (VLC and Infuse links, on-screen keyboard), in Firefox and in Safari.
6. Switch over: `latest` becomes the Rust image; remove `librand/`, `run_windows.bat`, `run_linux.sh`,
   `Dockerfile`, the Python packaging and workflow, `make_golden.py` and the Python tests; decide what
   happens to `tests/contract`, which is Python but tests the Rust server. Rewrite the README, which still
   describes the old web page and app.
7. Later: ffmpeg 7.1 to 9.1 in the image.

## Decisions already made

**Both apps**
- The number of cards is chosen (1, 2, 4, 6, 9, 12, 16, ...) and fitted to the window. The rule is
  `fit_grid` in `crates/librand-core/src/layout.rs`; `fitCards` in the page's `app.js` is the same.
- One compact bar: search with the match count, Video/Audio, number of cards or Feed, Roll, back and
  forward, Past rolls, Settings. **No permanent side panel**, it takes too much room.
- Past rolls open on demand over the cards, with the details and "Use its search and filters" inside.
- No pages and no Sticky/Fixed. A roll shows all its cards; a new number applies from the next roll. The
  setting `layout_memory` stays stored and is ignored.
- "Avoid repeats" instead of "Karmic dice"; the word list is in [handoff/ui-review.md](handoff/ui-review.md).
- Settings apply at once. Questions appear in place with Cancel focused. Removing an item asks nothing and
  can be undone for 10 seconds. File sizes in 1024 steps.
- The two apps need not look exactly alike.

**Web:** one click plays, Back closes what is open, F5 and Ctrl+R belong to the browser, `R` rolls, `/`
searches, `?` shows the shortcuts.

**Desktop:** a click selects, double-click or Enter plays. Menus, dragging, Open with, Show in folder and
the player choice stay, and so do F5, Ctrl+R, Ctrl+F, Ctrl+O and F1.

**Technical**
- UI toolkit: GPUI through `gpui-kit`, with the feature `gpui-fast`. That is a published fork by the makers
  of `gpui-component`. It stops idle and minimised windows from drawing all the time (about 1.6% of a core
  before, 0 to 0.26% now) and costs about 3.6 MB of program size, 12 to 23 MB of memory and 1 ms per scroll
  step. To go back to official GPUI, revert `8d1481b`.
- Build profiles: `release` (thin LTO, one codegen unit) for shipping, `fast` for optimised code that
  rebuilds in seconds, `dev` for everything else. CI switches incremental builds off.
- The Rust and Python versions read and write the same files, in both directions, until the switch-over.
  Odd-looking details are deliberate: floats written the way Python does, the thumbnail and feed keys
  (SHA-1, BLAKE2), the order of `chown` with `/config` last, SQLite's temporary tables in memory.
- The page of the Rust server is in `crates/librand-server/static`. `librand/web/static` belongs to the
  Python version and stays unchanged.

## What the cleanup brought

| Lines | Before | Now |
|---|---|---|
| Core, server, desktop, shell | 19,722 | 18,206 |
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
- Thumbnail tests of `tests/contract` can time out while big builds run beside them.

## Files in `handoff/`

- [desktop-redesign.md](handoff/desktop-redesign.md): the plan, pitfalls of the toolkit, tests to change
- [ui-review.md](handoff/ui-review.md): the review of both apps before the redesign, and the word list
- [upgrade_test.py](handoff/upgrade_test.py): the Docker test old, new, old
- [idle.rs](handoff/idle.rs): measures an idle window
