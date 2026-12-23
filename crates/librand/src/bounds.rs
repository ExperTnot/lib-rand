//! Size and place of the window across restarts.

use gpui_kit::{App, Bounds, Pixels, Size, WindowBounds, point, px, size};
use librand_core::compat::to_float;
use serde_json::{Value, json};

/// Size of the window on the first start.
pub const USUAL: Size<Pixels> = Size {
    width: px(1180.0),
    height: px(760.0),
};
pub const SMALLEST: Size<Pixels> = Size {
    width: px(560.0),
    height: px(380.0),
};
/// This much of the title bar has to be on a screen, so that the window can be moved.
const GRIP: Size<Pixels> = Size {
    width: px(120.0),
    height: px(24.0),
};

/// The bounds as they are stored in the settings.
#[must_use]
pub fn to_setting(bounds: WindowBounds) -> Value {
    let state = match bounds {
        WindowBounds::Windowed(_) => "normal",
        WindowBounds::Maximized(_) => "maximized",
        WindowBounds::Fullscreen(_) => "fullscreen",
    };
    let bounds = bounds.get_bounds();
    let whole = |side: Pixels| f64::from(side).round();
    json!({
        "x": whole(bounds.origin.x),
        "y": whole(bounds.origin.y),
        "width": whole(bounds.size.width),
        "height": whole(bounds.size.height),
        "state": state,
    })
}

/// The stored bounds, unless they are damaged or not on any of the screens now.
#[must_use]
pub fn from_setting(stored: &Value, screens: &[Bounds<Pixels>]) -> Option<WindowBounds> {
    let side = |key: &str| {
        let side = stored.get(key).and_then(to_float)?;
        side.is_finite().then_some(px(side as f32))
    };
    let origin = point(side("x")?, side("y")?);
    let size = size(side("width")?, side("height")?).max(&SMALLEST);
    let bounds = Bounds::new(origin, size);
    let title_bar = Bounds::new(origin, gpui_kit::size(size.width, GRIP.height));
    let reachable = screens.iter().any(|screen| {
        let shown = screen.intersect(&title_bar).size;
        shown.width >= GRIP.width && shown.height >= GRIP.height
    });
    if !reachable {
        return None;
    }
    Some(match stored.get("state").and_then(Value::as_str) {
        Some("maximized") => WindowBounds::Maximized(bounds),
        Some("fullscreen") => WindowBounds::Fullscreen(bounds),
        _ => WindowBounds::Windowed(bounds),
    })
}

/// Where the window opens: where it was, else in the middle of the screen.
#[must_use]
pub fn restore(stored: Option<&Value>, cx: &App) -> WindowBounds {
    let screens: Vec<_> = cx.displays().iter().map(|screen| screen.bounds()).collect();
    stored
        .and_then(|stored| from_setting(stored, &screens))
        .unwrap_or_else(|| WindowBounds::centered(None, USUAL, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f32, width: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(0.0)), size(px(width), px(1080.0)))
    }

    #[test]
    fn bounds_round_trip() {
        let bounds = Bounds::new(point(px(-1200.0), px(40.0)), size(px(900.0), px(700.0)));
        let screens = [screen(0.0, 1920.0), screen(-1920.0, 1920.0)];
        for stored in [
            WindowBounds::Windowed(bounds),
            WindowBounds::Maximized(bounds),
        ] {
            assert_eq!(from_setting(&to_setting(stored), &screens), Some(stored));
        }
        // The second screen was unplugged.
        let stored = to_setting(WindowBounds::Windowed(bounds));
        assert_eq!(from_setting(&stored, &screens[..1]), None);
    }

    #[test]
    fn damaged_bounds_are_ignored() {
        let screens = [screen(0.0, 1920.0)];
        for stored in [
            json!(null),
            json!({"x": 1}),
            json!({"x": "a", "y": 0, "width": 1, "height": 1}),
        ] {
            assert_eq!(from_setting(&stored, &screens), None);
        }
        let tiny = json!({"x": 0, "y": 0, "width": 5, "height": 5});
        let bounds = from_setting(&tiny, &screens).unwrap().get_bounds();
        assert_eq!(bounds.size, SMALLEST);
    }
}
