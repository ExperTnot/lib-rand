# lib·rand

Random media roulette for your local library. Point it at your folders, hit
**Randomize**, and get a grid of thumbnails picked by a "karmic dice" sampler
that deprioritizes anything you have seen recently. Cross-platform
(Windows primary, Linux supported), built with Python + PySide6 (Qt 6).

## Features

- **Library indexing** — add any number of folders; they are scanned
  recursively for playable audio/video files into a local SQLite index.
  Scans are incremental (only new/changed files are re-processed), run in a
  background thread, and stale entries are removed automatically.
  Optional: rescan on startup and periodic auto-rescan.
- **Filtering** — live search with operators (space = AND, `|` = OR,
  e.g. `summer 2023 | winter`), a *Match case* toggle (Aa) and Video/Audio
  filter chips. A counter shows how many items match; the ✕ button (or Esc)
  clears everything. The randomizer only rolls from media that matches.
- **Dynamic thumbnail grid** — layouts of 1, 2, 4, 6, 9, 12, 16, 20, 30, 48
  items per page, picked from the layout button or **View ▸ Layout**. The
  rows and columns follow the window: the app uses whichever arrangement gives
  the biggest cards, and lets them stretch between 4:3 and 2:1 to fill the
  space. Very small windows scroll. Titles and folders sit on the thumbnail;
  file type and size appear on hover (configurable in Settings ▸ Appearance)
  and the ⋯ button opens the card menu. Keyboard: arrows move the selection, Enter plays,
  Ctrl+C copies the path, the menu key opens the card menu.
- **Feed** — **Layout ▸ Feed** shows an endless shuffle of everything that
  matches the search and filters, in columns that follow the window width.
  Thumbnails keep their own shape (nothing is cropped). When every match has
  been shown it reshuffles and keeps going. The feed and your place in it are
  remembered across restarts until you shuffle (Ctrl+R), change the filters or
  leave it alone for 2 hours. It never touches roll history or karma. Cards
  far behind you are let go, so long sessions stay fast.
- **Karmic dice** — two strategies, switchable anytime in Settings:
  - *Pool window* (default): the last N picks (N as count or % of library)
    are pushed out — the most recent at ~0% chance, ramping linearly back to
    ~100% at the window edge; anything older is fully back in the pool.
  - *Time-based cooldown*: weight recovers over time around a configurable
    half-life.
  No item repeats within a single roll either way. Reset the memory with
  **Library ▸ Reset karmic dice**.
- **Roll history** — every roll is kept and shown; step through previous
  rolls with ‹ › in the toolbar (Alt+←/→; in a narrow window they move to a
  bar at the bottom). Each roll remembers its exact
  media set and grid layout. When a roll has more items than the layout
  shows, a page switcher appears (PgUp/PgDn). The ⓘ button (Ctrl+I) shows how
  the roll was generated (search, filters, strategy, layout, time) and can
  re-apply its search and filters. Settings ▸ Appearance chooses whether
  changing the layout also updates the roll you are viewing (*Sticky*) or
  only affects new rolls (*Fixed*). History survives restarts.
- **Thumbnails that work** — prefers `ffmpeg`/`ffprobe` if available (fast,
  seeks ~12% into the video); falls back to Qt's native decoder; audio shows
  embedded cover art (via mutagen) or a generated placeholder. Everything is
  cached on disk keyed by file identity, plus an in-memory LRU. If ffmpeg is
  missing, a warning button appears in the toolbar; Settings ▸
  Thumbnails shows which tools are in use and can clear the cache.
- **Open in your player** — double-click (or Enter) plays with the system
  default or a player you choose in Settings ▸ Players; drag a card straight
  into any open player window (on Windows the drag carries the same data as
  Explorer, so players such as MPC-HC open it correctly); right-click offers
  Play, *Open with…*, Show in folder, Copy (path / file name / file) and
  Remove from library. Auto-detected players: VLC, mpv, MPC-HC, MPC-BE,
  PotPlayer, SMPlayer, mpv.net (Windows) and VLC, mpv, Celluloid, SMPlayer,
  Haruna, Totem, MPlayer (Linux). Custom players can be added in Settings.
- **Themes** — System (follows Windows/desktop dark mode), Dark or Light, from
  **View ▸ Theme** or Settings ▸ Appearance.

> Note on the Windows Explorer context menu: showing the real shell context
> menu from inside a Qt window requires fragile COM interop, so lib·rand ships
> its own menu covering the common actions instead.

## Web app (Docker / TrueNAS / phone)

The same library, search, filters, karmic dice and roll history also run as a
small web app, so you can roll from a phone or tablet. It runs in a container
on the NAS and you open it in Safari (or any browser).

### Run it with Dockge (TrueNAS)

Paste this stack into Dockge (or use `docker/compose.yaml`) and set the two
folders:

```yaml
services:
  librand:
    image: ghcr.io/<github-user>/lib-rand:latest
    container_name: librand
    environment:
      - PUID=568                     # TrueNAS "apps" user; needs read access to the media
      - PGID=568
      - TZ=Europe/Berlin
      - LIBRAND_PASSWORD=change-me   # leave empty to disable the login
    volumes:
      - /mnt/apps_nvme/librand:/config            # settings, index, history, thumbnails
      - /mnt/tank/shared_files:/media:ro          # SMB root, read-only
    ports:
      - 8765:8765
    restart: unless-stopped
```

Then open `http://<nas-ip>:8765`, go to **Settings ▸ Library ▸ Add folder…**
and pick folders inside `/media`. Every folder you add joins one pool.

- `/config` holds `settings.json`, `library.db`, `history.json`, the
  thumbnail cache and `secret.key` (signs logins and player links).
- `/media` is mounted read-only; the app never changes your files.
  "Remove from library" only removes the index entry.
- The container starts as root only to `chown` `/config` to `PUID:PGID`,
  then drops to that user. If folders show "Cannot read folder", give that
  user read access to the dataset (or set `PUID`/`PGID` to your SMB user).
  Only `PUID`/`PGID` are used: access granted through other groups is not
  kept.
- The login is meant for a home network: a session lasts 30 days and
  "Log out" only clears it on that device. Change `LIBRAND_PASSWORD` to end
  every session and every shared player link at once.
- If a media folder is missing or unreadable during a scan (e.g. the dataset
  is not mounted yet), nothing is removed from the index, so karma and
  history survive.
- The image is built by GitHub Actions on every push to `main` and published
  to `ghcr.io/<owner>/lib-rand`. Make the package public (GitHub ▸ Packages ▸
  lib-rand ▸ Package settings) or log in to ghcr.io on the NAS. To update,
  hit **Update** in Dockge.

### What works in the browser

Everything from the desktop app except the parts that need a local desktop:
search with `space` = AND / `|` = OR, match case, Video/Audio chips, match
counter, all grid layouts, both karmic dice strategies, roll history with
pages and roll details (incl. re-applying a roll's search), folder management,
rescans (manual, on start, automatic), reset karma, clear history, themes and
the keyboard shortcuts.

Playing: tap a card to play it in the browser (MP4, MOV, M4V, MP3, M4A, AAC,
WAV, FLAC — with seeking). Formats Safari can't decode (MKV, AVI, WMV, …) open
in **VLC** or **Infuse** on the phone through the card menu (⋯ or long-press),
which also has copy link/path/name, download and remove. Settings ▸ Playback
picks what a tap does. Player links carry a signed token valid for 24 hours,
so VLC/Infuse don't need the password.

**Feed** (Layout ▸ Feed): an endless shuffle of everything matching the
current search and filters, in columns (1 on a phone held upright, 2 sideways,
more on wider screens). Thumbnails keep their own shape, so nothing is cropped.
When every match has been shown it reshuffles and keeps going. The feed and
your place in it survive a reload until you shuffle (dice), change the filters
or leave it idle for 2 hours. It never touches roll history or karma. Cards
far above you are let go as you scroll, so the page stays light however long
you keep going. The server sends each thumbnail's shape with the cards and makes
the next ones in advance, so scrolling never waits for images; where a thumbnail
isn't made yet the card shows a placeholder that fills in. Settings ▸ Look ▸
*Prepare all thumbnails* (off by default) makes every missing thumbnail in the
background while the server is otherwise idle — handy after a big import, but
it can take hours on a large library and uses disk space.

Not available in the browser: drag to a player window, custom player
programs, "Show in folder". The phone keeps its own index and roll history,
separate from the desktop app's.

Tip: in Safari use **Share ▸ Add to Home Screen** for a full-screen app icon.

### Run the web app locally (development)

```bat
uv run --extra web python -m librand.web --media Z:\ --config .\webdata --port 8765
```

Environment variables: `LIBRAND_MEDIA_ROOT`, `LIBRAND_CONFIG`, `LIBRAND_PORT`,
`LIBRAND_HOST`, `LIBRAND_PASSWORD`, `LIBRAND_LOG_LEVEL` (default `INFO`).
Tests: `uv run pytest`.

## Install & run

Requires Python 3.10+. With [uv](https://docs.astral.sh/uv/) installed,
`uv run python -m librand` sets everything up and starts the app on any platform.

### Windows

Double-click `run_windows.bat` — it creates a `.venv`, installs dependencies,
and launches the app (console-free).

Or manually:

```bat
python -m venv .venv
.venv\Scripts\pip install .
.venv\Scripts\python -m librand
```

### Linux

```bash
./run_linux.sh
# or
python3 -m venv .venv && .venv/bin/pip install .
.venv/bin/python -m librand
```

On Debian/Ubuntu you may need `python3-venv` installed.

### Recommended extra

Install **ffmpeg** for the best/fastest video thumbnails:

- Windows: `winget install Gyan.FFmpeg` (or download a build and drop
  `ffmpeg.exe`/`ffprobe.exe` next to the `librand` package, or set the paths
  in Settings ▸ Thumbnails)
- Linux: `sudo apt install ffmpeg`

Without ffmpeg the app uses Qt's built-in decoder (slower but automatic).

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+R | Randomize |
| Alt+← / Alt+→ | Previous / next roll |
| PgUp / PgDn | Previous / next page of a roll |
| Ctrl+I | Roll details |
| Ctrl+F | Focus search |
| Esc | Clear search, then filters, then selection |
| Arrow keys, Home, End | Move the card selection |
| Enter | Play the selected card |
| Ctrl+C | Copy the selected card's path |
| Menu key / Shift+F10 | Card context menu |
| Ctrl+O | Add folder |
| F5 | Rescan library |
| Ctrl+, | Settings |
| F1 | Keyboard shortcuts |
| Ctrl+Q | Quit |

## Where is my data?

All under the standard user-config directories (also reachable via
**File ▸ Open data folder**):

- Windows: `%APPDATA%\librand\lib-rand\` (settings.json, library.db,
  history.json), thumbnails under `%LOCALAPPDATA%\librand\lib-rand\cache`
- Linux: `~/.local/share/librand/lib-rand/`, thumbnails under `~/.cache/librand/lib-rand/`

Delete `library.db` + thumbs cache to force a full rebuild; delete
`history.json` to clear the roll history (or use **Roll ▸ Clear roll history**).

### Logs

A detailed log of UI events and internals is written to `logs/librand.log` inside
the data folder (open it with **File ▸ Open log folder**). It rotates at 10 MB and
keeps 5 old files (`librand.log.1` … `.5`). The default level is `DEBUG`; set the
environment variable `LIBRAND_LOG_LEVEL` (e.g. `INFO`, `WARNING`) to reduce it.

## Packaging a standalone .exe (optional)

```bat
pip install pyinstaller
pyinstaller --noconsole --name librand --collect-submodules PySide6 -p . librand/__main__.py
```

Drop `ffmpeg.exe`/`ffprobe.exe` next to the produced exe for bundled
thumbnails.

## Rust version (beta)

`crates/` holds the port that will replace the Python code: `librand` (desktop,
GPUI) and `librand-web` (server). Both use the same data files as the Python
version, and you can go back at any time. ffmpeg on the `PATH` makes the
thumbnails; without it Windows falls back to the thumbnails of Explorer.

```sh
cargo app                  # desktop app; --profile fast for optimised code
cargo web                  # web app
cargo t                    # tests (needs cargo-nextest)
cargo lint                 # clippy
cargo build --release      # both programs, as shipped
```

`docker/rust.Dockerfile` builds the container. The `target` folder grows with
use; `cargo clean` empties it.

## Design notes

- Indexing: single background `QThread`, chunked upserts, WAL-mode SQLite,
  stale-entry reconciliation via a temp table — cheap rescans even for large
  libraries on network drives.
- Thumbnails: generated at most 2 concurrent workers; cache key =
  hash(path + size + mtime + width), so changed files refresh automatically.
- Web thumbnails: one priority queue (on screen > the feed's next cards >
  background preparation), one job per file; shapes are kept in `thumbs.db` in
  the cache so cards are sized before their image loads.
- Karmic dice, pool mode: items are ranked by recency of their last pick;
  rank r inside a window of W maps to weight ≈ smoothstep(r/W), so the newest
  pick is near-zero and the window edge returns to full probability.
- Karmic dice, time mode: logistic freshness centered on the half-life,
  plus a small penalty proportional to how often an item has been picked.
