use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{Hsla, Pixels, rgb};
use stateforge::settings::ThemeMode;

static THEME_MODE: AtomicU8 = AtomicU8::new(0);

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
}

pub fn set_mode(mode: ThemeMode) {
    let v = match mode {
        ThemeMode::Dark => 0,
        ThemeMode::Light => 1,
    };
    THEME_MODE.store(v, Ordering::Relaxed);
}

pub fn current_mode() -> ThemeMode {
    if THEME_MODE.load(Ordering::Relaxed) == 1 {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

pub fn palette() -> ThemePalette {
    match current_mode() {
        ThemeMode::Dark => ThemePalette::dark(),
        ThemeMode::Light => ThemePalette::light(),
    }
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
    match current_mode() {
        ThemeMode::Dark => SCOPE_PALETTE,
        ThemeMode::Light => [
            0x0284c7, // sky
            0xd97706, // amber
            0x15803d, // green
            0x7c3aed, // violet
            0xe11d48, // rose
            0x0f766e, // teal
        ],
    }
}
