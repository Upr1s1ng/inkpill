#![allow(dead_code)]

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}

/// Same color with a different alpha.
pub fn with_alpha(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a, ..c }
}

/// Linear blend between two colors.
pub fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

// Island surface: true black so the top-edge notch melts into the bezel.
pub const BG_TOP: D2D1_COLOR_F = rgba(0, 0, 0, 1.0);
pub const BG_BOTTOM: D2D1_COLOR_F = rgba(6, 7, 14, 0.995);
pub const BG_MINIMAL: D2D1_COLOR_F = rgba(0, 0, 0, 1.0);
pub const BORDER_SPECULAR: D2D1_COLOR_F = rgba(200, 215, 255, 0.16);
pub const BORDER_SUBTLE: D2D1_COLOR_F = rgba(190, 205, 255, 0.07);
pub const TRACK_BG: D2D1_COLOR_F = rgba(200, 215, 255, 0.10);
pub const CARD_BG: D2D1_COLOR_F = rgba(190, 205, 255, 0.06);
pub const CARD_BG_HOVER: D2D1_COLOR_F = rgba(200, 215, 255, 0.11);
pub const SURFACE: D2D1_COLOR_F = rgba(190, 205, 255, 0.065);
pub const SURFACE_HOVER: D2D1_COLOR_F = rgba(200, 215, 255, 0.14);
pub const TAB_ACTIVE: D2D1_COLOR_F = rgba(150, 170, 255, 0.20);
pub const PILL_WHITE: D2D1_COLOR_F = rgba(255, 255, 255, 0.97);
pub const ICON_ON_WHITE: D2D1_COLOR_F = rgba(8, 10, 14, 1.0);

pub const TEXT_PRIMARY: D2D1_COLOR_F = rgba(247, 248, 252, 0.97);
pub const TEXT_SECONDARY: D2D1_COLOR_F = rgba(225, 232, 250, 0.70);
pub const TEXT_MUTED: D2D1_COLOR_F = rgba(215, 225, 250, 0.45);

pub const SKY: D2D1_COLOR_F = rgba(77, 171, 255, 1.0);
pub const EMERALD: D2D1_COLOR_F = rgba(48, 232, 160, 1.0);
pub const AMBER: D2D1_COLOR_F = rgba(255, 196, 46, 1.0);
pub const ROSE: D2D1_COLOR_F = rgba(255, 92, 138, 1.0);
pub const VIOLET: D2D1_COLOR_F = rgba(160, 120, 255, 1.0);
pub const DISCORD_BLURPLE: D2D1_COLOR_F = rgba(88, 101, 242, 1.0);

pub const WATER_CYAN: D2D1_COLOR_F = rgba(40, 212, 255, 1.0);
pub const WATER_BG: D2D1_COLOR_F = rgba(20, 180, 255, 0.18);
pub const POMO_RED: D2D1_COLOR_F = rgba(244, 63, 94, 1.0);
