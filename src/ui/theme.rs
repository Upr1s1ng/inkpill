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

/// Applies the active theme to a colour on its way to the GPU. Dark is the identity; Light flips
/// the lightness of neutral colours (backgrounds, glass, text) and darkens bright accents.
pub fn themed(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    use std::sync::atomic::Ordering::Relaxed;
    let c = if crate::state::HIGH_CONTRAST.load(Relaxed) { high_contrast(c) } else { c };
    if !crate::state::LIGHT_THEME.load(std::sync::atomic::Ordering::Relaxed) {
        return c;
    }
    light_of(c)
}

/// Windows high contrast: text and icons solid, hairlines and glass clearly visible.
pub fn high_contrast(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let l = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
    if l < 0.4 || c.a <= 0.0 {
        return c;
    }
    with_alpha(c, if c.a >= 0.4 { 1.0 } else { (c.a * 2.2).min(0.6) })
}

pub fn light_of(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let (mx, mn) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    if mx >= 0.2 && (mx - mn) / mx > 0.35 {
        // Faint washes stay as they are; solid shapes need 3:1 against the pale island.
        return if c.a < 0.5 { c } else { darken_to(c, 0.23) };
    }
    let l = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
    let v = 0.04 + 0.93 * (1.0 - l);
    D2D1_COLOR_F { r: v - 0.012, g: v, b: (v + 0.012).min(1.0), a: c.a }
}

/// Accent-coloured text in the Light theme: dark enough to read on the pale island (4.5:1).
pub fn text_color(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let (mx, mn) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let light = crate::state::LIGHT_THEME.load(std::sync::atomic::Ordering::Relaxed);
    if light && mx >= 0.2 && (mx - mn) / mx > 0.35 { darken_to(c, 0.14) } else { c }
}

/// Relative luminance (WCAG), 0 black to 1 white.
pub fn luminance(c: D2D1_COLOR_F) -> f32 {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// The same hue, no brighter than luminance `max`.
fn darken_to(c: D2D1_COLOR_F, max: f32) -> D2D1_COLOR_F {
    let l = luminance(c);
    if l <= max {
        return c;
    }
    let k = (max / l).powf(1.0 / 2.1);
    D2D1_COLOR_F { r: c.r * k, g: c.g * k, b: c.b * k, a: c.a }
}

// Island surface: true black so the top-edge island melts into the bezel.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_are_readable_on_the_light_island() {
        let contrast = |c, bg| (luminance(bg) + 0.05) / (luminance(c) + 0.05);
        let bg = light_of(BG_BOTTOM);
        for c in [SKY, EMERALD, AMBER, ROSE, VIOLET, DISCORD_BLURPLE, WATER_CYAN, POMO_RED] {
            assert!(contrast(light_of(c), bg) >= 3.0, "shape {c:?}");
            assert!(contrast(darken_to(c, 0.14), bg) >= 4.5, "text {c:?}");
        }
        assert_eq!(light_of(with_alpha(SKY, 0.2)), with_alpha(SKY, 0.2));
    }
}
