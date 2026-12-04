use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui::{Hsla, Pixels, WindowAppearance, rgb};
use stateforge::settings::ThemeMode;

static THEME_MODE: AtomicU8 = AtomicU8::new(0);
static SYSTEM_IS_LIGHT: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
pub const MONO_FONT: &str = "Menlo";
#[cfg(target_os = "windows")]
pub const MONO_FONT: &str = "Consolas";
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub const MONO_FONT: &str = "DejaVu Sans Mono";

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg_app: u32,
    pub bg_panel: u32,
    pub bg_canvas: u32,
    pub bg_elevated: u32,
    pub bg_input: u32,
    pub border_subtle: u32,
    pub border_strong: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent_blue: u32,
    pub accent_active: u32,
    pub accent_fired: u32,
    pub accent_parallel: u32,
    pub accent_success: u32,
    pub accent_warning: u32,
    pub accent_danger: u32,
    pub state_fill: u32,
    pub state_header_fill: u32,
    pub state_active_fill: u32,
    pub state_active_header: u32,
    pub breakpoint_red: u32,
}

impl ThemePalette {
    pub const fn dark() -> Self {
        Self {
            bg_app: 0x0b0f17,
            bg_panel: 0x111827,
            bg_canvas: 0x0d131f,
            bg_elevated: 0x1a2234,
            bg_input: 0x090d14,
            border_subtle: 0x232e42,
            border_strong: 0x364663,
            text_primary: 0xe5e7eb,
            text_secondary: 0x9ca3af,
            text_muted: 0x6b7280,
            accent_blue: 0x38bdf8,
            accent_active: 0x0ea5e9,
            accent_fired: 0xf59e0b,
            accent_parallel: 0xa78bfa,
            accent_success: 0x22c55e,
            accent_warning: 0xfbbf24,
            accent_danger: 0xef4444,
            state_fill: 0x151e2e,
            state_header_fill: 0x1d283d,
            state_active_fill: 0x0c2d48,
            state_active_header: 0x104368,
            breakpoint_red: 0xef4444,
        }
    }

    pub const fn light() -> Self {
        Self {
            bg_app: 0xf3f5f9,
            bg_panel: 0xffffff,
            bg_canvas: 0xf8fafc,
            bg_elevated: 0xe9eef5,
            bg_input: 0xffffff,
            border_subtle: 0xd5dce6,
            border_strong: 0x94a3b8,
            text_primary: 0x0f172a,
            text_secondary: 0x475569,
            text_muted: 0x64748b,
            accent_blue: 0x0284c7,
            accent_active: 0x0369a1,
            accent_fired: 0xd97706,
            accent_parallel: 0x7c3aed,
            accent_success: 0x16a34a,
            accent_warning: 0xd97706,
            accent_danger: 0xdc2626,
            state_fill: 0xffffff,
            state_header_fill: 0xe2e8f0,
            state_active_fill: 0xe0f2fe,
            state_active_header: 0xbae6fd,
            breakpoint_red: 0xdc2626,
        }
    }

    pub const fn tokyo_night() -> Self {
        Self {
            bg_app: 0x16161e,
            bg_panel: 0x1a1b26,
            bg_canvas: 0x181924,
            bg_elevated: 0x24283b,
            bg_input: 0x13141c,
            border_subtle: 0x292e42,
            border_strong: 0x414868,
            text_primary: 0xc0caf5,
            text_secondary: 0x9aa5ce,
            text_muted: 0x565f89,
            accent_blue: 0x7aa2f7,
            accent_active: 0x2ac3de,
            accent_fired: 0xff9e64,
            accent_parallel: 0xbb9af7,
            accent_success: 0x9ece6a,
            accent_warning: 0xe0af68,
            accent_danger: 0xf7768e,
            state_fill: 0x1f2335,
            state_header_fill: 0x292e42,
            state_active_fill: 0x1e2d4a,
            state_active_header: 0x283c63,
            breakpoint_red: 0xf7768e,
        }
    }

    pub const fn catppuccin_mocha() -> Self {
        Self {
            bg_app: 0x181825,
            bg_panel: 0x1e1e2e,
            bg_canvas: 0x1b1b29,
            bg_elevated: 0x313244,
            bg_input: 0x11111b,
            border_subtle: 0x313244,
            border_strong: 0x585b70,
            text_primary: 0xcdd6f4,
            text_secondary: 0xa6adc8,
            text_muted: 0x6c7086,
            accent_blue: 0x89b4fa,
            accent_active: 0x74c7ec,
            accent_fired: 0xfab387,
            accent_parallel: 0xcba6f7,
            accent_success: 0xa6e3a1,
            accent_warning: 0xf9e2af,
            accent_danger: 0xf38ba8,
            state_fill: 0x242437,
            state_header_fill: 0x313244,
            state_active_fill: 0x22304a,
            state_active_header: 0x2c4063,
            breakpoint_red: 0xf38ba8,
        }
    }

    pub const fn catppuccin_latte() -> Self {
        Self {
            bg_app: 0xe6e9ef,
            bg_panel: 0xeff1f5,
            bg_canvas: 0xf4f6fa,
            bg_elevated: 0xdce0e8,
            bg_input: 0xffffff,
            border_subtle: 0xccd0da,
            border_strong: 0x9ca0b0,
            text_primary: 0x4c4f69,
            text_secondary: 0x5c5f77,
            text_muted: 0x7c7f93,
            accent_blue: 0x1e66f5,
            accent_active: 0x04a5e5,
            accent_fired: 0xfe640b,
            accent_parallel: 0x8839ef,
            accent_success: 0x40a02b,
            accent_warning: 0xdf8e1d,
            accent_danger: 0xd20f39,
            state_fill: 0xffffff,
            state_header_fill: 0xdce0e8,
            state_active_fill: 0xdbeafe,
            state_active_header: 0xbfdbfe,
            breakpoint_red: 0xd20f39,
        }
    }

    pub const fn dracula() -> Self {
        Self {
            bg_app: 0x21222c,
            bg_panel: 0x282a36,
            bg_canvas: 0x242631,
            bg_elevated: 0x343746,
            bg_input: 0x191a21,
            border_subtle: 0x44475a,
            border_strong: 0x6272a4,
            text_primary: 0xf8f8f2,
            text_secondary: 0xbcbcd4,
            text_muted: 0x6272a4,
            accent_blue: 0x8be9fd,
            accent_active: 0x50fa7b,
            accent_fired: 0xffb86c,
            accent_parallel: 0xbd93f9,
            accent_success: 0x50fa7b,
            accent_warning: 0xf1fa8c,
            accent_danger: 0xff5555,
            state_fill: 0x2d303e,
            state_header_fill: 0x3b3f51,
            state_active_fill: 0x263b47,
            state_active_header: 0x2f4d5c,
            breakpoint_red: 0xff5555,
        }
    }

    pub const fn nord() -> Self {
        Self {
            bg_app: 0x242933,
            bg_panel: 0x2e3440,
            bg_canvas: 0x292e39,
            bg_elevated: 0x3b4252,
            bg_input: 0x222730,
            border_subtle: 0x3b4252,
            border_strong: 0x4c566a,
            text_primary: 0xeceff4,
            text_secondary: 0xd8dee9,
            text_muted: 0x7b88a1,
            accent_blue: 0x88c0d0,
            accent_active: 0x81a1c1,
            accent_fired: 0xd08770,
            accent_parallel: 0xb48ead,
            accent_success: 0xa3be8c,
            accent_warning: 0xebcb8b,
            accent_danger: 0xbf616a,
            state_fill: 0x323946,
            state_header_fill: 0x3b4252,
            state_active_fill: 0x2b4052,
            state_active_header: 0x355066,
            breakpoint_red: 0xbf616a,
        }
    }

    pub const fn gruvbox_dark() -> Self {
        Self {
            bg_app: 0x1d2021,
            bg_panel: 0x282828,
            bg_canvas: 0x222222,
            bg_elevated: 0x3c3836,
            bg_input: 0x1b1d1e,
            border_subtle: 0x3c3836,
            border_strong: 0x504945,
            text_primary: 0xebdbb2,
            text_secondary: 0xd5c4a1,
            text_muted: 0x928374,
            accent_blue: 0x83a598,
            accent_active: 0x8ec07c,
            accent_fired: 0xfe8019,
            accent_parallel: 0xd3869b,
            accent_success: 0xb8bb26,
            accent_warning: 0xfabd2f,
            accent_danger: 0xfb4934,
            state_fill: 0x32302f,
            state_header_fill: 0x3c3836,
            state_active_fill: 0x2e3b36,
            state_active_header: 0x3b4f47,
            breakpoint_red: 0xfb4934,
        }
    }

    pub const fn solarized_light() -> Self {
        Self {
            bg_app: 0xeee8d5,
            bg_panel: 0xfdf6e3,
            bg_canvas: 0xfaf3e0,
            bg_elevated: 0xe6dfc9,
            bg_input: 0xffffff,
            border_subtle: 0xd9d2be,
            border_strong: 0x93a1a1,
            text_primary: 0x073642,
            text_secondary: 0x586e75,
            text_muted: 0x839496,
            accent_blue: 0x268bd2,
            accent_active: 0x2aa198,
            accent_fired: 0xcb4b16,
            accent_parallel: 0x6c71c4,
            accent_success: 0x859900,
            accent_warning: 0xb58900,
            accent_danger: 0xdc322f,
            state_fill: 0xfdf6e3,
            state_header_fill: 0xeee8d5,
            state_active_fill: 0xe0f0f8,
            state_active_header: 0xc6e2f2,
            breakpoint_red: 0xdc322f,
        }
    }
}

pub fn set_mode(mode: ThemeMode) {
    let v = match mode {
        ThemeMode::System => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Light => 2,
        ThemeMode::TokyoNight => 3,
        ThemeMode::CatppuccinMocha => 4,
        ThemeMode::CatppuccinLatte => 5,
        ThemeMode::Dracula => 6,
        ThemeMode::Nord => 7,
        ThemeMode::GruvboxDark => 8,
        ThemeMode::SolarizedLight => 9,
    };
    THEME_MODE.store(v, Ordering::Relaxed);
}

pub fn current_mode() -> ThemeMode {
    match THEME_MODE.load(Ordering::Relaxed) {
        1 => ThemeMode::Dark,
        2 => ThemeMode::Light,
        3 => ThemeMode::TokyoNight,
        4 => ThemeMode::CatppuccinMocha,
        5 => ThemeMode::CatppuccinLatte,
        6 => ThemeMode::Dracula,
        7 => ThemeMode::Nord,
        8 => ThemeMode::GruvboxDark,
        9 => ThemeMode::SolarizedLight,
        _ => ThemeMode::System,
    }
}

pub fn is_light_appearance(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Light | WindowAppearance::VibrantLight
    )
}

pub fn set_system_appearance(appearance: WindowAppearance) {
    SYSTEM_IS_LIGHT.store(is_light_appearance(appearance), Ordering::Relaxed);
}

pub fn resolve_is_light(mode: ThemeMode, system_is_light: bool) -> bool {
    match mode {
        ThemeMode::Light | ThemeMode::CatppuccinLatte | ThemeMode::SolarizedLight => true,
        ThemeMode::System => system_is_light,
        ThemeMode::Dark
        | ThemeMode::TokyoNight
        | ThemeMode::CatppuccinMocha
        | ThemeMode::Dracula
        | ThemeMode::Nord
        | ThemeMode::GruvboxDark => false,
    }
}

pub fn is_light() -> bool {
    resolve_is_light(current_mode(), SYSTEM_IS_LIGHT.load(Ordering::Relaxed))
}

pub fn palette_for(mode: ThemeMode) -> ThemePalette {
    match mode {
        ThemeMode::System => {
            if SYSTEM_IS_LIGHT.load(Ordering::Relaxed) {
                ThemePalette::light()
            } else {
                ThemePalette::dark()
            }
        }
        ThemeMode::Dark => ThemePalette::dark(),
        ThemeMode::Light => ThemePalette::light(),
        ThemeMode::TokyoNight => ThemePalette::tokyo_night(),
        ThemeMode::CatppuccinMocha => ThemePalette::catppuccin_mocha(),
        ThemeMode::CatppuccinLatte => ThemePalette::catppuccin_latte(),
        ThemeMode::Dracula => ThemePalette::dracula(),
        ThemeMode::Nord => ThemePalette::nord(),
        ThemeMode::GruvboxDark => ThemePalette::gruvbox_dark(),
        ThemeMode::SolarizedLight => ThemePalette::solarized_light(),
    }
}

pub fn palette() -> ThemePalette {
    palette_for(current_mode())
}

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn px_f(p: Pixels) -> f32 {
    f32::from(p)
}

pub fn hsla_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut col: Hsla = rgb(hex).into();
    col.a = alpha;
    col
}

pub const SCOPE_PALETTE: [u32; 6] = [
    0x38bdf8, // sky
    0xf59e0b, // amber
    0x22c55e, // emerald
    0xa78bfa, // violet
    0xf43f5e, // rose
    0x2dd4bf, // teal
];

pub fn scope_palette() -> [u32; 6] {
    if is_light() {
        [
            0x0284c7, // sky
            0xd97706, // amber
            0x15803d, // green
            0x7c3aed, // violet
            0xe11d48, // rose
            0x0f766e, // teal
        ]
    } else {
        SCOPE_PALETTE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_window_appearance_variants() {
        assert!(is_light_appearance(WindowAppearance::Light));
        assert!(is_light_appearance(WindowAppearance::VibrantLight));
        assert!(!is_light_appearance(WindowAppearance::Dark));
        assert!(!is_light_appearance(WindowAppearance::VibrantDark));
    }

    #[test]
    fn resolves_theme_mode_with_system_fallback() {
        assert!(!resolve_is_light(ThemeMode::Dark, false));
        assert!(!resolve_is_light(ThemeMode::Dark, true));
        assert!(resolve_is_light(ThemeMode::Light, false));
        assert!(resolve_is_light(ThemeMode::Light, true));
        assert!(!resolve_is_light(ThemeMode::System, false));
        assert!(resolve_is_light(ThemeMode::System, true));
        assert!(!resolve_is_light(ThemeMode::TokyoNight, true));
        assert!(!resolve_is_light(ThemeMode::CatppuccinMocha, true));
        assert!(resolve_is_light(ThemeMode::CatppuccinLatte, false));
        assert!(!resolve_is_light(ThemeMode::Dracula, true));
        assert!(!resolve_is_light(ThemeMode::Nord, true));
        assert!(!resolve_is_light(ThemeMode::GruvboxDark, true));
        assert!(resolve_is_light(ThemeMode::SolarizedLight, false));
    }

    #[test]
    fn all_theme_modes_roundtrip_and_produce_palettes() {
        for &mode in ThemeMode::ALL {
            set_mode(mode);
            assert_eq!(current_mode(), mode);
            let p = palette_for(mode);
            assert_ne!(p.bg_canvas, p.text_primary);
        }
        set_mode(ThemeMode::System);
    }
}
