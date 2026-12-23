//! The app's icons: strokes on a 16x16 grid, embedded as SVG and tinted when drawn.

use std::{borrow::Cow, f64::consts::PI, fmt::Write as _};

use gpui_kit::{AssetSource, Result, SharedString, assets::Assets, component::Icon as KitIcon};

/// Path of the app icon in [`AppAssets`].
pub const APP_ICON: &str = "librand/app.svg";
const APP_ICON_SVG: &[u8] = include_bytes!("../assets/icon.svg");
const PREFIX: &str = "librand/";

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
    ChevronLeft = "chevron-left": "<path d='M10 3.5L5.5 8 10 12.5'/>",
    ChevronRight = "chevron-right": "<path d='M6 3.5L10.5 8 6 12.5'/>",
    Close = "close": "<path d='M3.8 3.8L12.2 12.2M12.2 3.8L3.8 12.2'/>",
    External = "external": "<path d='M6.6 3.4L3.6 3.4 2.6 4.4 2.6 12.4 3.6 13.4 11.6 13.4 12.6 12.4 12.6 9.4M9.4 2.6L13.4 2.6 13.4 6.6M13.2 2.8L7.2 8.8'/>",
    History = "history": format!("<g transform='matrix(-1 0 0 1 16 0)'>{ARC_ARROW}</g><path d='M8 5.2L8 8 10 9.4'/>"),
    More = "more": dots(&[(3.6, 8.0), (8.0, 8.0), (12.4, 8.0)], 1.25),
    Search = "search": "<circle cx='7' cy='7' r='4.7'/><path d='M10.6 10.6L14 14'/>",
    Settings = "settings": gear(),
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
        if !path.starts_with(PREFIX) {
            return Assets.load(path);
        }
        let icon = Icon::ALL.iter().find(|icon| icon.path() == path);
        Ok(icon.map(|icon| Cow::Owned(document(&icon.body()))))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::SvgRenderer;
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
        assert!(painted(APP_ICON) > 3000);
    }

    #[test]
    fn icons_of_the_component_library_are_still_served() {
        assert!(AppAssets.load("icons/check.svg").unwrap().is_some());
        assert!(AppAssets.load("librand/nothing.svg").unwrap().is_none());
    }
}
