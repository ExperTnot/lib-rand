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

/// `value` with six significant digits and no trailing zeros, like C's `%g`.
#[must_use]
pub fn float_general(value: f64) -> String {
    const DIGITS: i32 = 6;
    if !value.is_finite() {
        return float_repr(value);
    }
    let scientific = format!("{value:.5e}");
    let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..DIGITS).contains(&exponent) {
        let decimals = usize::try_from(DIGITS - 1 - exponent).unwrap_or(0);
        return trim_zeros(&format!("{value:.decimals$}")).to_owned();
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", trim_zeros(digits), exponent.abs())
}

fn trim_zeros(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// `value` rounded to four decimals.
#[must_use]
pub fn round4(value: f64) -> f64 {
    format!("{value:.4}").parse().unwrap_or(value)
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

/// Equality that ignores how a number is written: `6`, `6.0` and, for 0 and 1, booleans.
#[must_use]
pub fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same_value(a, b)))
        }
        (Value::Bool(_) | Value::Number(_), Value::Bool(_) | Value::Number(_)) => {
            a == b || numeric(a) == numeric(b)
        }
        _ => a == b,
    }
}

/// (float value, exact integer value) of a number or boolean.
fn numeric(value: &Value) -> (Option<f64>, Option<i128>) {
    let float = to_float(value);
    let exact = match value {
        Value::Bool(flag) => Some(i128::from(*flag)),
        Value::Number(n) => n
            .as_i64()
            .map(i128::from)
            .or_else(|| n.as_u64().map(i128::from)),
        _ => None,
    };
    let whole = float
        .filter(|f| f.fract() == 0.0)
        .and_then(|f| format!("{f:.0}").parse().ok());
    (float, exact.or(whole))
}

/// How [`to_json`] lays out a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonStyle {
    /// Two-space indentation, non-ASCII text as is (`settings.json`).
    Pretty,
    /// One line, non-ASCII text escaped (`history.json`).
    Ascii,
}

/// Serialises `value` exactly as the Python releases wrote it.
#[must_use]
pub fn to_json(value: &Value, style: JsonStyle) -> String {
    let mut out = String::new();
    write_value(&mut out, value, style, 0);
    out
}

fn write_value(out: &mut String, value: &Value, style: JsonStyle, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => match number.as_f64().filter(|_| number.is_f64()) {
            Some(float) => out.push_str(&float_repr(float)),
            None => out.push_str(&number.to_string()),
        },
        Value::String(text) => write_text(out, text, style),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                write_break(out, style, depth + 1, i);
                write_value(out, item, style, depth + 1);
            }
            write_end(out, style, depth, items.len());
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (i, (key, item)) in map.iter().enumerate() {
                write_break(out, style, depth + 1, i);
                write_text(out, key, style);
                out.push_str(": ");
                write_value(out, item, style, depth + 1);
            }
            write_end(out, style, depth, map.len());
            out.push('}');
        }
    }
}

fn write_break(out: &mut String, style: JsonStyle, depth: usize, index: usize) {
    match style {
        JsonStyle::Pretty => {
            out.push_str(if index > 0 { ",\n" } else { "\n" });
            out.push_str(&"  ".repeat(depth));
        }
        JsonStyle::Ascii if index > 0 => out.push_str(", "),
        JsonStyle::Ascii => {}
    }
}

fn write_end(out: &mut String, style: JsonStyle, depth: usize, count: usize) {
    if style == JsonStyle::Pretty && count > 0 {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
}

fn write_text(out: &mut String, text: &str, style: JsonStyle) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            '\0'..='\x1f' => push_escaped(out, c),
            _ if style == JsonStyle::Ascii => push_escaped(out, c),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn push_escaped(out: &mut String, c: char) {
    for unit in c.encode_utf16(&mut [0; 2]) {
        out.push_str(&format!("\\u{unit:04x}"));
    }
}
