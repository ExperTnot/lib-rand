# HTTP contract tests

Black-box tests of the web app: they start a server as a real process on a free port, with
temporary config and media folders, and talk to it over HTTP. Nothing here imports `librand`,
so the same tests run against the Python server and the Rust one.

```sh
# Python (default command: <this python> -m librand.web)
uv run pytest tests/contract

# Rust
cargo build -p librand-server
LIBRAND_CONTRACT_CMD=target/debug/librand-web uv run pytest tests/contract
```

```powershell
$env:LIBRAND_CONTRACT_CMD = "H:\path\to\target\debug\librand-web.exe"; uv run pytest tests/contract
```

| Variable | Meaning |
| --- | --- |
| `LIBRAND_CONTRACT_CMD` | Command (or path) of the server under test |
| `LIBRAND_CONTRACT_OTHER_CMD` | Second server for the handover tests, e.g. `python -m librand.web` |
| `LIBRAND_CONTRACT_SLOW=1` | Also test the automatic rescan (75 s) |

Relative paths count from the repository root, where the servers start. Both must accept
`--media --config --host --port` and the `LIBRAND_*` variables.

**Handover** (`test_contract_persistence.py`): one config folder is filled by one server, opened
by the other, then by the first again; both directions when two commands are given. Settings,
history, feed, karma, sessions, links and thumbnails must survive, and a rescan must change
nothing. With one command it is only a restart test, so before a release run it with both.

**ffmpeg** on `PATH` makes the thumbnail test media; without it those tests are skipped. The few
tests of POSIX file names, permissions and signals are skipped on Windows, so run Linux, too.

## Reading the results

- `xfailed` against Python: known bugs of the Python server (`python_bug` in the source, reasons
  with `-rx`). Any other server has to pass these tests.
- Comments say where the Python behaviour is an accident of its framework (texts of 422 answers,
  400 for malformed ranges, `HEAD` on API routes, trailing slashes). Those tests check only what
  the page or players rely on.

## In `tests/test_web.py`, but not here

- The order in which queued thumbnails are made (screen, then look-ahead, then background), and
  that a new look-ahead drops the old one: not visible over HTTP.
- "Made only once" by counting calls: here on POSIX only, with a script in place of ffmpeg.
