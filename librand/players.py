import logging
import os
import shutil
import subprocess
import sys
from dataclasses import dataclass

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class Player:
    name: str
    cmd: tuple


_WIN_INSTALL_ROOTS = [
    os.environ.get("ProgramFiles", r"C:\Program Files"),
    os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"),
    os.environ.get("LocalAppData", ""),
    os.path.join(os.environ.get("USERPROFILE", ""), "scoop", "shims"),
    r"C:\ProgramData\chocolatey\bin",
]

_WIN_CANDIDATES = [
    ("VLC", ("VideoLAN", "VLC", "vlc.exe")),
    ("mpv", ("mpv.exe",)),
    ("MPC-HC", ("MPC-HC", "mpc-hc64.exe")),
    ("MPC-HC", ("MPC-HC", "mpc-hc.exe")),
    ("MPC-HC", ("K-Lite Codec Pack", "MPC-HC64", "mpc-hc64.exe")),
    ("MPC-BE", ("MPC-BE", "mpc-be64.exe")),
    ("PotPlayer", ("DAUM", "PotPlayer", "PotPlayer(64).exe")),
    ("PotPlayer", ("DAUM", "PotPlayer", "PotPlayerMini64.exe")),
    ("SMPlayer", ("SMPlayer", "smplayer.exe")),
    ("mpv.net", ("mpv.net", "mpvnet.exe")),
]

_UNIX_PLAYERS = [
    ("vlc", "VLC"),
    ("mpv", "mpv"),
    ("celluloid", "Celluloid"),
    ("smplayer", "SMPlayer"),
    ("haruna", "Haruna"),
    ("totem", "Totem"),
    ("mplayer", "MPlayer"),
]


def detect_players():
    """Find installed players. Returns a name+cmd list sorted by display name."""
    found = {}

    def add(name, exe):
        key = os.path.normcase(exe)
        if key not in found:
            found[key] = Player(name=name, cmd=(exe,))

    if sys.platform == "win32":
        roots = [r for r in _WIN_INSTALL_ROOTS if r]
        for name, relparts in _WIN_CANDIDATES:
            for root in roots:
                full = os.path.join(root, *relparts)
                if os.path.isfile(full):
                    add(name, full)
                    break
            else:
                whiched = shutil.which(relparts[-1])
                if whiched:
                    add(name, whiched)
    else:
        for exe, name in _UNIX_PLAYERS:
            whiched = shutil.which(exe)
            if whiched:
                add(name, whiched)

    players = sorted(found.values(), key=lambda p: p.name.lower())
    logger.info("Detected players: %s", [(p.name, p.cmd[0]) for p in players])
    return players


def merge_custom_players(detected, custom):
    """Append user-defined players, skipping duplicate executables and names."""
    out = list(detected)
    seen_cmds = {os.path.normcase(p.cmd[0]) for p in out}
    taken_names = {p.name.lower() for p in out}
    for entry in custom:
        name = str(entry.get("name") or "").strip()
        cmd = tuple(str(part) for part in entry.get("cmd") or () if str(part).strip())
        if not name or not cmd or os.path.normcase(cmd[0]) in seen_cmds:
            continue
        unique_name = name
        suffix = 2
        while unique_name.lower() in taken_names:
            unique_name = f"{name} ({suffix})"
            suffix += 1
        logger.debug("Custom player %r: %s", unique_name, cmd)
        out.append(Player(name=unique_name, cmd=cmd))
        seen_cmds.add(os.path.normcase(cmd[0]))
        taken_names.add(unique_name.lower())
    return out


def launch(cmd, media_path):
    """Start a player on a file. Returns True on success, False if it could not start."""
    argv = [*cmd, media_path]
    logger.info("Launching player: %s", argv)
    try:
        proc = subprocess.Popen(
            argv,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            stdin=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0,
            close_fds=(sys.platform != "win32"),
        )
    except OSError:
        logger.exception("Failed to launch player: %s", argv)
        return False
    logger.debug("Player started, pid %s", proc.pid)
    return True


def reveal_in_file_manager(path):
    norm = os.path.normpath(path)
    logger.info("Reveal in file manager: %s", norm)
    try:
        if sys.platform == "win32":
            subprocess.Popen(["explorer", "/select,", norm], close_fds=False)
        elif sys.platform == "darwin":
            subprocess.Popen(["open", "-R", norm])
        else:
            subprocess.Popen(["xdg-open", os.path.dirname(norm)])
    except OSError:
        logger.warning("Could not reveal %s", norm, exc_info=True)
