//! The app's icons: strokes on a 16x16 grid, embedded as SVG and tinted when drawn.

use std::{borrow::Cow, f64::consts::PI, fmt::Write as _};

use gpui_kit::{AssetSource, Result, SharedString, assets::Assets, component::Icon as KitIcon};

/// Path of the app icon in [`AppAssets`].
pub const APP_ICON: &str = "librand/app.svg";
const APP_ICON_SVG: &[u8] = include_bytes!("../assets/icon.svg");
const PREFIX: &str = "librand/";

const FOLDER: &str = "<path d='M1.8 4.2Q1.8 3 3 3L6 3 7.6 4.8 13 4.8Q14.2 4.8 14.2 6L14.2 11.8Q14.2 13 13 13L3 13Q1.8 13 1.8 11.8Z'/>";
const ARC_ARROW: &str =
    "<path d='M10.75 3.237A5.5 5.5 0 1 0 12.763 10.75M9.703 11.687L12.763 10.75 13.482 13.868'/>";

macro_rules! icons {
    ($($(#[$doc:meta])* $variant:ident = $name:literal: $body:expr,)*) => {
        /// An icon of the app.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($(#[$doc])* $variant,)* }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// Where [`AppAssets`] serves the icon.
            #[must_use]
            pub fn path(self) -> &'static str {
                match self { $(Self::$variant => concat!("librand/", $name, ".svg"),)* }
            }

            fn body(self) -> Cow<'static, str> {
                match self { $(Self::$variant => $body.into(),)* }
            }
        }
    };
}

icons! {
    Audio = "audio": "<path d='M7.2 11.2V2.8C8.5 5.4 12.2 4.8 12.2 8.2'/><ellipse cx='5' cy='11.4' rx='2.4' ry='1.8' transform='rotate(-20 5 11.4)' fill='#000'/>",
    Case = "case": "<path d='M1.3 12.5L5.3 3.3 9.3 12.5M2.9 9.6H7.7M13.6 8.4V12.5'/><circle cx='11.6' cy='10.4' r='2'/>",
    Check = "check": "<path d='M3 8.4L6.6 12 13 4.4'/>",
    ChevronDown = "chevron-down": "<path d='M3.5 6L8 10.5 12.5 6'/>",
    ChevronLeft = "chevron-left": "<path d='M10 3.5L5.5 8 10 12.5'/>",
    ChevronRight = "chevron-right": "<path d='M6 3.5L10.5 8 6 12.5'/>",
    ChevronUp = "chevron-up": "<path d='M3.5 10L8 5.5 12.5 10'/>",
    Close = "close": "<path d='M3.8 3.8L12.2 12.2M12.2 3.8L3.8 12.2'/>",
    Copy = "copy": "<rect x='5.6' y='5.6' width='8' height='8' rx='2'/><path d='M3.8 10.4L3.2 10.4 2.4 9.6 2.4 3.4 3.4 2.4 9.6 2.4 10.4 3.2 10.4 3.8'/>",
    Dice = "dice": format!("<rect x='2' y='2' width='12' height='12' rx='3'/>{}", dots(&[(5.4, 5.4), (10.6, 5.4), (8.0, 8.0), (5.4, 10.6), (10.6, 10.6)], 1.0)),
    /// The chosen entry of a menu.
    Dot = "dot": dots(&[(8.0, 8.0)], 3.0),
    External = "external": "<path d='M6.6 3.4L3.6 3.4 2.6 4.4 2.6 12.4 3.6 13.4 11.6 13.4 12.6 12.4 12.6 9.4M9.4 2.6L13.4 2.6 13.4 6.6M13.2 2.8L7.2 8.8'/>",
    Feed = "feed": "<rect x='2.2' y='2.2' width='5.2' height='7' rx='1.2'/><rect x='2.2' y='11.2' width='5.2' height='2.6' rx='1.2'/><rect x='8.6' y='2.2' width='5.2' height='3.6' rx='1.2'/><rect x='8.6' y='7.8' width='5.2' height='6' rx='1.2'/>",
    Folder = "folder": FOLDER,
    FolderPlus = "folder-plus": format!("{FOLDER}<path d='M8 7.2V10.8M6.2 9H9.8'/>"),
    Grid = "grid": "<rect x='2.2' y='2.2' width='4.8' height='4.8' rx='1.2'/><rect x='2.2' y='9' width='4.8' height='4.8' rx='1.2'/><rect x='9' y='2.2' width='4.8' height='4.8' rx='1.2'/><rect x='9' y='9' width='4.8' height='4.8' rx='1.2'/>",
    History = "history": format!("<g transform='matrix(-1 0 0 1 16 0)'>{ARC_ARROW}</g><path d='M8 5.2L8 8 10 9.4'/>"),
    Image = "image": "<rect x='2' y='2.8' width='12' height='10.4' rx='2'/><circle cx='5.7' cy='6.2' r='1.2'/><path d='M2.4 11.6L6.2 8.4 8.6 10.4 10.4 8.6 13.6 11.6'/>",
    Info = "info": format!("<circle cx='8' cy='8' r='6.2'/><path d='M8 7.4V11'/>{}", dots(&[(8.0, 5.1)], 0.55)),
    Keyboard = "keyboard": format!("<rect x='1.6' y='3.8' width='12.8' height='8.6' rx='2'/>{}<path d='M5.2 10.6H10.8'/>", dots(&[(4.4, 6.6), (6.9, 6.6), (9.4, 6.6), (11.9, 6.6), (5.6, 8.8), (8.1, 8.8), (10.6, 8.8)], 0.45)),
    More = "more": dots(&[(3.6, 8.0), (8.0, 8.0), (12.4, 8.0)], 1.25),
    Play = "play": "<path d='M5 3.4L12.2 8 5 12.6Z' fill='#000'/>",
    Refresh = "refresh": ARC_ARROW,
    Search = "search": "<circle cx='7' cy='7' r='4.7'/><path d='M10.6 10.6L14 14'/>",
    Settings = "settings": gear(),
    Sliders = "sliders": format!("<path d='M2 4H14M2 8H14M2 12H14'/>{}", dots(&[(10.5, 4.0), (5.5, 8.0), (11.0, 12.0)], 1.9)),
    Trash = "trash": "<path d='M2.5 4.2H13.5M6 4.2L6 2.6 10 2.6 10 4.2M3.9 4.2L4.6 13.2 11.4 13.2 12.1 4.2M6.7 6.8V10.6M9.3 6.8V10.6'/>",
    Video = "video": "<rect x='2' y='3' width='12' height='10' rx='2'/><path d='M5.6 3V13M10.4 3V13M2 6.2H5.6M10.4 6.2H14M2 9.8H5.6M10.4 9.8H14'/>",
    Warning = "warning": format!("<path d='M8 2.4L14.2 13 1.8 13ZM8 6.6V9.6'/>{}", dots(&[(8.0, 11.3)], 0.55)),
}

fn dots(centres: &[(f64, f64)], radius: f64) -> String {
    let mut body = String::new();
    for (x, y) in centres {
        // Writing to a String cannot fail.
        let _ = write!(
            body,
            "<circle cx='{x}' cy='{y}' r='{radius}' fill='#000' stroke='none'/>"
        );
    }
    body
}

fn gear() -> String {
    const TEETH: u32 = 8;
    let half = PI / f64::from(TEETH);
    let mut points = String::new();
    for tooth in 0..TEETH {
        let middle = 2.0 * half * f64::from(tooth);
        for (turn, radius) in [(-0.75, 5.2), (-0.4, 6.9), (0.4, 6.9), (0.75, 5.2)] {
            let (sin, cos) = (middle + half * turn).sin_cos();
            let _ = write!(
                points,
                "{:.3},{:.3} ",
                8.0 + radius * cos,
                8.0 + radius * sin
            );
        }
    }
    format!("<polygon points='{points}'/><circle cx='8' cy='8' r='2.2'/>")
}

fn document(body: &str) -> Vec<u8> {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16' width='16' height='16' \
         fill='none' stroke='#000' stroke-width='1.6' stroke-linecap='round' \
         stroke-linejoin='round'>{body}</svg>"
    )
    .into_bytes()
}

/// Path of a small picture of a `rows` x `cols` grid, for the layout menu.
#[must_use]
pub fn layout_icon(rows: u32, cols: u32) -> SharedString {
    format!("{PREFIX}layout-{rows}x{cols}.svg").into()
}

fn layout_svg(shape: &str) -> Option<Vec<u8>> {
    let (rows, cols) = shape.split_once('x')?;
    let (rows, cols): (u32, u32) = (rows.parse().ok()?, cols.parse().ok()?);
    if rows == 0 || cols == 0 {
        return None;
    }
    let (x, y, width, height) = if cols >= rows {
        (1.0, 2.5, 14.0, 11.0)
    } else {
        (2.5, 1.0, 11.0, 14.0)
    };
    let cell_w = (width - f64::from(cols - 1)) / f64::from(cols);
    let cell_h = (height - f64::from(rows - 1)) / f64::from(rows);
    let mut body = String::from("<g fill='#000' stroke='none'>");
    for row in 0..rows {
        for col in 0..cols {
            let _ = write!(
                body,
                "<rect x='{:.3}' y='{:.3}' width='{cell_w:.3}' height='{cell_h:.3}' rx='0.8'/>",
                x + f64::from(col) * (cell_w + 1.0),
                y + f64::from(row) * (cell_h + 1.0),
            );
        }
    }
    body.push_str("</g>");
    Some(document(&body))
}

impl From<Icon> for KitIcon {
    fn from(icon: Icon) -> Self {
        Self::empty().path(icon.path())
    }
}

/// The app's own icons on top of the component library's.
#[derive(Debug, Clone, Copy)]
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON {
            return Ok(Some(Cow::Borrowed(APP_ICON_SVG)));
        }
        let Some(name) = path.strip_prefix(PREFIX) else {
            return Assets.load(path);
        };
        let layout = name
            .strip_prefix("layout-")
            .and_then(|name| layout_svg(name.strip_suffix(".svg")?));
        let icon = || {
            let icon = Icon::ALL.iter().find(|icon| icon.path() == path)?;
            Some(document(&icon.body()))
        };
        Ok(layout.or_else(icon).map(Cow::Owned))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::SvgRenderer;
    use librand_core::constants::GRID_PRESETS;
    use std::sync::Arc;

    /// Renders the asset and returns how many of its pixels are not empty.
    fn painted(path: &str) -> usize {
        let svg = AppAssets.load(path).unwrap().unwrap();
        let image = SvgRenderer::new(Arc::new(AppAssets))
            .render_single_frame(&svg, 1.0)
            .unwrap();
        let pixels = image.as_bytes(0).unwrap();
        pixels.chunks(4).filter(|pixel| pixel[3] > 0).count()
    }

    #[test]
    fn every_icon_draws_something() {
        for icon in Icon::ALL {
            assert!(painted(icon.path()) > 10, "{icon:?}");
        }
        for (rows, cols) in GRID_PRESETS {
            assert!(painted(&layout_icon(rows, cols)) > 50, "{rows}x{cols}");
        }
        assert!(painted(APP_ICON) > 3000);
    }

    #[test]
    fn icons_of_the_component_library_are_still_served() {
        assert!(AppAssets.load("icons/check.svg").unwrap().is_some());
        assert!(AppAssets.load("librand/nothing.svg").unwrap().is_none());
    }
}
