# lib·rand

Random media roulette for your own library. Point it at your folders, press **Roll**, and get a
screen full of videos and music picked at random, with a preference for what you have not seen lately.

It comes as a **web app** for a NAS or home server (Docker) and as a **desktop app** for Windows and
Linux. Both are written in Rust and keep their own library.

## What it does

- **Roll:** pick 1 to 48 cards. They always fill the window with the biggest cards that fit.
- **Search:** words must all match, `|` means or: `summer 2023 | winter`. Enter rolls. Match case and
  Video/Audio narrow it down further.
- **Avoid repeats:** items you rolled lately are less likely, by the number of recent items or by time.
  No item appears twice in one roll.
- **Past rolls:** the last 500 rolls are kept, with their search and filters.
- **Feed:** an endless shuffle of everything that matches. It remembers your place for two hours and
  does not count as rolling.
- **Thumbnails:** made with ffmpeg in the background and kept on disk; covers for music.
- **Length:** on every card. Videos need ffmpeg for it. The card menu also has the date of the file.

Your media files are never changed. "Remove from library" only forgets the entry until the next rescan.

## Web app

Take [compose.yaml](compose.yaml), set the two folders and a password, and start it, for example with
Dockge on TrueNAS. Then open `http://<server>:8765` and add folders under **Settings**.

| Variable | Meaning | In the image |
|---|---|---|
| `LIBRAND_PASSWORD` | Password; empty: no login | empty |
| `PUID`, `PGID` | User and group the server runs as | 568 |
| `TZ` | Time zone of the past rolls | UTC |
| `LIBRAND_LOG_LEVEL` | `DEBUG`, `INFO`, `WARNING` or `ERROR` | `INFO` |
| `LIBRAND_HOST`, `LIBRAND_PORT` | Address to listen on | `0.0.0.0`, `8765` |
| `LIBRAND_MEDIA_ROOT`, `LIBRAND_CONFIG` | The two folders | `/media`, `/config` |

- `/config` holds the settings, library, past rolls, thumbnails and the key for logins. It belongs to
  `PUID:PGID`; the server gives it to them at the start and then drops its root rights.
- `/media` can be read-only. That user has to be able to read it; access through other groups does not
  count.
- A folder that is missing or unreadable during a scan removes nothing from the library.
- The login is meant for a home network. It lasts 30 days, and a new password ends every session and every
  link. Links for players such as VLC and Infuse work without the password for 24 hours.
- What the browser cannot play can be downloaded, or opened in VLC or Infuse on an iPhone or iPad.

It takes over the `/config` folder of the older Python version as it is.

## Desktop app

```sh
cargo build --release -p librand     # target/release/librand
```

Double-click a card or press Enter to play it, in the default player or the one chosen in the settings.
Cards can be dragged into any player window. The card menu has *Open with*, *Show in folder* and *Copy*.

Install [ffmpeg](https://ffmpeg.org) for thumbnails, or choose it in the settings. Without it Windows uses
the thumbnails of Explorer.

| | Windows | Linux |
|---|---|---|
| Settings, library, past rolls, logs | `%APPDATA%\librand\lib-rand` | `~/.local/share/librand/lib-rand` |
| Thumbnails | `%LOCALAPPDATA%\librand\lib-rand\cache` | `~/.cache/librand/lib-rand` |

F1 in the desktop app and `?` in both show the keyboard shortcuts.

## Development

rustup installs the right toolchain by itself. Windows needs the Visual Studio Build Tools with C++; the
packages for Linux are in [ci.yml](.github/workflows/ci.yml).

```sh
cargo app                  # desktop app; --profile fast for optimised code
cargo web --media FOLDER --config FOLDER
cargo t                    # tests, needs cargo-nextest
cargo lint                 # clippy
docker build .             # the image
```

| Crate | |
|---|---|
| `librand-core` | Library, scans, rolls, feed, thumbnails, settings |
| `librand-server` | The web app `librand-web`; the page is in `static/` |
| `librand` | The desktop app, with GPUI |
| `librand-shell` | What differs between Windows and Linux: players, dragging, clipboard |

The data files keep the format of the older Python version. Odd-looking details such as the way floats are
written and the hashes of thumbnail names come from there; `librand-core/tests/golden` checks them.
