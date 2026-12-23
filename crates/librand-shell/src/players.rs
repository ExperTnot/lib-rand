//! Finding installed media players and starting them.

use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
};

use crate::{ShellError, process::spawn_detached};

/// A player and the command that starts it; the media path goes last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub name: String,
    /// The executable, then its arguments.
    pub cmd: Vec<OsString>,
}

/// A player the user added in the settings, as it is stored there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomPlayer {
    pub name: String,
    pub cmd: Vec<String>,
}

/// Display name, and where the executable is below an install root.
type Candidate = (&'static str, &'static [&'static str]);

#[cfg(windows)]
const CANDIDATES: &[Candidate] = &[
    ("VLC", &["VideoLAN", "VLC", "vlc.exe"]),
    ("mpv", &["mpv.exe"]),
    ("MPC-HC", &["MPC-HC", "mpc-hc64.exe"]),
    ("MPC-HC", &["MPC-HC", "mpc-hc.exe"]),
    ("MPC-HC", &["K-Lite Codec Pack", "MPC-HC64", "mpc-hc64.exe"]),
    ("MPC-BE", &["MPC-BE", "mpc-be64.exe"]),
    ("PotPlayer", &["DAUM", "PotPlayer", "PotPlayer(64).exe"]),
    ("PotPlayer", &["DAUM", "PotPlayer", "PotPlayerMini64.exe"]),
    ("SMPlayer", &["SMPlayer", "smplayer.exe"]),
    ("mpv.net", &["mpv.net", "mpvnet.exe"]),
];

#[cfg(not(windows))]
const CANDIDATES: &[Candidate] = &[
    ("VLC", &["vlc"]),
    ("mpv", &["mpv"]),
    ("Celluloid", &["celluloid"]),
    ("SMPlayer", &["smplayer"]),
    ("Haruna", &["haruna"]),
    ("Totem", &["totem"]),
    ("MPlayer", &["mplayer"]),
];

#[cfg(windows)]
fn install_roots() -> Vec<PathBuf> {
    let var = |name: &str| {
        env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let program_files = var("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    let program_files_x86 =
        var("ProgramFiles(x86)").unwrap_or_else(|| r"C:\Program Files (x86)".into());
    let scoop = var("USERPROFILE").map(|home| home.join("scoop").join("shims"));
    [
        Some(program_files),
        Some(program_files_x86),
        var("LocalAppData"),
        scoop,
        Some(r"C:\ProgramData\chocolatey\bin".into()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Elsewhere players are only looked up on `PATH`.
#[cfg(not(windows))]
fn install_roots() -> Vec<PathBuf> {
    Vec::new()
}

fn path_dirs() -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_else(|| {
        if cfg!(windows) {
            OsString::new()
        } else {
            "/bin:/usr/bin".into()
        }
    });
    env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .collect()
}

/// Find installed players, sorted by display name.
pub fn detect_players() -> Vec<Player> {
    let players = detect_in(CANDIDATES, &install_roots(), &path_dirs());
    tracing::info!(?players, "Detected players");
    players
}

fn detect_in(candidates: &[Candidate], roots: &[PathBuf], path_dirs: &[PathBuf]) -> Vec<Player> {
    let mut seen = HashSet::new();
    let mut players: Vec<Player> = candidates
        .iter()
        .filter_map(|&(name, parts)| Some((name, find(parts, roots, path_dirs)?)))
        .filter(|(_, exe)| seen.insert(executable_key(exe.as_os_str())))
        .map(|(name, exe)| Player {
            name: name.to_owned(),
            cmd: vec![exe.into_os_string()],
        })
        .collect();
    players.sort_by_key(|player| player.name.to_lowercase());
    players
}

/// The first root that has the file, else the first `PATH` folder with an
/// executable of that name.
fn find(parts: &[&str], roots: &[PathBuf], path_dirs: &[PathBuf]) -> Option<PathBuf> {
    let relative: PathBuf = parts.iter().collect();
    let installed = roots
        .iter()
        .map(|root| root.join(&relative))
        .find(|full| full.is_file());
    installed.or_else(|| {
        let exe = parts.last()?;
        path_dirs
            .iter()
            .map(|dir| dir.join(exe))
            .find(|full| is_executable(full))
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Equal for two spellings of the same executable.
fn executable_key(exe: &OsStr) -> OsString {
    if cfg!(windows) {
        exe.to_string_lossy()
            .replace('/', r"\")
            .to_lowercase()
            .into()
    } else {
        exe.to_owned()
    }
}

/// Equal for two commands that do the same. Other arguments make another player.
fn command_key(cmd: &[OsString]) -> Option<(OsString, Vec<OsString>)> {
    let (exe, args) = cmd.split_first()?;
    Some((executable_key(exe), args.to_vec()))
}

/// Append the user's players, skipping commands that are already listed and
/// numbering names that are already taken.
pub fn merge_custom_players(detected: Vec<Player>, custom: &[CustomPlayer]) -> Vec<Player> {
    let mut players = detected;
    let mut commands: HashSet<_> = players
        .iter()
        .filter_map(|player| command_key(&player.cmd))
        .collect();
    let mut names: HashSet<String> = players
        .iter()
        .map(|player| player.name.to_lowercase())
        .collect();
    for entry in custom {
        let name = entry.name.trim();
        let cmd: Vec<OsString> = entry
            .cmd
            .iter()
            .filter(|part| !part.trim().is_empty())
            .map(OsString::from)
            .collect();
        let Some(key) = command_key(&cmd) else {
            continue;
        };
        if name.is_empty() || !commands.insert(key) {
            continue;
        }
        let mut unique = name.to_owned();
        let mut suffix = 2;
        while !names.insert(unique.to_lowercase()) {
            unique = format!("{name} ({suffix})");
            suffix += 1;
        }
        tracing::debug!(name = unique, ?cmd, "Custom player");
        players.push(Player { name: unique, cmd });
    }
    players
}

fn player_command(cmd: &[OsString], media: &Path) -> Result<Command, ShellError> {
    let (exe, args) = cmd.split_first().ok_or(ShellError::EmptyCommand)?;
    let mut command = Command::new(exe);
    command.args(args).arg(media);
    Ok(command)
}

/// Start a player on a file and leave it running on its own.
pub fn launch(cmd: &[OsString], media: &Path) -> Result<(), ShellError> {
    spawn_detached(player_command(cmd, media)?)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn player(name: &str, exe: &str) -> Player {
        Player {
            name: name.into(),
            cmd: vec![exe.into()],
        }
    }

    fn custom(name: &str, cmd: &[&str]) -> CustomPlayer {
        CustomPlayer {
            name: name.into(),
            cmd: cmd.iter().map(|&part| part.into()).collect(),
        }
    }

    fn names(players: &[Player]) -> Vec<&str> {
        players.iter().map(|player| player.name.as_str()).collect()
    }

    fn install(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn merge_numbers_taken_names() {
        let merged = merge_custom_players(
            vec![player("VLC", "/bin/vlc")],
            &[
                custom("vlc", &["/opt/a"]),
                custom(" VLC ", &["/opt/b"]),
                custom("Mine", &["/opt/c"]),
            ],
        );
        assert_eq!(names(&merged), ["VLC", "vlc (2)", "VLC (3)", "Mine"]);
    }

    #[test]
    fn merge_skips_listed_commands() {
        let merged = merge_custom_players(
            vec![player("VLC", "/bin/vlc")],
            &[
                custom("Same", &["/bin/vlc"]),
                custom("Fullscreen", &["/bin/vlc", "--fullscreen"]),
                custom("Fullscreen again", &["/bin/vlc", "--fullscreen"]),
                custom("First", &["/opt/x"]),
                custom("Second", &["/opt/x"]),
            ],
        );
        assert_eq!(names(&merged), ["VLC", "Fullscreen", "First"]);
    }

    #[cfg(windows)]
    #[test]
    fn merge_ignores_case_and_slashes_of_windows_paths() {
        let merged = merge_custom_players(
            vec![player("VLC", r"C:\Program Files\VLC\vlc.exe")],
            &[custom("Again", &["c:/program files/vlc/VLC.EXE"])],
        );
        assert_eq!(names(&merged), ["VLC"]);
    }

    #[test]
    fn merge_skips_unusable_entries_and_blank_parts() {
        let merged = merge_custom_players(
            Vec::new(),
            &[
                custom("  ", &["/opt/a"]),
                custom("No command", &[]),
                custom("Blank command", &["", "  "]),
                custom("Fine", &["", "/opt/a", " ", "--loop"]),
            ],
        );
        assert_eq!(names(&merged), ["Fine"]);
        assert_eq!(merged[0].cmd, ["/opt/a", "--loop"]);
    }

    #[test]
    fn a_skipped_entry_does_not_take_its_name() {
        let merged = merge_custom_players(
            vec![player("VLC", "/bin/vlc")],
            &[custom("Mine", &["/bin/vlc"]), custom("Mine", &["/opt/a"])],
        );
        assert_eq!(names(&merged), ["VLC", "Mine"]);
    }

    const TEST_CANDIDATES: &[Candidate] = &[
        ("Zoom", &["Vendor", "Zoom", "zoom.exe"]),
        ("alpha", &["alpha.exe"]),
        ("Beta", &["Beta", "beta.exe"]),
    ];

    #[test]
    fn detect_prefers_the_first_root_and_sorts_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let roots = [dir.path().join("one"), dir.path().join("two")];
        let on_path = dir.path().join("path");
        install(&roots[0].join("Vendor/Zoom/zoom.exe"));
        install(&roots[1].join("Vendor/Zoom/zoom.exe"));
        install(&roots[1].join("Beta/beta.exe"));
        install(&on_path.join("alpha.exe"));
        install(&on_path.join("beta.exe"));

        let found = detect_in(TEST_CANDIDATES, &roots, std::slice::from_ref(&on_path));

        assert_eq!(names(&found), ["alpha", "Beta", "Zoom"]);
        assert_eq!(found[0].cmd, [on_path.join("alpha.exe")]);
        assert_eq!(
            found[1].cmd,
            [roots[1].join("Beta").join("beta.exe")],
            "an installed player wins over PATH"
        );
        assert_eq!(
            found[2].cmd,
            [roots[0].join("Vendor").join("Zoom").join("zoom.exe")]
        );
    }

    #[test]
    fn detect_lists_an_executable_once_and_ignores_folders() {
        let dir = tempfile::tempdir().unwrap();
        let on_path = dir.path().join("path");
        install(&on_path.join("mpc.exe"));
        fs::create_dir_all(dir.path().join("root/alpha.exe")).unwrap();
        let candidates: &[Candidate] = &[
            ("MPC", &["MPC", "mpc.exe"]),
            ("MPC again", &["Codecs", "mpc.exe"]),
            ("alpha", &["alpha.exe"]),
        ];

        let found = detect_in(candidates, &[dir.path().join("root")], &[on_path]);

        assert_eq!(names(&found), ["MPC"]);
    }

    #[cfg(unix)]
    #[test]
    fn detect_needs_the_executable_bit_on_path() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("mpv"), "").unwrap();
        assert!(detect_in(CANDIDATES, &[], &[dir.path().to_owned()]).is_empty());
        install(&dir.path().join("mpv"));
        let found = detect_in(CANDIDATES, &[], &[dir.path().to_owned()]);
        assert_eq!(names(&found), ["mpv"]);
    }

    #[test]
    fn the_media_path_is_the_last_argument_as_it_is() {
        let cmd = ["/opt/my player".into(), "--loop".into()];
        let command = player_command(&cmd, Path::new("/media/a, \"b\" c.mp4")).unwrap();
        assert_eq!(command.get_program(), "/opt/my player");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--loop", "/media/a, \"b\" c.mp4"]
        );
    }

    #[test]
    fn launch_starts_a_program() {
        // This test binary itself, asked for a test that does not exist.
        let exe = env::current_exe().unwrap().into_os_string();
        launch(&[exe, "--exact".into()], Path::new("no such test")).unwrap();
    }

    #[test]
    fn launch_reports_what_it_cannot_start() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.exe").into_os_string();
        let error = launch(&[missing], Path::new("a.mp4")).unwrap_err();
        assert!(matches!(error, ShellError::Spawn { .. }), "{error}");
        let error = launch(&[], Path::new("a.mp4")).unwrap_err();
        assert!(matches!(error, ShellError::EmptyCommand), "{error}");
    }
}
