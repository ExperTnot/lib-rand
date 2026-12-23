//! Sending files, whole or in parts.

use std::collections::VecDeque;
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
use rand::RngExt;

use crate::error::ApiError;

const CHUNK: usize = 256 * 1024;
/// A request for more parts than this gets the whole file.
const MAX_RANGES: usize = 100;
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
            finish(head, path, wanted, [Piece::Part(0..size)].into())
        }
        Selection::Parts(parts) => match <[_; 1]>::try_from(parts) {
            Ok([part]) => {
                let head = head
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(CONTENT_TYPE, content_type)
                    .header(CONTENT_RANGE, content_range(&part, size));
                finish(head, path, wanted, [Piece::Part(part)].into())
            }
            Err(parts) => {
                let boundary = format!("{:032x}", rand::rng().random::<u128>());
                let head = head.status(StatusCode::PARTIAL_CONTENT).header(
                    CONTENT_TYPE,
                    format!("multipart/byteranges; boundary={boundary}"),
                );
                let pieces = multipart(parts, &boundary, content_type, size);
                finish(head, path, wanted, pieces)
            }
        },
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
    pieces: VecDeque<Piece>,
) -> Result<Response, ApiError> {
    let length: u64 = pieces.iter().map(Piece::len).sum();
    let body = if wanted.method == Method::HEAD || length == 0 {
        Body::empty()
    } else {
        let content = Content {
            file: File::open(path)?,
            pieces,
        };
        Body::from_stream(try_unfold(content, Content::next))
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
    /// In ascending order, neither empty nor overlapping.
    Parts(Vec<Range<u64>>),
    Unsatisfiable,
    Malformed,
}

/// Reads a `Range` header for a file of `size` bytes. Like the Python server, it leaves
/// out parts it cannot read and refuses the header when nothing is left.
fn select(header: &str, size: u64) -> Selection {
    let Some((unit, list)) = header.split_once('=') else {
        return Selection::Malformed;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Selection::Malformed;
    }
    if list.split(',').count() > MAX_RANGES {
        return Selection::Whole;
    }
    let mut parts: Vec<_> = list
        .split(',')
        .filter_map(|part| read_part(part, size))
        .collect();
    if parts.is_empty() {
        return Selection::Malformed;
    }
    if parts.iter().any(|part| part.start >= size) {
        return Selection::Unsatisfiable;
    }
    if parts.iter().any(Range::is_empty) {
        return Selection::Malformed;
    }
    parts.sort_unstable_by_key(|part| (part.start, part.end));
    let mut merged: Vec<Range<u64>> = Vec::with_capacity(parts.len());
    for part in parts {
        match merged.last_mut() {
            Some(last) if part.start <= last.end => last.end = last.end.max(part.end),
            _ => merged.push(part),
        }
    }
    Selection::Parts(merged)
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

fn content_range(part: &Range<u64>, size: u64) -> String {
    format!("bytes {}-{}/{size}", part.start, part.end.saturating_sub(1))
}

fn multipart(
    parts: Vec<Range<u64>>,
    boundary: &str,
    content_type: &str,
    size: u64,
) -> VecDeque<Piece> {
    let mut pieces = VecDeque::with_capacity(parts.len() * 2 + 1);
    let mut line_end = "";
    for part in parts {
        let range = content_range(&part, size);
        pieces.push_back(Piece::Text(format!(
            "{line_end}--{boundary}\r\nContent-Type: {content_type}\r\nContent-Range: {range}\r\n\r\n"
        )));
        pieces.push_back(Piece::Part(part));
        line_end = "\r\n";
    }
    pieces.push_back(Piece::Text(format!("{line_end}--{boundary}--")));
    pieces
}

enum Piece {
    Text(String),
    /// Bytes of the file.
    Part(Range<u64>),
}

impl Piece {
    fn len(&self) -> u64 {
        match self {
            Self::Text(text) => text.len() as u64,
            Self::Part(part) => part.end - part.start,
        }
    }
}

/// What is left to send.
struct Content {
    file: File,
    pieces: VecDeque<Piece>,
}

impl Content {
    async fn next(self) -> io::Result<Option<(Bytes, Self)>> {
        tokio::task::spawn_blocking(move || self.read()).await?
    }

    fn read(mut self) -> io::Result<Option<(Bytes, Self)>> {
        match self.pieces.pop_front() {
            None => Ok(None),
            Some(Piece::Text(text)) => Ok(Some((text.into(), self))),
            Some(Piece::Part(part)) => {
                let wanted = (part.end - part.start).min(CHUNK as u64);
                let mut data =
                    Vec::with_capacity(CHUNK.min(usize::try_from(wanted).unwrap_or(CHUNK)));
                self.file.seek(SeekFrom::Start(part.start))?;
                (&self.file).take(wanted).read_to_end(&mut data)?;
                if data.is_empty() {
                    // Cut short since; the client notices the missing bytes.
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let rest = part.start + data.len() as u64..part.end;
                if !rest.is_empty() {
                    self.pieces.push_front(Piece::Part(rest));
                }
                Ok(Some((data.into(), self)))
            }
        }
    }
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
        let one = |start, end| Selection::Parts(vec![Range { start, end }]);
        for (header, expected) in [
            ("bytes=0-9", one(0, 10)),
            ("BYTES = 5 - ", one(5, 100)),
            ("bytes=-5", one(95, 100)),
            ("bytes=-500", one(0, 100)),
            ("bytes=90-99999999999999999999999", one(90, 100)),
            ("bytes=0-5,3-9,10-11", one(0, 12)),
            ("bytes=20-29,x,0-0", Selection::Parts(vec![0..1, 20..30])),
            ("bytes=100-", Selection::Unsatisfiable),
            ("bytes=0-1,200-", Selection::Unsatisfiable),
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
        let many = format!("bytes={}", ["0-1"; 101].join(","));
        assert_eq!(select(&many, 100), Selection::Whole);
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
