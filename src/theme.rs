use crate::Preferences;
use gpui_kit::gpui;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceTheme {
    Light = 0,
    LightGray = 1,
    Gray = 2,
    Dark = 3,
    Blue = 4,
    Purple = 5,
    Auto = 6,
}

impl InterfaceTheme {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_uppercase().as_str() {
            "LIGHT" => Some(Self::Light),
            "LIGHTGRAY" => Some(Self::LightGray),
            "GRAY" => Some(Self::Gray),
            "DARK" => Some(Self::Dark),
            "BLUE" => Some(Self::Blue),
            "PURPLE" => Some(Self::Purple),
            "AUTO" => Some(Self::Auto),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::LightGray => "LightGray",
            Self::Gray => "Gray",
            Self::Dark => "Dark",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Auto => "Auto",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Light => Self::LightGray,
            Self::LightGray => Self::Gray,
            Self::Gray => Self::Dark,
            Self::Dark => Self::Blue,
            Self::Blue => Self::Purple,
            Self::Purple => Self::Auto,
            Self::Auto => Self::Light,
        }
    }

    pub fn is_dark(self) -> bool {
        match self {
            Self::Light | Self::LightGray => false,
            Self::Gray | Self::Dark | Self::Blue | Self::Purple => true,
            Self::Auto => UI_SYSTEM_DARK.load(Ordering::Relaxed),
        }
    }
}

pub fn set_system_dark(dark: bool) {
    UI_SYSTEM_DARK.store(dark, Ordering::Relaxed);
}

pub fn window_dark(appearance: gpui::WindowAppearance) -> bool {
    matches!(
        appearance,
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

static UI_THEME: AtomicU8 = AtomicU8::new(InterfaceTheme::Light as u8);
static UI_SYSTEM_DARK: AtomicBool = AtomicBool::new(false);

pub fn interface_theme() -> InterfaceTheme {
    match UI_THEME.load(Ordering::Relaxed) {
        1 => InterfaceTheme::LightGray,
        2 => InterfaceTheme::Gray,
        3 => InterfaceTheme::Dark,
        4 => InterfaceTheme::Blue,
        5 => InterfaceTheme::Purple,
        6 => InterfaceTheme::Auto,
        _ => InterfaceTheme::Light,
    }
}

pub fn effective_interface_theme() -> InterfaceTheme {
    if interface_theme() == InterfaceTheme::Auto {
        if UI_SYSTEM_DARK.load(Ordering::Relaxed) {
            InterfaceTheme::Gray
        } else {
            InterfaceTheme::Light
        }
    } else {
        interface_theme()
    }
}

pub fn set_interface_theme(theme: InterfaceTheme) {
    UI_THEME.store(theme as u8, Ordering::Relaxed);
}

pub fn preferences_interface_theme(preferences: &Preferences) -> InterfaceTheme {
    preferences
        .interface_theme
        .as_deref()
        .and_then(InterfaceTheme::from_name)
        .unwrap_or(if preferences.dark_mode.unwrap_or(false) {
            InterfaceTheme::Dark
        } else {
            InterfaceTheme::Light
        })
}

pub fn apply_component_theme(dark: bool, cx: &mut gpui::App) {
    gpui_component::Theme::change(
        if dark {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        },
        None,
        cx,
    );
}

fn color_luminance(color: u32) -> f32 {
    let red = ((color >> 16) & 0xff) as f32 / 255.0;
    let green = ((color >> 8) & 0xff) as f32 / 255.0;
    let blue = (color & 0xff) as f32 / 255.0;
    red * 0.2126 + green * 0.7152 + blue * 0.0722
}

fn mix_color(color: u32, target: u32, amount: f32) -> u32 {
    let mix = |shift: u32| {
        let component = ((color >> shift) & 0xff) as f32;
        let target_component = ((target >> shift) & 0xff) as f32;
        (component + (target_component - component) * amount).round() as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

pub fn th(light: u32, dark: u32) -> u32 {
    match effective_interface_theme() {
        InterfaceTheme::Light => light,
        InterfaceTheme::LightGray if color_luminance(light) > 0.55 => {
            mix_color(light, 0xe5e5e5, 0.32)
        }
        InterfaceTheme::LightGray => light,
        InterfaceTheme::Gray if color_luminance(dark) < 0.45 => mix_color(dark, 0x303134, 0.48),
        InterfaceTheme::Gray => dark,
        InterfaceTheme::Dark => dark,
        InterfaceTheme::Blue if color_luminance(dark) < 0.45 => mix_color(dark, 0x303342, 0.58),
        InterfaceTheme::Blue => dark,
        InterfaceTheme::Purple if color_luminance(dark) < 0.45 => mix_color(dark, 0x343141, 0.58),
        InterfaceTheme::Purple => dark,
        InterfaceTheme::Auto if UI_SYSTEM_DARK.load(Ordering::Relaxed) => dark,
        InterfaceTheme::Auto => light,
    }
}
