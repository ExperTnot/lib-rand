//! The dark and light palettes (shared with the web app) and how they map onto the
//! component library's theme.

use gpui_kit::{
    App, Global, Hsla, Rgba, SharedString, Window, WindowAppearance,
    component::{Theme, ThemeMode, scroll::ScrollbarMode},
    px, rgb,
};

/// Text size of the whole interface.
pub const TEXT: f32 = 13.0;
/// The component library sets its normal text at 0.875 rem.
const REM: f32 = TEXT / 0.875;

macro_rules! palette {
    ($($name:ident: $dark:expr, $light:expr;)*) => {
        /// The colours of one theme.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Palette { $(pub $name: Hsla,)* }

        impl Palette {
            #[must_use]
            pub fn dark() -> Self { Self { $($name: color($dark),)* } }
            #[must_use]
            pub fn light() -> Self { Self { $($name: color($light),)* } }
        }
    };
}

fn color((hex, alpha): (u32, f32)) -> Hsla {
    Rgba {
        a: alpha,
        ..rgb(hex)
    }
    .into()
}

const fn solid(hex: u32) -> (u32, f32) {
    (hex, 1.0)
}

palette! {
    bg: solid(0x111216), solid(0xf3f4f7);
    bar: solid(0x17181d), solid(0xffffff);
    surface: solid(0x1c1e24), solid(0xffffff);
    card: solid(0x23262e), solid(0xe9ebf0);
    hover: solid(0x2a2d36), solid(0xeceef3);
    pressed: solid(0x202228), solid(0xe2e5ec);
    border: solid(0x2a2d35), solid(0xe0e3e9);
    border_strong: solid(0x3b3f4a), solid(0xc7ccd6);
    text: solid(0xe8e9ec), solid(0x1d2129);
    muted: solid(0xa2a7b3), solid(0x555c6b);
    faint: solid(0x8a90a0), solid(0x6c7381);
    accent: solid(0x6a9dff), solid(0x2459d8);
    accent_hover: solid(0x82adff), solid(0x2f66e6);
    accent_press: solid(0x5a8cf0), solid(0x1f4fc4);
    accent_soft: (0x6a9dff, 0.16), (0x2459d8, 0.11);
    on_accent: solid(0xffffff), solid(0xffffff);
    accent_fill: solid(0x2f66d6), solid(0x2459d8);
    accent_fill_hover: solid(0x3a73e6), solid(0x2f66e6);
    accent_fill_press: solid(0x2858bd), solid(0x1f4fc4);
    danger: solid(0xff7b7b), solid(0xc03a3a);
    warning: solid(0xf0b44c), solid(0x9c6a0a);
    success: solid(0x4cc38a), solid(0x1f8755);
}

impl Global for Palette {}

/// The palette of the current theme.
#[must_use]
pub fn palette(cx: &App) -> Palette {
    cx.try_global::<Palette>()
        .copied()
        .unwrap_or_else(Palette::dark)
}

/// The user's choice of the theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::System, Self::Dark, Self::Light];

    /// The value stored in the settings.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Same as the device",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .unwrap_or_default()
    }
}

fn font_family(cx: &App) -> Option<SharedString> {
    if !cfg!(windows) {
        return None;
    }
    let installed = cx.text_system().all_font_names();
    ["Segoe UI Variable Text", "Segoe UI"]
        .into_iter()
        .find(|family| installed.iter().any(|name| name == family))
        .map(Into::into)
}

/// Shows the chosen theme in every window, title bars included. `System` follows the
/// system; call this again when a window reports a new appearance.
pub fn apply(choice: ThemeChoice, cx: &mut App) {
    let forced = match choice {
        ThemeChoice::System => None,
        ThemeChoice::Dark => Some(WindowAppearance::Dark),
        ThemeChoice::Light => Some(WindowAppearance::Light),
    };
    cx.set_window_appearance(forced);
    let mode = match forced.unwrap_or_else(|| cx.window_appearance()) {
        WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
    };
    apply_mode(mode, cx);
}

/// The live follow-up to [`apply`] for `System`: takes the appearance of `window`.
pub fn follow_window(window: &Window, cx: &mut App) {
    let mode = ThemeMode::from(window.appearance());
    if Theme::global(cx).mode != mode {
        tracing::info!(mode = mode.name(), "The system theme changed");
        apply_mode(mode, cx);
    }
}

fn apply_mode(mode: ThemeMode, cx: &mut App) {
    let palette = if mode.is_dark() {
        Palette::dark()
    } else {
        Palette::light()
    };
    cx.set_global(palette);
    let family = font_family(cx);
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        if let Some(family) = family {
            theme.font_family = family;
        }
        theme.font_size = px(REM);
        theme.radius = px(6.0);
        theme.radius_lg = px(8.0);
        theme.focus_ring = true;
        theme.scrollbar_mode = ScrollbarMode::Always;
        paint(theme, &palette);
    });
    cx.refresh_windows();
}

fn paint(theme: &mut Theme, p: &Palette) {
    let c = &mut theme.colors;
    c.background = p.bg;
    c.foreground = p.text;
    c.muted = p.card;
    c.muted_foreground = p.faint;
    c.border = p.border;
    c.input = p.border_strong;
    c.ring = p.accent;
    c.caret = p.text;
    c.selection = p.accent.opacity(0.4);
    c.primary = p.accent;
    c.primary_hover = p.accent_hover;
    c.primary_active = p.accent_press;
    c.primary_foreground = p.on_accent;
    c.secondary = p.surface;
    c.secondary_hover = p.hover;
    c.secondary_active = p.pressed;
    c.secondary_foreground = p.text;
    c.accent = p.hover;
    c.accent_foreground = p.text;
    c.danger = p.danger;
    c.warning = p.warning;
    c.success = p.success;
    c.popover = p.surface;
    c.popover_foreground = p.text;
    c.list = p.surface;
    c.list_hover = p.hover;
    c.list_active = p.accent_soft;
    c.list_active_border = p.accent;
    c.scrollbar = p.bg.opacity(0.0);
    c.scrollbar_thumb = p.border_strong;
    c.scrollbar_thumb_hover = p.faint;
    c.slider_bar = p.accent;
    c.slider_thumb = p.accent;
    c.overlay = gpui_kit::black().opacity(0.45);
    c.button = p.surface;
    c.button_hover = p.hover;
    c.button_active = p.pressed;
    c.button_foreground = p.text;
    c.button_primary = p.accent_fill;
    c.button_primary_hover = p.accent_fill_hover;
    c.button_primary_active = p.accent_fill_press;
    c.button_primary_foreground = p.on_accent;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_round_trip_through_the_settings() {
        for choice in ThemeChoice::ALL {
            assert_eq!(ThemeChoice::from_key(choice.key()), choice);
        }
        assert_eq!(ThemeChoice::from_key("blue"), ThemeChoice::System);
    }

    #[gpui_kit::test]
    fn a_choice_sets_the_palette_and_the_component_theme(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            apply(ThemeChoice::Light, cx);
            assert_eq!(palette(cx), Palette::light());
            assert_eq!(Theme::global(cx).colors.background, Palette::light().bg);
            assert!(!Theme::global(cx).is_dark());
            apply(ThemeChoice::Dark, cx);
            assert_eq!(palette(cx), Palette::dark());
            assert!(Theme::global(cx).is_dark());
        });
    }
}
