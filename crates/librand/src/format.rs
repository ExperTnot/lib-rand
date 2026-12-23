//! Small texts and numbers shown in the interface.

use librand_core::{MediaItem, compat};

/// `1234567` as `1,234,567`.
#[must_use]
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// `1 item`, `2,000 items`.
#[must_use]
pub fn items(number: u64) -> String {
    let noun = if number == 1 { "item" } else { "items" };
    format!("{} {noun}", thousands(number))
}

const UNITS: [&str; 3] = ["KB", "MB", "GB"];

/// A file size on a card, in units of 1000: `512 B`, `1.5 MB`, `120 MB`.
#[must_use]
pub fn file_size(bytes: i64) -> String {
    let bytes = bytes.max(0);
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut units = UNITS.into_iter().peekable();
    let mut unit = "KB";
    while let Some(name) = units.next() {
        unit = name;
        if value < 1000.0 || units.peek().is_none() {
            break;
        }
        value /= 1000.0;
    }
    if value < 100.0 {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

/// The size of the thumbnail cache, in units of 1024: `512 B`, `1.5 MB`.
#[must_use]
pub fn cache_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = "B";
    for name in UNITS {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = name;
    }
    format!("{value:.1} {unit}")
}

/// The file extension in capitals, without the dot; empty when there is none.
#[must_use]
pub fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let (_, extension) = compat::split_ext(name);
    extension.trim_start_matches('.').to_uppercase()
}

/// `MP4 · 1.5 MB`.
#[must_use]
pub fn card_meta(item: &MediaItem) -> String {
    let size = file_size(item.size);
    match extension(&item.path) {
        extension if extension.is_empty() => size,
        extension => format!("{extension} · {size}"),
    }
}

/// A stable hue in degrees for a path without a thumbnail (CRC-32 of the path).
#[must_use]
pub fn path_hue(path: &str) -> u32 {
    let mut crc = u32::MAX;
    for byte in path.bytes() {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc % 360
}

/// Library folders, used to show where in the library a file is.
#[derive(Debug, Clone, Default)]
pub struct Roots {
    /// Each folder: normalised for comparing, and as shown. Longest first.
    roots: Vec<(String, String)>,
}

impl Roots {
    #[must_use]
    pub fn new(folders: &[String]) -> Self {
        let mut roots: Vec<_> = folders
            .iter()
            .map(|folder| {
                let folder = compat::norm_path(folder);
                (compat::norm_case(&folder), folder)
            })
            .collect();
        roots.sort_by_key(|(key, _)| std::cmp::Reverse(key.chars().count()));
        Self { roots }
    }

    /// The folder of `path` relative to its library folder, or the library folder's own
    /// name for files directly in it.
    #[must_use]
    pub fn folder_of(&self, path: &str) -> String {
        const SEPARATORS: [char; 2] = ['/', '\\'];
        let path = compat::norm_path(path);
        let folder = match path.rfind(SEPARATORS) {
            // The separator of a top folder ("C:\", "/") belongs to its name.
            Some(at) if at == 0 || path[..at].ends_with(':') => &path[..=at],
            Some(at) => &path[..at],
            None => "",
        };
        let key = compat::norm_case(folder);
        for (root_key, root) in &self.roots {
            let bare = root_key.trim_end_matches(SEPARATORS);
            let inside = key == *root_key
                || key
                    .strip_prefix(bare)
                    .is_some_and(|rest| rest.starts_with(SEPARATORS));
            if !inside {
                continue;
            }
            let skip = root.trim_end_matches(SEPARATORS).chars().count();
            let relative: String = folder.chars().skip(skip).collect();
            let relative = relative.trim_start_matches(SEPARATORS);
            if !relative.is_empty() {
                return relative.to_owned();
            }
            let bare = root.trim_end_matches(SEPARATORS);
            return match bare.rsplit(SEPARATORS).next() {
                Some(name) if !name.is_empty() && !name.ends_with(':') => name.to_owned(),
                _ => root.clone(),
            };
        }
        folder.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_get_thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(12_345_678), "12,345,678");
        assert_eq!(items(1), "1 item");
        assert_eq!(items(1200), "1,200 items");
    }

    #[test]
    fn sizes_match_the_python_app() {
        // Values from librand.ui.media_card.human_size.
        for (bytes, text) in [
            (-5, "0 B"),
            (999, "999 B"),
            (1000, "1.0 KB"),
            (99_940, "99.9 KB"),
            (123_456, "123 KB"),
            (999_999, "1000 KB"),
            (1_500_000, "1.5 MB"),
            (2_345_000_000, "2.3 GB"),
            (5_000_000_000_000, "5000 GB"),
        ] {
            assert_eq!(file_size(bytes), text);
        }
        assert_eq!(cache_size(1023), "1023 B");
        assert_eq!(cache_size(1536), "1.5 KB");
        assert_eq!(cache_size(3 << 30), "3.0 GB");
    }

    #[test]
    fn extensions_come_from_the_file_name() {
        assert_eq!(extension("/a.b/c"), "");
        assert_eq!(extension("/x/clip.mp4"), "MP4");
        assert_eq!(extension(r"C:\x\.hidden"), "");
    }

    #[test]
    fn hues_are_the_crc_of_the_path() {
        // zlib.crc32(b"123456789") == 0xCBF43926
        assert_eq!(path_hue("123456789"), 0xCBF4_3926 % 360);
    }

    #[cfg(windows)]
    #[test]
    fn folders_are_shown_relative_to_their_library_folder() {
        let roots = Roots::new(&[r"D:\Media".into(), r"D:\Media\Clips\".into(), r"E:\".into()]);
        assert_eq!(roots.folder_of(r"d:\media\Trips\2023\a.mp4"), r"Trips\2023");
        assert_eq!(roots.folder_of(r"D:\Media\a.mp4"), "Media");
        assert_eq!(roots.folder_of(r"D:\Media\Clips\x\a.mp4"), "x");
        assert_eq!(roots.folder_of(r"D:\Media\Clips\a.mp4"), "Clips");
        assert_eq!(roots.folder_of(r"D:\MediaOther\a.mp4"), r"D:\MediaOther");
        assert_eq!(roots.folder_of(r"E:\a.mp4"), r"E:\");
        assert_eq!(roots.folder_of(r"E:\x\a.mp4"), "x");
    }

    #[cfg(not(windows))]
    #[test]
    fn folders_are_shown_relative_to_their_library_folder() {
        let roots = Roots::new(&["/media".into(), "/media/Clips/".into()]);
        assert_eq!(roots.folder_of("/media/Trips/2023/a.mp4"), "Trips/2023");
        assert_eq!(roots.folder_of("/media/a.mp4"), "media");
        assert_eq!(roots.folder_of("/media/Clips/a.mp4"), "Clips");
        assert_eq!(roots.folder_of("/other/a.mp4"), "/other");
    }
}
