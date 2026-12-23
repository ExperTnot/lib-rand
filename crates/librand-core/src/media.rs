//! File identity, cache keys, ffmpeg helpers and embedded cover art.

use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::TagType;
use parking_lot::Mutex;
use sha1::{Digest, Sha1};

use crate::compat::{float_repr, hex, norm_case};
use crate::store::SettingsStore;

/// One frame; a file that takes longer is broken or unreachable.
pub const FFMPEG_TIMEOUT: Duration = Duration::from_secs(15);
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
/// Raised whenever thumbnails change (2: square pixels for anamorphic video).
pub const THUMB_VERSION: u32 = 2;

const MIN_JPEG_BYTES: u64 = 512;
const JPEG_HEADER_BYTES: u64 = 65536;
/// How long a finished tool may keep its output open.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);
const MAX_POLL: Duration = Duration::from_millis(10);

/// A file time as fractional Unix seconds. Cache keys and the library compare this value
/// bit for bit, so it must always be computed this way.
#[must_use]
pub fn timestamp(time: SystemTime) -> f64 {
    let (secs, nanos) = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => (after.as_secs() as f64, after.subsec_nanos()),
        Err(error) => {
            let before = error.duration();
            match before.subsec_nanos() {
                0 => (-(before.as_secs() as f64), 0),
                nanos => (-(before.as_secs() as f64) - 1.0, 1_000_000_000 - nanos),
            }
        }
    };
    secs + 1e-9 * f64::from(nanos)
}

fn thumb_key(path: &str, size: i64, mtime: f64, width: &str) -> String {
    let (path, mtime) = (norm_case(path), float_repr(mtime));
    let text = format!("{path}|{size}|{mtime}|{width}v{THUMB_VERSION}");
    hex(&Sha1::digest(text))
}

/// Name of the cached thumbnail of a file at a given width.
#[must_use]
pub fn cache_key(path: &str, size: i64, mtime: f64, width: u32) -> String {
    thumb_key(path, size, mtime, &format!("{width}|"))
}

/// Like [`cache_key`] without the width: a thumbnail's shape does not depend on it.
#[must_use]
pub fn ratio_key(path: &str, size: i64, mtime: f64) -> String {
    thumb_key(path, size, mtime, "")
}

/// The ffmpeg and ffprobe programs, as far as there are any.
pub type Tools = (Option<PathBuf>, Option<PathBuf>);

/// Finds a command line tool: the configured file, else one next to this program, else
/// one on `PATH`.
#[must_use]
pub fn resolve_tool(configured: &str, name: &str) -> Option<PathBuf> {
    let configured = Path::new(configured);
    if configured.is_file() {
        return Some(configured.to_owned());
    }
    let beside = env::current_exe().ok().and_then(|exe| {
        Some(
            exe.parent()?
                .join(format!("{name}{}", env::consts::EXE_SUFFIX)),
        )
    });
    beside
        .filter(|path| path.is_file())
        .or_else(|| find_on_path(name))
}

/// A tool that is looked for again only when it is gone or its setting has changed.
#[derive(Debug)]
pub struct Tool {
    name: &'static str,
    setting: &'static str,
    /// The setting it was found with, and where.
    found: Mutex<Option<(String, PathBuf)>>,
}

impl Tool {
    #[must_use]
    pub const fn new(name: &'static str, setting: &'static str) -> Self {
        Self {
            name,
            setting,
            found: Mutex::new(None),
        }
    }

    #[must_use]
    pub fn path(&self, settings: &SettingsStore) -> Option<PathBuf> {
        let configured = settings.text_or(self.setting, "");
        let known = self.found.lock().clone();
        match known {
            Some((with, path)) if with == configured && is_executable(&path) => Some(path),
            _ => self.find(settings),
        }
    }

    /// Looks for it even when it is known.
    pub fn find(&self, settings: &SettingsStore) -> Option<PathBuf> {
        let configured = settings.text_or(self.setting, "");
        let path = resolve_tool(&configured, self.name);
        *self.found.lock() = path.clone().map(|path| (configured, path));
        path
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let extensions = executable_extensions();
    let folders = env::var_os("PATH")?;
    env::split_paths(&folders)
        .filter(|folder| !folder.as_os_str().is_empty())
        .flat_map(|folder| {
            extensions
                .iter()
                .map(move |ext| folder.join(format!("{name}{ext}")))
        })
        .find(|path| is_executable(path))
}

#[cfg(windows)]
fn executable_extensions() -> Vec<String> {
    let list = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
    list.split(';')
        .filter(|ext| !ext.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(not(windows))]
fn executable_extensions() -> Vec<String> {
    vec![String::new()]
}

#[cfg(windows)]
fn is_executable(path: &Path) -> bool {
    /// Store apps are launched through links that cannot be opened as files.
    const ERROR_CANT_ACCESS_FILE: i32 = 1920;
    match fs::metadata(path) {
        Ok(meta) => meta.is_file(),
        Err(error) => error.raw_os_error() == Some(ERROR_CANT_ACCESS_FILE),
    }
}

#[cfg(not(windows))]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// (width, height) from a JPEG's frame header without decoding it.
#[must_use]
pub fn jpeg_size(path: &Path) -> Option<(u32, u32)> {
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(JPEG_HEADER_BYTES)
        .read_to_end(&mut data)
        .ok()?;
    if !data.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let number = |at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
    let mut i = 2;
    while i + 9 <= data.len() && data[i] == 0xff {
        match data[i + 1] {
            0xff => i += 1,
            0x01 | 0xd0..=0xd7 => i += 2,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let (height, width) = (number(i + 5), number(i + 7));
                return (width > 0 && height > 0).then(|| (width.into(), height.into()));
            }
            0xda => return None,
            _ => i += 2 + usize::from(number(i + 2)).max(2),
        }
    }
    None
}

/// Which of a tool's output streams to keep.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    Nothing,
    Stdout,
    Stderr,
}

/// Runs a tool without a console window and returns the kept stream. A tool that exceeds
/// `timeout` is killed.
fn run_tool(
    mut command: Command,
    keep: Keep,
    load: Load,
    timeout: Duration,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    let stream = |wanted| {
        if keep == wanted {
            Stdio::piped()
        } else {
            Stdio::null()
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(stream(Keep::Stdout))
        .stderr(stream(Keep::Stderr));
    set_creation_flags(&mut command, load);
    let mut child = command.spawn()?;
    lower_priority(&child, load);
    let stdout = child
        .stdout
        .take()
        .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>);
    let stderr = child
        .stderr
        .take()
        .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>);
    let output = stdout.or(stderr).map(read_in_background).transpose();
    let status = wait_or_kill(&mut child, timeout)?;
    let output = match output? {
        Some(output) => output.recv_timeout(OUTPUT_GRACE).unwrap_or_default(),
        None => Vec::new(),
    };
    Ok((status, output))
}

fn read_in_background(mut pipe: Box<dyn Read + Send>) -> io::Result<mpsc::Receiver<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("tool-output".to_owned())
        .spawn(move || {
            let mut data = Vec::new();
            if let Err(error) = pipe.read_to_end(&mut data) {
                tracing::debug!(%error, "could not read a tool's output");
            }
            // The receiver is gone when the tool was killed.
            let _ = sender.send(data);
        })?;
    Ok(receiver)
}

fn wait_or_kill(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            kill_tree(child)?;
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        thread::sleep(pause.min(left));
        pause = (pause * 2).min(MAX_POLL);
    }
}

/// How a tool competes with playback and the UI for the processor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Normal,
    Background,
}

/// No console window, and the priority: on Windows both are set at the start.
#[cfg(windows)]
fn set_creation_flags(command: &mut Command, load: Load) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    command.creation_flags(match load {
        Load::Normal => CREATE_NO_WINDOW,
        Load::Background => CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS,
    });
}

#[cfg(not(windows))]
fn set_creation_flags(_command: &mut Command, _load: Load) {}

/// Like `nice -n 10`, without needing that program. Threads the tool starts inherit it.
#[cfg(unix)]
fn lower_priority(child: &Child, load: Load) {
    if load == Load::Background {
        let pid = rustix::process::Pid::from_child(child);
        if let Err(error) = rustix::process::setpriority_process(Some(pid), 10) {
            tracing::debug!(%error, "could not lower a tool's priority");
        }
    }
}

#[cfg(not(unix))]
fn lower_priority(_child: &Child, _load: Load) {}

/// Ends a tool together with its children: package managers on Windows install small
/// launchers that run the real ffmpeg as a child process.
fn kill_tree(child: &mut Child) -> io::Result<()> {
    if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &child.id().to_string()]);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        set_creation_flags(&mut command, Load::Normal);
        if let Err(error) = command.status() {
            tracing::debug!(%error, "taskkill is not available");
        }
    }
    child.kill()?;
    child.wait()?;
    Ok(())
}

fn usable_duration(seconds: f64) -> Option<f64> {
    (seconds > 0.0).then_some(seconds)
}

/// Duration in seconds of an audio file, read without any tool.
#[must_use]
pub fn audio_duration(src: &Path) -> Option<f64> {
    let options = ParseOptions::new().read_tags(false);
    let probe = Probe::open(src).ok()?.options(options);
    let file = probe.guess_file_type().ok()?.read();
    let file = file
        .inspect_err(|error| tracing::debug!(src = %src.display(), %error, "no audio length"))
        .ok()?;
    usable_duration(file.properties().duration().as_secs_f64())
}

/// Duration in seconds according to ffprobe, `None` when it finds none. An error, here and
/// in the functions below, says nothing about the file: the tool did not run or took too
/// long.
pub fn probe_duration(ffprobe: &Path, src: &str) -> io::Result<Option<f64>> {
    let options = "-v error -show_entries format=duration -of csv=p=0";
    let mut command = Command::new(ffprobe);
    command.args(options.split(' ')).arg(src);
    let (status, output) = run_tool(command, Keep::Stdout, Load::Normal, PROBE_TIMEOUT)?;
    let text = String::from_utf8_lossy(&output);
    tracing::debug!(%status, output = text.trim(), src, "ffprobe");
    Ok(text.trim().parse().ok().and_then(usable_duration))
}

/// Duration in seconds read from ffmpeg's own banner, for when ffprobe is absent.
pub fn probe_duration_ffmpeg(ffmpeg: &Path, src: &str) -> io::Result<Option<f64>> {
    let mut command = Command::new(ffmpeg);
    command.args(["-nostdin", "-hide_banner", "-i", src]);
    let (_, banner) = run_tool(command, Keep::Stderr, Load::Normal, PROBE_TIMEOUT)?;
    Ok(banner_duration(&String::from_utf8_lossy(&banner)))
}

/// Reads the first `Duration: h:mm:ss.ff` of an ffmpeg banner.
fn banner_duration(banner: &str) -> Option<f64> {
    let clock = |text: &str| {
        let mut parts = text.trim_start().splitn(3, ':');
        let hours: u32 = parts.next()?.parse().ok()?;
        let minutes: u32 = parts.next()?.parse().ok()?;
        let rest = parts.next()?;
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let seconds: f64 = rest[..end].parse().ok()?;
        Some(f64::from(hours) * 3600.0 + f64::from(minutes) * 60.0 + seconds)
    };
    banner
        .split("Duration:")
        .skip(1)
        .find_map(clock)
        .and_then(usable_duration)
}

/// A file being written next to its destination; removed unless moved into place.
pub(crate) struct PartFile {
    path: PathBuf,
}

impl PartFile {
    pub(crate) fn beside(dst: &Path) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut name = dst.file_stem().map(OsString::from).unwrap_or_default();
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        name.push(format!(".{}.{number}.part", std::process::id()));
        if let Some(ext) = dst.extension() {
            name.push(".");
            name.push(ext);
        }
        Self {
            path: dst.with_file_name(name),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Moves the file to `dst` if it is big enough to be an image.
    pub(crate) fn keep(&self, dst: &Path) -> io::Result<bool> {
        let usable = fs::metadata(&self.path)
            .is_ok_and(|meta| meta.is_file() && meta.len() > MIN_JPEG_BYTES);
        if usable {
            fs::rename(&self.path, dst)?;
        }
        Ok(usable)
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::debug!(path = %self.path.display(), %error, "leftover part file");
            }
            _ => {}
        }
    }
}

/// Writes one picture of `input` as JPEG. Returns whether `dst` was made.
///
/// ffmpeg runs on one thread and at a lower CPU priority: thumbnails must not starve
/// playback or the UI.
fn run_ffmpeg(ffmpeg: &Path, input: &[&str], dst: &Path, width: u32) -> io::Result<bool> {
    let part = PartFile::beside(dst);
    let mut command = Command::new(ffmpeg);
    command
        .args("-threads 1 -nostdin -hide_banner -loglevel error -y".split(' '))
        .args(input)
        .args(["-frames:v", "1", "-vf", &scale_filter(width), "-q:v", "4"])
        .arg(part.path());
    let (status, _) = run_tool(command, Keep::Nothing, Load::Background, FFMPEG_TIMEOUT)?;
    let ok = part.keep(dst)?;
    tracing::debug!(%status, ok, ?input, "ffmpeg");
    Ok(ok)
}

/// The ffmpeg filter for a thumbnail: squares the pixels first (anamorphic video would
/// come out squashed), then fits the width. Both sides stay even for the JPEG encoder.
#[must_use]
pub fn scale_filter(width: u32) -> String {
    format!("scale=trunc(iw*sar/2)*2:ih,setsar=1,scale='min(iw,{width})':-2")
}

/// Writes a frame from early in the video as JPEG; `duration` is its length in seconds, as
/// far as that could be read. Returns whether `dst` was made.
pub fn extract_video_frame(
    ffmpeg: &Path,
    duration: io::Result<Option<f64>>,
    src: &str,
    dst: &Path,
    width: u32,
) -> io::Result<bool> {
    first_frame(duration, |seek| {
        let seek = format!("{seek:.3}");
        run_ffmpeg(ffmpeg, &["-ss", &seek, "-i", src], dst, width)
    })
}

/// Tries `frame_at` early in the video, after 5 seconds and at the start. After the first
/// error only the start is left, which is the quickest to read: each try can take long.
fn first_frame(
    duration: io::Result<Option<f64>>,
    mut frame_at: impl FnMut(f64) -> io::Result<bool>,
) -> io::Result<bool> {
    let before = duration.and_then(|duration| {
        let early = duration.map(|seconds| (seconds * 0.12).clamp(0.3, 240.0));
        for seek in early.into_iter().chain([5.0]) {
            if frame_at(seek)? {
                return Ok(true);
            }
        }
        Ok(false)
    });
    match before {
        Ok(true) => Ok(true),
        before => Ok(frame_at(0.0)? || before?),
    }
}

/// Writes an audio file's embedded cover, scaled to `width`, as JPEG.
pub fn extract_cover(ffmpeg: &Path, src: &str, dst: &Path, width: u32) -> io::Result<bool> {
    run_ffmpeg(ffmpeg, &["-i", src, "-an"], dst, width)
}

/// Raw embedded cover image of an audio file, in whatever format it was stored.
#[must_use]
pub fn cover_art_bytes(src: &Path) -> Option<Vec<u8>> {
    let options = ParseOptions::new().read_properties(false);
    let file = Probe::open(src)
        .map(|probe| probe.options(options))
        .and_then(|probe| Ok(probe.guess_file_type()?))
        .map_err(|error| error.to_string())
        .and_then(|probe| probe.read().map_err(|error| error.to_string()));
    let file = match file {
        Ok(file) => file,
        Err(error) => {
            tracing::debug!(src = %src.display(), error, "could not read tags");
            return None;
        }
    };
    let tag = file.tags().iter().find(|tag| tag.picture_count() > 0)?;
    let picture = if tag.tag_type() == TagType::Id3v2 {
        tag.pictures()
            .iter()
            .min_by_key(|picture| picture.pic_type().as_u8())?
    } else {
        tag.pictures().first()?
    };
    Some(picture.data().to_vec()).filter(|data| !data.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_durations() {
        let banner = "Input #0\n  Duration: 01:02:03.50, start: 0.000000, bitrate: 1 kb/s";
        assert_eq!(banner_duration(banner), Some(3723.5));
        assert_eq!(banner_duration("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(banner_duration("  Duration: 00:00:00.00, x"), None);
        assert_eq!(banner_duration("no banner"), None);
    }

    #[test]
    fn frames_are_tried_from_early_to_the_start() {
        let run = |duration: io::Result<Option<f64>>, answers: &[Result<bool, ()>]| {
            let (mut seeks, mut answers) = (Vec::new(), answers.iter());
            let made = first_frame(duration, |seek| {
                seeks.push(seek);
                answers.next().unwrap().map_err(|()| slow())
            });
            (seeks, made.map_err(|error| error.kind()))
        };
        fn slow() -> io::Error {
            io::ErrorKind::TimedOut.into()
        }
        let timed_out = Err(io::ErrorKind::TimedOut);
        let (yes, no, late) = (Ok(true), Ok(false), Err(()));
        assert_eq!(run(Ok(Some(100.0)), &[yes]), (vec![12.0], Ok(true)));
        assert_eq!(
            run(Ok(Some(100.0)), &[no, no, no]),
            (vec![12.0, 5.0, 0.0], Ok(false))
        );
        assert_eq!(run(Ok(None), &[no, yes]), (vec![5.0, 0.0], Ok(true)));
        assert_eq!(
            run(Ok(Some(100.0)), &[late, yes]),
            (vec![12.0, 0.0], Ok(true))
        );
        assert_eq!(run(Ok(Some(100.0)), &[late, no]).1, timed_out);
        assert_eq!(run(Err(slow()), &[yes]), (vec![0.0], Ok(true)));
        assert_eq!(run(Err(slow()), &[no]).1, timed_out);
    }

    #[test]
    fn slow_tools_are_killed() {
        let command = if cfg!(windows) {
            let mut command = Command::new("ping");
            command.args(["-n", "30", "127.0.0.1"]);
            command
        } else {
            let mut command = Command::new("sleep");
            command.arg("30");
            command
        };
        let started = Instant::now();
        let error = run_tool(
            command,
            Keep::Stdout,
            Load::Normal,
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn background_tools_run_at_lower_priority() {
        // Field 19 of stat is the nice value; the pause lets the parent set it first.
        let nice = |load| {
            let mut command = Command::new("sh");
            command.args(["-c", "sleep 0.2; cut -d' ' -f19 /proc/$$/stat"]);
            let (_, output) =
                run_tool(command, Keep::Stdout, load, Duration::from_secs(5)).unwrap();
            String::from_utf8(output).unwrap().trim().to_owned()
        };
        assert_eq!(nice(Load::Normal), "0");
        assert_eq!(nice(Load::Background), "10");
    }

    #[cfg(windows)]
    #[test]
    fn children_of_slow_tools_are_killed_too() {
        let mut command = Command::new("cmd");
        command
            .args(["/c", "ping -n 30 127.0.0.1"])
            .stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let started = Instant::now();
        // Long enough for cmd to have started ping.
        wait_or_kill(&mut child, Duration::from_secs(1)).unwrap_err();
        // Ends only when no process holds the other side any more.
        stdout.read_to_end(&mut Vec::new()).unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
