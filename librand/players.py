import os
import shutil
import subprocess
import sys

from dataclasses import dataclass


@dataclass(frozen=True)
class Player:
    name: str
    cmd: tuple


_WIN_COMMON_DIRS = [
    os.environ.get("ProgramFiles", r"C:\Program Files"),
    os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"),
    os.environ.get("LocalAppData", ""),
    os.path.join(os.environ.get("USERPROFILE", ""), "scoop", "shims"),
    r"C:\ProgramData\chocolatey\bin",
]

_WIN_CANDIDATES = [
    ("VLC", ["VideoLAN", "VLC", "vlc.exe"]),
    ("mpv", ["mpv.exe"]),
    ("MPC-HC", ["MPC-HC", "mpc-hc64.exe"]),
    ("MPC-HC", ["MPC-HC", "mpc-hc.exe"]),
    ("MPC-HC", ["K-Lite Codec Pack", "MPC-HC64", "mpc-hc64.exe"]),
    ("MPC-BE", ["MPC-BE", "mpc-be64.exe"]),
    ("PotPlayer", ["DAUM", "PotPlayer", "PotPlayer(64).exe"]),
    ("PotPlayer", ["DAUM", "PotPlayer", "PotPlayerMini64.exe"]),
    ("SMPlayer", ["SMPlayer", "smplayer.exe"]),
    ("mpv.net", ["mpv.net", "mpvnet.exe"]),
]

_UNIX_NAMES = [
    ("vlc", "VLC"),
    ("mpv", "mpv"),
    ("celluloid", "Celluloid"),
    ("smplayer", "SMPlayer"),
    ("haruna", "Haruna"),
    ("totem", "Totem"),
    ("mplayer", "MPlayer"),
]


def _creation_flags():
    if sys.platform == "win32":
        return getattr(subprocess, "CREATE_NO_WINDOW", 0)
    return 0


def detect_players():
    found = {}
    paths_env = os.environ.get("PATH", "")
    path_dirs = [p for p in paths_env.split(os.pathsep) if p]
    search_dirs = list(path_dirs) + [d for d in _WIN_COMMON_DIRS if d]

    def add(name, cmd):
        key = os.path.normcase(cmd[0])
        if key not in found:
            found[key] = Player(name=name, cmd=tuple(cmd))

    if sys.platform == "win32":
        for name, relparts in _WIN_CANDIDATES:
            exe = relparts[-1]
            for base in _WIN_COMMON_DIRS:
                if not base:
                    continue
                full = os.path.join(base, *relparts)
                if os.path.isfile(full):
                    add(name, [full])
                    break
            else:
                whiched = shutil.which(exe, path=os.pathsep.join(search_dirs))
                if whiched:
                    add(name, [whiched])
    else:
        for exe, name in _UNIX_NAMES:
            full = shutil.which(exe)
            if full:
                add(name, [full])
    return sorted(found.values(), key=lambda p: p.name.lower())


def merge_custom_players(detected, custom):
    out = list(detected)
    seen_cmds = {os.path.normcase(p.cmd[0]) for p in out}
    seen_names = {p.name.lower() for p in out}
    for entry in custom:
        try:
            name = str(entry.get("name", "")).strip()
            raw_cmd = entry.get("cmd", [])
            cmd = tuple(str(c) for c in raw_cmd if str(c).strip())
        except AttributeError:
            continue
        if not name or not cmd:
            continue
        key = os.path.normcase(cmd[0])
        if key in seen_cmds:
            continue
        display = name
        i = 2
        while display.lower() in seen_names:
            display = f"{name} ({i})"
            i += 1
        out.append(Player(name=display, cmd=cmd))
        seen_names.add(display.lower())
    return out


def launch(player, media_path):
    cmd = [*player.cmd, media_path]
    flags = _creation_flags()
    subprocess.Popen(
        cmd,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        stdin=subprocess.DEVNULL,
        creationflags=flags,
        close_fds=(sys.platform != "win32"),
    )


def reveal_in_file_manager(path):
    norm = os.path.normpath(path)
    folder = os.path.dirname(norm)
    try:
        if sys.platform == "win32":
            subprocess.Popen(["explorer", "/select,", norm], close_fds=False)
        elif sys.platform == "darwin":
            subprocess.Popen(["open", "-R", norm])
        else:
            subprocess.Popen(["xdg-open", folder])
    except OSError:
        pass
