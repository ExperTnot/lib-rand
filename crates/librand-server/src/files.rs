//! Sending files, whole or in parts.

use std::fs::{File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::num::IntErrorKind;
use std::ops::Range;
use std::path::Path;
use std::time::UNIX_EPOCH;

use axum::body::{Body, Bytes};
use axum::http::header::{
    ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_RANGE, LAST_MODIFIED,
    RANGE,
};
use axum::http::{HeaderMap, Method, StatusCode, response};
use axum::response::Response;
use futures_util::stream::try_unfold;

use crate::error::ApiError;

const CHUNK: usize = 256 * 1024;
/// The last time an HTTP date can express: the end of the year 9999.
const MAX_HTTP_TIME_S: u64 = 253_402_300_799;

/// The parts of a request that decide what is sent.
pub struct Wanted {
    pub method: Method,
    pub headers: HeaderMap,
}

/// Opens the file and prepares the answer. Touches the disk.
pub fn send(path: &Path, content_type: &str, wanted: &Wanted) -> Result<Response, ApiError> {
    let gone = || ApiError::missing("File is gone — rescan the library");
    // Looked at before it is opened: opening a pipe would wait for its writer.
    let meta = std::fs::metadata(path).map_err(|_| gone())?;
    if !meta.is_file() {
        return Err(gone());
    }
    let size = meta.len();
    let validators = Validators::of(&meta);
    let mut head = Response::builder()
        .header(ACCEPT_RANGES, "bytes")
        .header(ETAG, &validators.etag);
    if let Some(modified) = &validators.modified {
        head = head.header(LAST_MODIFIED, modified);
    }

    let header = |name| {
        wanted
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let selection = match header(RANGE) {
        Some(range) if header(IF_RANGE).is_none_or(|tag| validators.matches(tag)) => {
            select(range, size)
        }
        _ => Selection::Whole,
    };
    match selection {
        Selection::Whole => {
            let head = head.header(CONTENT_TYPE, content_type);
            finish(head, path, wanted, 0..size)
        }
        Selection::Part(part) => {
            let range = format!("bytes {}-{}/{size}", part.start, part.end - 1);
            let head = head
                .status(StatusCode::PARTIAL_CONTENT)
                .header(CONTENT_TYPE, content_type)
                .header(CONTENT_RANGE, range);
            finish(head, path, wanted, part)
        }
        Selection::Unsatisfiable => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(CONTENT_RANGE, format!("bytes */{size}"))
            .body(Body::empty())
            .map_err(broken),
        Selection::Malformed => Err(ApiError::bad("Malformed Range header")),
    }
}

fn finish(
    head: response::Builder,
    path: &Path,
    wanted: &Wanted,
    part: Range<u64>,
) -> Result<Response, ApiError> {
    let length = part.end - part.start;
    let body = if wanted.method == Method::HEAD || length == 0 {
        Body::empty()
    } else {
        Body::from_stream(try_unfold((File::open(path)?, part), next_chunk))
    };
    head.header(CONTENT_LENGTH, length)
        .body(body)
        .map_err(broken)
}

fn broken(error: axum::http::Error) -> ApiError {
    ApiError::Internal(error.into())
}

struct Validators {
    etag: String,
    modified: Option<String>,
}

impl Validators {
    fn of(meta: &Metadata) -> Self {
        let modified = meta.modified().ok();
        let age = modified.map(|time| match time.duration_since(UNIX_EPOCH) {
            Ok(after) => format!("{:x}", after.as_nanos()),
            Err(error) => format!("n{:x}", error.duration().as_nanos()),
        });
        let in_range = modified.filter(|time| {
            time.duration_since(UNIX_EPOCH)
                .is_ok_and(|time| time.as_secs() <= MAX_HTTP_TIME_S)
        });
        Self {
            etag: format!("\"{}-{:x}\"", age.unwrap_or_default(), meta.len()),
            modified: in_range.map(httpdate::fmt_http_date),
        }
    }

    /// Whether the file is still the one an `If-Range` header speaks of.
    fn matches(&self, tag: &str) -> bool {
        tag == self.etag || self.modified.as_deref() == Some(tag)
    }
}

#[derive(Debug, PartialEq)]
enum Selection {
    Whole,
    /// Not empty.
    Part(Range<u64>),
    Unsatisfiable,
    Malformed,
}

/// Reads a `Range` header for a file of `size` bytes. Who asks for several parts gets the
/// whole file, as the standard allows.
fn select(header: &str, size: u64) -> Selection {
    let Some((unit, part)) = header.split_once('=') else {
        return Selection::Malformed;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Selection::Malformed;
    }
    if part.contains(',') {
        return Selection::Whole;
    }
    match read_part(part, size) {
        Some(part) if part.start >= size => Selection::Unsatisfiable,
        Some(part) if !part.is_empty() => Selection::Part(part),
        _ => Selection::Malformed,
    }
}

fn read_part(part: &str, size: u64) -> Option<Range<u64>> {
    let (first, last) = part.split_once('-')?;
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        return Some(size.saturating_sub(position(last)?)..size);
    }
    let end = if last.is_empty() {
        size
    } else {
        position(last)?.saturating_add(1).min(size)
    };
    Some(position(first)?..end)
}

fn position(text: &str) -> Option<u64> {
    match text.parse() {
        Ok(number) => Some(number),
        Err(error) if *error.kind() == IntErrorKind::PosOverflow => Some(u64::MAX),
        Err(_) => None,
    }
}

/// The next bytes of `part`, and what is left of it.
async fn next_chunk(
    (file, part): (File, Range<u64>),
) -> io::Result<Option<(Bytes, (File, Range<u64>))>> {
    if part.is_empty() {
        return Ok(None);
    }
    let read = move || {
        let wanted = (part.end - part.start).min(CHUNK as u64);
        let mut data = Vec::with_capacity(usize::try_from(wanted).unwrap_or(CHUNK));
        (&file).seek(SeekFrom::Start(part.start))?;
        (&file).take(wanted).read_to_end(&mut data)?;
        if data.is_empty() {
            // Cut short since; the client notices the missing bytes.
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let rest = part.start + data.len() as u64..part.end;
        Ok(Some((data.into(), (file, rest))))
    };
    tokio::task::spawn_blocking(read).await?
}

/// `Content-Disposition` for a file name in any script.
#[must_use]
pub fn disposition(kind: &str, name: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-~".contains(&byte);
    if name.bytes().all(plain) {
        return format!("{kind}; filename=\"{name}\"");
    }
    let mut encoded = format!("{kind}; filename*=utf-8''");
    for byte in name.bytes() {
        if plain(byte) {
            encoded.push(byte.into());
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let one = |start, end| Selection::Part(start..end);
        for (header, expected) in [
            ("bytes=0-9", one(0, 10)),
            ("BYTES = 5 - ", one(5, 100)),
            ("bytes=-5", one(95, 100)),
            ("bytes=-500", one(0, 100)),
            ("bytes=90-99999999999999999999999", one(90, 100)),
            ("bytes=0-5,3-9,10-11", Selection::Whole),
            ("bytes=100-", Selection::Unsatisfiable),
            ("bytes=-0", Selection::Unsatisfiable),
            ("bytes=5-2", Selection::Malformed),
            ("bytes=", Selection::Malformed),
            ("bytes=5--7", Selection::Malformed),
            ("items=0-1", Selection::Malformed),
            ("bytes", Selection::Malformed),
        ] {
            assert_eq!(select(header, 100), expected, "{header}");
        }
        assert_eq!(select("bytes=0-", 0), Selection::Unsatisfiable);
    }

    #[test]
    fn names_in_headers() {
        assert_eq!(
            disposition("inline", "a-b_1.mp4"),
            "inline; filename=\"a-b_1.mp4\""
        );
        assert_eq!(
            disposition("attachment", "é \"\n.mp4"),
            "attachment; filename*=utf-8''%C3%A9%20%22%0A.mp4"
        );
    }
}
