//! The program as a whole: start, health check, signals and, for root, giving up rights.

#![allow(
    clippy::unwrap_used,
    reason = "helpers of tests may panic like the tests themselves"
)]

use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_librand-web");

fn command(port: u16) -> Command {
    let mut command = Command::new(PROGRAM);
    command
        .env_clear()
        .env("LIBRAND_PORT", port.to_string())
        .env("LIBRAND_HOST", "127.0.0.1")
        .stdin(Stdio::null());
    // Windows programs cannot open sockets without it.
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command
}

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn start(folder: &Path, variables: &[(&str, &str)]) -> Server {
    let port = free_port();
    let log = fs::File::create(folder.join("log")).unwrap();
    let child = command(port)
        .env("LIBRAND_CONFIG", folder.join("config"))
        .env("LIBRAND_MEDIA_ROOT", folder.join("media"))
        .envs(variables.iter().copied())
        .stdout(log)
        .spawn()
        .unwrap();
    let server = Server { child, port };
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_healthy(port, &[]) {
        assert!(Instant::now() < deadline, "the server does not answer");
        thread::sleep(Duration::from_millis(20));
    }
    server
}

fn is_healthy(port: u16, variables: &[(&str, &str)]) -> bool {
    let output = command(port)
        .arg("healthcheck")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    assert_eq!(output.status.success(), output.stderr.is_empty());
    output.status.success()
}

#[test]
fn healthcheck() {
    let folder = tempfile::tempdir().unwrap();
    assert!(!is_healthy(free_port(), &[]));
    let server = start(folder.path(), &[]);
    // Also when the server listens everywhere (this one does not).
    assert!(is_healthy(server.port, &[("LIBRAND_HOST", "0.0.0.0")]));
    assert!(is_healthy(server.port, &[("LIBRAND_HOST", "")]));
    assert!(is_healthy(server.port, &[("LIBRAND_HOST", "localhost")]));
}

#[test]
fn healthcheck_gives_up() {
    // Accepts connections, but never answers.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let started = Instant::now();
    assert!(!is_healthy(silent.local_addr().unwrap().port(), &[]));
    // It gives up after 4 seconds; Windows takes one more to start a freshly built program.
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[cfg(unix)]
#[test]
fn stops_on_signals() {
    for signal in ["-TERM", "-INT"] {
        let folder = tempfile::tempdir().unwrap();
        let mut server = start(folder.path(), &[]);
        let started = Instant::now();
        let pid = server.child.id().to_string();
        assert!(
            Command::new("kill")
                .args([signal, &pid])
                .status()
                .unwrap()
                .success()
        );
        assert!(server.child.wait().unwrap().success());
        assert!(started.elapsed() < Duration::from_secs(4));
    }
}

/// Runs only as root, as in a container.
#[cfg(target_os = "linux")]
#[test]
fn root_gives_the_config_folder_away_and_becomes_the_user() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path();
    if fs::metadata(base).unwrap().uid() != 0 {
        eprintln!("skipped: not root");
        return;
    }
    let owner = |name: &str| {
        let meta = fs::symlink_metadata(base.join(name)).unwrap();
        (meta.uid(), meta.gid())
    };
    fs::set_permissions(base, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    fs::create_dir_all(base.join("config/cache/thumbs")).unwrap();
    fs::write(base.join("config/settings.json"), "{}").unwrap();
    fs::write(base.join("outside"), "").unwrap();
    symlink(base.join("outside"), base.join("config/link")).unwrap();
    symlink("/etc", base.join("config/folder link")).unwrap();

    let ids = [("PUID", "1234"), ("PGID", "2345")];
    let server = start(base, &ids);
    let log = || fs::read_to_string(base.join("log")).unwrap();
    let line = format!(
        "lib-rand: giving {} to 1234:2345",
        base.join("config").display()
    );
    assert!(log().contains(&line), "{}", log());
    for name in [
        "config",
        "config/cache/thumbs",
        "config/settings.json",
        "config/link",
        "config/secret.key",
        "config/library.db",
    ] {
        assert_eq!(owner(name), (1234, 2345), "{name}");
    }
    assert_eq!(owner("outside"), (0, 0));
    assert_eq!(fs::metadata("/etc").unwrap().uid(), 0);
    let status = fs::read_to_string(format!("/proc/{}/status", server.child.id())).unwrap();
    let field = |name: &str| {
        let line = status.lines().find(|line| line.starts_with(name)).unwrap();
        line[name.len()..].split_whitespace().collect::<Vec<_>>()
    };
    assert_eq!(field("Uid:"), ["1234"; 4]);
    assert_eq!(field("Gid:"), ["2345"; 4]);
    assert!(field("Groups:").is_empty());
    assert_eq!(field("CapEff:"), ["0000000000000000"]);
    drop(server);

    // The second start has nothing to give away; a file of root's stays root's.
    fs::write(base.join("config/of root"), "").unwrap();
    drop(start(base, &ids));
    assert!(!log().contains("giving"));
    assert_eq!(owner("config/of root"), (0, 0));

    // PUID=0 stays root.
    let root = start(base, &[("PUID", "0"), ("PGID", "0")]);
    assert_eq!(owner("config"), (0, 0));
    drop(root);

    let wrong = command(free_port())
        .env("LIBRAND_CONFIG", base.join("other"))
        .env("PUID", "nobody")
        .output()
        .unwrap();
    assert!(!wrong.status.success() && !base.join("other").exists());
}
