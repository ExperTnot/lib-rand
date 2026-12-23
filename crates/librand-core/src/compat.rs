//! Text forms that existing data files depend on: normalised paths, case folding, float
//! and JSON formatting. Cache keys and database rows are compared byte for byte, so these
//! follow the conventions of the Python releases exactly.

use serde_json::Value;

/// The shortest text that reads back as `value`, as Python's `repr(float)` writes it.
#[must_use]
pub fn float_repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    let text = format!("{value:?}");
    let Some((digits, exponent)) = text.split_once('e') else {
        return text;
    };
    match exponent.strip_prefix('-') {
        Some(exponent) => format!("{digits}e-{exponent:0>2}"),
        None => format!("{digits}e+{exponent:0>2}"),
    }
}

/// `value` rounded to four decimals.
#[must_use]
pub fn round4(value: f64) -> f64 {
    (value * 1e4).round() / 1e4
}

/// Lower-case hex digits, as keys and tokens are written.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Splits a file name into stem and extension (with its dot). Leading dots belong to the
/// stem, so `.mp4` has no extension.
#[must_use]
pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if name[..dot].bytes().any(|b| b != b'.') => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Whether `c` separates search terms.
#[must_use]
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// The form in which this platform's paths are stored: no `.`, `..` or doubled separators.
#[must_use]
pub fn norm_path(path: &str) -> String {
    if cfg!(windows) {
        norm_path_windows(path)
    } else {
        norm_path_posix(path)
    }
}

/// The form in which this platform's paths are compared (lower case on Windows).
#[must_use]
pub fn norm_case(path: &str) -> String {
    if cfg!(windows) {
        norm_case_windows(path)
    } else {
        path.to_owned()
    }
}

#[must_use]
pub fn norm_path_posix(path: &str) -> String {
    let rest = path.trim_start_matches('/');
    let prefix = match path.len() - rest.len() {
        0 => "",
        2 => "//",
        _ => "/",
    };
    join_normalised("", prefix, rest, '/')
}

#[must_use]
pub fn norm_path_windows(path: &str) -> String {
    let path = path.replace('/', "\\");
    let (drive, root, rest) = split_root_windows(&path);
    join_normalised(drive, root, rest, '\\')
}

fn join_normalised(drive: &str, root: &str, rest: &str, sep: char) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split(sep) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            ".." if parts.is_empty() && !root.is_empty() => {}
            _ => parts.push(part),
        }
    }
    let mut out = format!("{drive}{root}");
    if out.is_empty() && parts.is_empty() {
        return ".".to_owned();
    }
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.push(sep);
        }
        out.push_str(part);
    }
    out
}

/// (drive or share, root separator, rest) of a path that only uses backslashes.
fn split_root_windows(path: &str) -> (&str, &str, &str) {
    const UNC: &str = "\\\\?\\UNC\\";
    if path.starts_with("\\\\") {
        let is_unc = path
            .get(..UNC.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(UNC));
        let start = if is_unc { UNC.len() } else { 2 };
        let share = path[start..].find('\\').map(|i| start + i + 1);
        let end = share.and_then(|from| path[from..].find('\\').map(|i| from + i));
        return match end {
            Some(end) => (&path[..end], &path[end..=end], &path[end + 1..]),
            None => (path, "", ""),
        };
    }
    if let Some(rest) = path.strip_prefix('\\') {
        return ("", &path[..1], rest);
    }
    let mut chars = path.char_indices();
    let colon = chars.nth(1).filter(|&(_, c)| c == ':').map(|(i, _)| i);
    match colon {
        Some(colon) => {
            let (drive, rest) = path.split_at(colon + 1);
            let root = usize::from(rest.starts_with('\\'));
            (drive, &rest[..root], &rest[root..])
        }
        None => ("", "", path),
    }
}

/// Letters that Unicode lowercases but Windows' file-name table leaves alone. No letter
/// inside one of these ranges is lowercased by Windows.
#[rustfmt::skip]
const WINDOWS_KEEPS: [(char, char); 18] = [
    ('\u{1c5}', '\u{1c5}'), ('\u{1c8}', '\u{1c8}'), ('\u{1cb}', '\u{1cb}'),
    ('\u{1f2}', '\u{1f2}'), ('\u{37f}', '\u{37f}'), ('\u{3f4}', '\u{3f4}'),
    ('\u{524}', '\u{52e}'), ('\u{10c7}', '\u{1cbf}'), ('\u{1e9e}', '\u{1e9e}'),
    ('\u{2126}', '\u{212b}'), ('\u{2c2f}', '\u{2c2f}'), ('\u{2c70}', '\u{2c70}'),
    ('\u{2c7e}', '\u{2c7f}'), ('\u{2ceb}', '\u{2cf2}'), ('\u{a660}', '\u{a660}'),
    ('\u{a698}', '\u{a69a}'), ('\u{a78d}', '\u{ab6d}'), ('\u{104b0}', '\u{1e921}'),
];

#[must_use]
pub fn norm_case_windows(path: &str) -> String {
    path.chars().map(windows_lower).collect()
}

fn windows_lower(c: char) -> char {
    if c == '/' {
        return '\\';
    }
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    if WINDOWS_KEEPS
        .iter()
        .any(|&(first, last)| (first..=last).contains(&c))
    {
        return c;
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

/// Whether a JSON value counts as set: not null, false, zero or empty.
#[must_use]
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// The value as a whole number: numbers lose their fraction, numeric text is read.
#[must_use]
pub fn to_int(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::Number(number) => number.as_i64().or_else(|| truncate(number.as_f64()?)),
        Value::String(text) => text.trim_matches(is_space).parse().ok(),
        _ => None,
    }
}

fn truncate(value: f64) -> Option<i64> {
    format!("{:.0}", value.trunc()).parse().ok()
}

/// The value as a float: numeric text is read.
#[must_use]
pub fn to_float(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim_matches(is_space).parse().ok(),
        _ => None,
    }
}

/// Equality that ignores how a number is written: `6` is `6.0`.
#[must_use]
pub fn same_value(a: &Value, b: &Value) -> bool {
    a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_and_texts_are_compared() {
        for (a, b, same) in [
            (json!([]), json!(["D:/Videos"]), false),
            (json!(""), json!("C:/ffmpeg.exe"), false),
            (json!("a"), json!("a"), true),
            (json!(["a"]), json!(["a"]), true),
            (json!(6), json!(6.0), true),
            (json!(6), json!(7), false),
            (json!(1), json!("1"), false),
            (json!(null), json!(""), false),
        ] {
            assert_eq!(same_value(&a, &b), same, "{a} {b}");
        }
    }
}
