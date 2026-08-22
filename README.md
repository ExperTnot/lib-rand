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
- **Filtering** — live search box with operators (space = AND, `|` = OR,
  e.g. `summer 2023 | winter`), ignore-case toggle, Audio/Video type
  checkboxes, one-click Reset. The randomizer only rolls from media that
  matches the current filter.
- **Dynamic thumbnail grid** — layouts of 1, 2, 4, 6, 9, 12, 16, 20, 30, 48
  items per page. Cards and two-line titles resize fluidly with the window.
- **Karmic dice** — two strategies, switchable anytime in Settings:
  - *Pool window* (default): the last N picks (N as count or % of library)
    are pushed out — the most recent at ~0% chance, ramping linearly back to
    ~100% at the window edge; anything older is fully back in the pool.
  - *Time-based cooldown*: weight recovers over time around a configurable
    half-life.
  No item repeats within a single batch either way. Reset the memory with
  **File ▸ Reset karmic dice**.
- **Result pages with history** — every roll appends a page and jumps to it.
  Cycle back/forward through previous pages (Alt+←/→). Each page remembers
  the grid layout it was rolled with and the exact media set — navigating to
  it switches you back to that layout. A view pager appears when a batch
  exceeds one screen. The ⓘ button next to the batch counter opens a summary
  of exactly how that batch was generated (search term, filters, randomness
  strategy, layout, timestamp) with one click to re-apply its search and
  filters to the toolbar. Two layout-memory modes are available in Settings
  ▸ Interface: *Sticky* (layout changes re-save onto the page you are viewing,
  persisting across restarts) or *Per-page* (pages keep their creation layout;
  the combo only affects new rolls). History survives restarts.
- **Thumbnails that work** — prefers `ffmpeg`/`ffprobe` if available (fast,
  seeks ~12% into the video); falls back to Qt's native decoder; audio shows
  embedded cover art (via mutagen) or a generated placeholder. Everything is
  cached on disk keyed by file identity, plus an in-memory LRU. The status
  bar shows a green ✓ when ffmpeg is in use, or an orange ! when falling
  back.
- **Open in your player** — double-click opens the system default player;
  drag a card straight into any open player window; right-click offers
  Copy path / Copy file name / Copy file / Show in folder /
  Remove from library, plus *Open with…* listing auto-detected players:
  VLC, mpv, MPC-HC, MPC-BE, PotPlayer, SMPlayer, mpv.net (Windows) and
  VLC, mpv, Celluloid, SMPlayer, Haruna, Totem, MPlayer (Linux). Custom
  players can be added in Settings.

> Note on the Windows Explorer context menu: showing the real shell context
> menu from inside a Qt window requires fragile COM interop, so lib·rand ships
> its own menu covering the common actions instead.

## Install & run

Requires Python 3.10+.

### Windows

Double-click `run_windows.bat` — it creates a `.venv`, installs dependencies,
and launches the app (console-free).

Or manually:

```bat
python -m venv .venv
.venv\Scripts\pip install -r requirements.txt
.venv\Scripts\python -m librand
```

### Linux

```bash
./run_linux.sh
# or
python3 -m venv .venv && .venv/bin/pip install -r requirements.txt
.venv/bin/python -m librand
```

On Debian/Ubuntu you may need `python3-venv` installed.

### Recommended extra

Install **ffmpeg** for the best/fastest video thumbnails:

- Windows: `winget install Gyan.FFmpeg` (or download a build and drop
  `ffmpeg.exe`/`ffprobe.exe` next to the `librand` package, or set the paths
  in Settings ▸ Interface)
- Linux: `sudo apt install ffmpeg`

Without ffmpeg the app uses Qt's built-in decoder (slower but automatic).

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+F | Focus search |
| Esc | Clear search |
| Ctrl+R | Randomize |
| Alt+← / Alt+→ | Previous / next result batch |
| F5 | Rescan library |
| Ctrl+, | Settings |
| Ctrl+Q | Quit |

## Where is my data?

All under the standard user-config directories (also reachable via
**File ▸ Open data folder**):

- Windows: `%APPDATA%\librand\lib-rand\` (settings.json, library.db,
  history.json), thumbnails under `%LOCALAPPDATA%\librand\lib-rand\cache`
- Linux: `~/.config/librand/lib-rand/`, thumbnails under `~/.cache/librand/lib-rand/`

Delete `library.db` + thumbs cache to force a full rebuild; delete
`history.json` to clear result pages.

## Packaging a standalone .exe (optional)

```bat
pip install pyinstaller
pyinstaller --noconsole --name librand --collect-submodules PySide6 -p . librand/__main__.py
```

Drop `ffmpeg.exe`/`ffprobe.exe` next to the produced exe for bundled
thumbnails.

## Design notes

- Indexing: single background `QThread`, chunked upserts, WAL-mode SQLite,
  stale-entry reconciliation via a temp table — cheap rescans even for large
  libraries on network drives.
- Thumbnails: generated at most 2 concurrent workers; cache key =
  hash(path + size + mtime + width), so changed files refresh automatically.
- Karmic dice, pool mode: items are ranked by recency of their last pick;
  rank r inside a window of W maps to weight ≈ smoothstep(r/W), so the newest
  pick is near-zero and the window edge returns to full probability.
- Karmic dice, time mode: logistic freshness centered on the half-life,
  plus a small penalty proportional to how often an item has been picked.
