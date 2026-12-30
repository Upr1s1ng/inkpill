//! Direct2D vector icon primitives.
#![allow(dead_code)]

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use crate::os::d2d::D2dRenderer;
use crate::ui::theme::{rgba, AMBER, BG_TOP, ROSE, SKY};

pub fn draw_icon_play(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.fill_triangle(
        (cx - r * 0.42, cy - r * 0.68),
        (cx - r * 0.42, cy + r * 0.68),
        (cx + r * 0.72, cy),
        col,
    );
}

pub fn draw_icon_pause(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let bw = (r * 0.34).max(2.0);
    let bh = r * 1.25;
    d2d.fill_round_rect(cx - r * 0.52, cy - bh * 0.5, bw, bh, 1.2, col);
    d2d.fill_round_rect(cx + r * 0.18, cy - bh * 0.5, bw, bh, 1.2, col);
}

pub fn draw_icon_prev(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.fill_round_rect(cx - r * 0.75, cy - r * 0.6, 2.0, r * 1.2, 1.0, col);
    d2d.fill_triangle(
        (cx + r * 0.65, cy - r * 0.6),
        (cx + r * 0.65, cy + r * 0.6),
        (cx - r * 0.45, cy),
        col,
    );
}

pub fn draw_icon_next(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.fill_triangle(
        (cx - r * 0.65, cy - r * 0.6),
        (cx - r * 0.65, cy + r * 0.6),
        (cx + r * 0.45, cy),
        col,
    );
    d2d.fill_round_rect(cx + r * 0.55, cy - r * 0.6, 2.0, r * 1.2, 1.0, col);
}

pub fn draw_icon_search(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let cr = r * 0.55;
    d2d.draw_circle(cx - r * 0.15, cy - r * 0.15, cr, col, 1.6);
    d2d.draw_line(
        cx + cr * 0.45,
        cy + cr * 0.45,
        cx + r * 0.75,
        cy + r * 0.75,
        col,
        1.7,
    );
}

pub fn draw_icon_pin(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F, pinned: bool) {
    if pinned {
        d2d.fill_circle(cx, cy - r * 0.25, r * 0.42, col);
    } else {
        d2d.draw_circle(cx, cy - r * 0.25, r * 0.42, col, 1.5);
    }
    d2d.draw_line(cx, cy + r * 0.17, cx, cy + r * 0.78, col, 1.6);
}

pub fn draw_icon_chevron_up(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_polyline(
        &[
            (cx - r * 0.65, cy + r * 0.28),
            (cx, cy - r * 0.35),
            (cx + r * 0.65, cy + r * 0.28),
        ],
        col,
        1.7,
    );
}

pub fn draw_icon_mic(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F, muted: bool) {
    d2d.fill_round_rect(
        cx - r * 0.28,
        cy - r * 0.72,
        r * 0.56,
        r * 0.92,
        r * 0.28,
        col,
    );
    d2d.draw_arc_ring(cx, cy - r * 0.12, r * 0.56, 15.0, 150.0, col, 1.5);
    d2d.draw_line(cx, cy + r * 0.44, cx, cy + r * 0.78, col, 1.5);
    if muted {
        d2d.draw_line(
            cx - r * 0.72,
            cy - r * 0.65,
            cx + r * 0.72,
            cy + r * 0.65,
            ROSE,
            1.8,
        );
    }
}

pub fn draw_icon_headphones(
    d2d: &D2dRenderer,
    cx: f32,
    cy: f32,
    r: f32,
    col: D2D1_COLOR_F,
    deafened: bool,
) {
    d2d.draw_arc_ring(cx, cy + r * 0.05, r * 0.65, 190.0, 160.0, col, LINE);
    d2d.fill_round_rect(cx - r * 0.78, cy - r * 0.02, r * 0.32, r * 0.64, 2.0, col);
    d2d.fill_round_rect(cx + r * 0.46, cy - r * 0.02, r * 0.32, r * 0.64, 2.0, col);
    if deafened {
        d2d.draw_line(
            cx - r * 0.72,
            cy - r * 0.65,
            cx + r * 0.72,
            cy + r * 0.65,
            ROSE,
            1.8,
        );
    }
}

pub fn draw_icon_phone_off(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_arc_ring(cx, cy + r * 0.3, r * 0.7, 210.0, 120.0, col, 2.2);
    d2d.draw_line(
        cx - r * 0.65,
        cy - r * 0.45,
        cx + r * 0.65,
        cy + r * 0.55,
        col,
        1.6,
    );
}

pub fn draw_icon_speaker(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F, muted: bool) {
    d2d.fill_round_rect(cx - r * 0.75, cy - r * 0.32, r * 0.36, r * 0.64, 1.0, col);
    d2d.fill_triangle(
        (cx - r * 0.45, cy - r * 0.32),
        (cx - r * 0.45, cy + r * 0.32),
        (cx + r * 0.1, cy - r * 0.72),
        col,
    );
    d2d.fill_triangle(
        (cx - r * 0.45, cy + r * 0.32),
        (cx + r * 0.1, cy + r * 0.72),
        (cx + r * 0.1, cy - r * 0.72),
        col,
    );
    if muted {
        d2d.draw_line(
            cx + r * 0.3,
            cy - r * 0.35,
            cx + r * 0.8,
            cy + r * 0.35,
            ROSE,
            1.7,
        );
        d2d.draw_line(
            cx + r * 0.8,
            cy - r * 0.35,
            cx + r * 0.3,
            cy + r * 0.35,
            ROSE,
            1.7,
        );
    } else {
        d2d.draw_arc_ring(cx + r * 0.18, cy, r * 0.38, -50.0, 100.0, col, 1.4);
        d2d.draw_arc_ring(cx + r * 0.18, cy, r * 0.64, -50.0, 100.0, col, 1.4);
    }
}

/// The sky for a WMO weather code (see `weather::code_text`).
pub fn draw_icon_weather(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, code: i64, night: bool) {
    let cloud = |x: f32, y: f32, r: f32, col| {
        d2d.fill_circle(x - r * 0.45, y + r * 0.12, r * 0.42, col);
        d2d.fill_circle(x + r * 0.12, y - r * 0.18, r * 0.55, col);
        d2d.fill_round_rect(x - r * 0.86, y - r * 0.02, r * 1.78, r * 0.58, r * 0.29, col);
    };
    let clear = |x: f32, y: f32, r: f32| {
        if night {
            d2d.fill_circle(x, y, r * 0.72, AMBER);
            d2d.fill_circle(x + r * 0.36, y - r * 0.26, r * 0.62, BG_TOP);
        } else {
            draw_icon_sun(d2d, x, y, r, AMBER);
        }
    };
    let white = rgba(226, 232, 250, 1.0);
    match code {
        0 => clear(cx, cy, r),
        1 | 2 => {
            clear(cx + r * 0.42, cy - r * 0.32, r * 0.72);
            cloud(cx - r * 0.12, cy + r * 0.28, r * 0.82, white);
        }
        45 | 48 => {
            for (i, w) in [0.75, 1.0, 0.6].into_iter().enumerate() {
                let y = cy + (i as f32 - 1.0) * r * 0.55;
                d2d.draw_line(cx - r * w, y, cx + r * w, y, white, 1.5);
            }
        }
        51..=99 => {
            cloud(cx, cy - r * 0.25, r, white);
            let snow = matches!(code, 71..=77 | 85 | 86);
            for i in 0..3 {
                let (x, y) = (cx + (i as f32 - 1.0) * r * 0.5, cy + r * 0.62);
                if snow {
                    d2d.fill_circle(x, y + r * 0.12, 1.1, white);
                } else if code >= 95 && i == 1 {
                    d2d.draw_polyline(&[(x + r * 0.18, y - r * 0.1), (x - r * 0.1, y + r * 0.2), (x + r * 0.14, y + r * 0.2), (x - r * 0.12, y + r * 0.52)], AMBER, 1.4);
                } else {
                    d2d.draw_line(x + r * 0.08, y - r * 0.02, x - r * 0.08, y + r * 0.34, SKY, 1.4);
                }
            }
        }
        _ => cloud(cx, cy, r, white),
    }
}

pub fn draw_icon_sun(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.fill_circle(cx, cy, r * 0.38, col);
    for i in 0..8 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_4;
        d2d.draw_line(
            cx + a.cos() * r * 0.56,
            cy + a.sin() * r * 0.56,
            cx + a.cos() * r * 0.82,
            cy + a.sin() * r * 0.82,
            col,
            1.4,
        );
    }
}

pub fn draw_icon_lyrics(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    // Speech bubble with a tail and two sung lines inside.
    let w = r * 2.1;
    let h = r * 1.6;
    d2d.draw_round_rect(cx - w * 0.5, cy - h * 0.5 - r * 0.1, w, h, r * 0.5, col, 1.5);
    d2d.draw_line(cx - w * 0.28, cy + h * 0.5 - r * 0.1, cx - w * 0.42, cy + h * 0.5 + r * 0.42, col, 1.5);
    d2d.draw_line(cx - w * 0.28, cy + h * 0.5 - r * 0.1, cx - w * 0.05, cy + h * 0.5 - r * 0.1, col, 1.5);
    d2d.draw_line(cx - w * 0.28, cy - r * 0.38, cx + w * 0.28, cy - r * 0.38, col, 1.5);
    d2d.draw_line(cx - w * 0.28, cy + r * 0.12, cx + w * 0.08, cy + r * 0.12, col, 1.5);
}

pub fn draw_icon_shuffle(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let w = r * 0.9;
    let h = r * 0.55;
    d2d.draw_line(cx - w, cy - h, cx - w * 0.2, cy - h, col, 1.5);
    d2d.draw_line(cx - w * 0.2, cy - h, cx + w * 0.35, cy + h, col, 1.5);
    d2d.draw_line(cx + w * 0.35, cy + h, cx + w * 0.7, cy + h, col, 1.5);
    d2d.draw_line(cx - w, cy + h, cx - w * 0.2, cy + h, col, 1.5);
    d2d.draw_line(cx - w * 0.2, cy + h, cx + w * 0.35, cy - h, col, 1.5);
    d2d.draw_line(cx + w * 0.35, cy - h, cx + w * 0.7, cy - h, col, 1.5);
    d2d.fill_triangle((cx + w * 0.62, cy - h - r * 0.28), (cx + w * 0.62, cy - h + r * 0.28), (cx + w * 1.05, cy - h), col);
    d2d.fill_triangle((cx + w * 0.62, cy + h - r * 0.28), (cx + w * 0.62, cy + h + r * 0.28), (cx + w * 1.05, cy + h), col);
}

/// `one` puts a dot in the middle (repeat the current track).
pub fn draw_icon_repeat(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F, one: bool) {
    let w = r * 0.9;
    let h = r * 0.55;
    d2d.draw_round_rect(cx - w, cy - h, w * 2.0, h * 2.0, h * 0.8, col, 1.5);
    // Gaps where the arrowheads sit.
    d2d.fill_triangle((cx + w * 0.15, cy - h - r * 0.3), (cx + w * 0.15, cy - h + r * 0.3), (cx + w * 0.6, cy - h), col);
    d2d.fill_triangle((cx - w * 0.15, cy + h - r * 0.3), (cx - w * 0.15, cy + h + r * 0.3), (cx - w * 0.6, cy + h), col);
    if one {
        d2d.fill_circle(cx, cy, r * 0.2, col);
    }
}

pub fn draw_icon_heart(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F, filled: bool) {
    // Classic parametric heart.
    let n = 28;
    let pts: Vec<(f32, f32)> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (cx + x / 17.0 * r * 1.05, cy - 0.5 - y / 17.0 * r * 1.05)
        })
        .collect();
    if filled {
        let c = (cx, cy - r * 0.1);
        for w in pts.windows(2) {
            d2d.fill_triangle(c, w[0], w[1], col);
        }
    }
    d2d.draw_polyline(&pts, col, 1.6);
}

pub fn draw_icon_playlist(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    for i in 0..3 {
        let y = cy - r * 0.6 + i as f32 * r * 0.6;
        d2d.draw_line(cx - r * 0.95, y, cx + r * 0.25, y, col, 1.5);
    }
    d2d.fill_triangle((cx + r * 0.55, cy - r * 0.35), (cx + r * 0.55, cy + r * 0.65), (cx + r * 1.1, cy + r * 0.15), col);
}

pub fn draw_icon_check(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_polyline(
        &[
            (cx - r * 0.55, cy + r * 0.05),
            (cx - r * 0.12, cy + r * 0.48),
            (cx + r * 0.6, cy - r * 0.42),
        ],
        col,
        1.7,
    );
}

pub fn draw_icon_trash(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_line(
        cx - r * 0.55,
        cy - r * 0.45,
        cx + r * 0.55,
        cy - r * 0.45,
        col,
        1.5,
    );
    d2d.draw_line(
        cx - r * 0.2,
        cy - r * 0.65,
        cx + r * 0.2,
        cy - r * 0.65,
        col,
        1.5,
    );
    d2d.draw_round_rect(
        cx - r * 0.42,
        cy - r * 0.32,
        r * 0.84,
        r * 0.92,
        1.5,
        col,
        1.3,
    );
}

pub fn draw_icon_plus(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_line(cx - r * 0.6, cy, cx + r * 0.6, cy, col, 1.8);
    d2d.draw_line(cx, cy - r * 0.6, cx, cy + r * 0.6, col, 1.8);
}

pub fn draw_icon_eye(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_arc_ring(cx, cy + r * 0.32, r * 0.85, 225.0, 90.0, col, 1.5);
    d2d.draw_arc_ring(cx, cy - r * 0.32, r * 0.85, 45.0, 90.0, col, 1.5);
    d2d.fill_circle(cx, cy, r * 0.24, col);
}

pub fn draw_icon_shield(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_polyline(
        &[
            (cx, cy - r * 0.72),
            (cx + r * 0.62, cy - r * 0.44),
            (cx + r * 0.52, cy + r * 0.25),
            (cx, cy + r * 0.75),
            (cx - r * 0.52, cy + r * 0.25),
            (cx - r * 0.62, cy - r * 0.44),
            (cx, cy - r * 0.72),
        ],
        col,
        1.5,
    );
}

pub fn draw_icon_layers(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_round_rect(
        cx - r * 0.65,
        cy - r * 0.55,
        r * 1.3,
        r * 0.75,
        2.0,
        col,
        1.4,
    );
    d2d.draw_line(
        cx - r * 0.5,
        cy + r * 0.45,
        cx + r * 0.5,
        cy + r * 0.45,
        col,
        1.4,
    );
}

// ============================================================================
// Main Shell Renderer
// ============================================================================

pub fn draw_icon_water(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.fill_circle(cx, cy + r * 0.18, r * 0.48, col);
    d2d.fill_triangle(
        (cx - r * 0.42, cy + r * 0.12),
        (cx + r * 0.42, cy + r * 0.12),
        (cx, cy - r * 0.72),
        col,
    );
}

pub fn draw_icon_widgets(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let sz = r * 0.48;
    let gap = 2.0;
    d2d.fill_round_rect(cx - sz - gap * 0.5, cy - sz - gap * 0.5, sz, sz, 1.8, col);
    d2d.fill_round_rect(cx + gap * 0.5, cy - sz - gap * 0.5, sz, sz, 1.8, col);
    d2d.fill_round_rect(cx - sz - gap * 0.5, cy + gap * 0.5, sz, sz, 1.8, col);
    d2d.fill_round_rect(cx + gap * 0.5, cy + gap * 0.5, sz, sz, 1.8, col);
}

/// The tab icons share one grid, 16 units wide with `r` = 8 of them to each side, and this line.
const LINE: f32 = 1.5;

fn grid(cx: f32, cy: f32, r: f32) -> impl Fn(f32, f32) -> (f32, f32) {
    move |x, y| (cx + (x - 8.0) * r / 8.0, cy + (y - 8.0) * r / 8.0)
}

/// A house: roof, walls and door.
pub fn draw_icon_home(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let g = grid(cx, cy, r);
    d2d.draw_polyline(&[g(1.2, 7.9), g(8.0, 1.8), g(14.8, 7.9)], col, LINE);
    d2d.draw_polyline(&[g(3.2, 6.6), g(3.2, 14.2), g(12.8, 14.2), g(12.8, 6.6)], col, LINE);
    d2d.draw_line(cx, g(0.0, 14.2).1, cx, g(0.0, 10.4).1, col, LINE);
}

pub fn draw_icon_music(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let g = grid(cx, cy, r);
    for (x, y) in [g(4.2, 12.2), g(11.6, 11.0)] {
        d2d.fill_circle(x, y, r * 0.27, col);
    }
    d2d.draw_polyline(&[g(5.6, 12.2), g(5.6, 3.6), g(13.0, 2.2), g(13.0, 11.0)], col, LINE);
}

pub fn draw_icon_today(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let w = r * 1.25;
    let h = r * 1.15;
    d2d.draw_round_rect(cx - w * 0.5, cy - h * 0.5, w, h, 2.5, col, 1.4);
    d2d.draw_line(cx - w * 0.5, cy - h * 0.15, cx + w * 0.5, cy - h * 0.15, col, 1.2);
    d2d.fill_round_rect(cx - w * 0.28, cy - h * 0.65, 2.0, 4.0, 1.0, col);
    d2d.fill_round_rect(cx + w * 0.28 - 2.0, cy - h * 0.65, 2.0, 4.0, 1.0, col);
}

pub fn draw_icon_timer_dial(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let g = grid(cx, cy, r);
    let c = g(8.0, 9.0);
    d2d.draw_circle(c.0, c.1, r * 0.7, col, LINE);
    d2d.draw_polyline(&[g(8.0, 6.0), c, g(10.2, 10.2)], col, LINE);
    d2d.draw_polyline(&[g(6.4, 1.2), g(9.6, 1.2)], col, LINE);
}

/// A ticked box.
pub fn draw_icon_tasks_list(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let g = grid(cx, cy, r);
    let (x, y) = g(2.0, 2.0);
    d2d.draw_round_rect(x, y, r * 1.5, r * 1.5, r * 0.42, col, LINE);
    d2d.draw_polyline(&[g(5.0, 8.3), g(7.2, 10.5), g(11.1, 5.9)], col, LINE);
}

/// A folder.
pub fn draw_icon_shelf_folder(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let g = grid(cx, cy, r);
    d2d.draw_polyline(
        &[g(1.6, 6.6), g(14.4, 6.6), g(14.4, 13.4), g(1.6, 13.4), g(1.6, 2.8), g(6.2, 2.8), g(8.0, 4.9), g(14.4, 4.9), g(14.4, 6.6)],
        col,
        LINE,
    );
}

/// Arrow into a tray.
pub fn draw_icon_download(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let top = cy - r * 0.85;
    let tip = cy + r * 0.25;
    d2d.draw_line(cx, top, cx, tip, col, 1.8);
    d2d.draw_line(cx - r * 0.45, tip - r * 0.45, cx, tip, col, 1.8);
    d2d.draw_line(cx + r * 0.45, tip - r * 0.45, cx, tip, col, 1.8);
    let by = cy + r * 0.75;
    d2d.draw_line(cx - r * 0.8, cy + r * 0.3, cx - r * 0.8, by, col, 1.6);
    d2d.draw_line(cx - r * 0.8, by, cx + r * 0.8, by, col, 1.6);
    d2d.draw_line(cx + r * 0.8, by, cx + r * 0.8, cy + r * 0.3, col, 1.6);
}

pub fn draw_icon_sliders_hud(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let g = grid(cx, cy, r);
    for (x, knob) in [(3.0, 5.8), (8.0, 10.6), (13.0, 7.0)] {
        d2d.draw_polyline(&[g(x, 1.8), g(x, 14.2)], col, LINE);
        let (kx, ky) = g(x, knob);
        d2d.fill_circle(kx, ky, r * 0.31, col);
    }
}

pub fn draw_icon_gear(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_circle(cx, cy, r * 0.65, col, LINE);
    d2d.fill_circle(cx, cy, r * 0.25, col);
    for i in 0..6 {
        let angle = (i as f32) * std::f32::consts::PI / 3.0;
        let x1 = cx + (r * 0.65) * angle.cos();
        let y1 = cy + (r * 0.65) * angle.sin();
        let x2 = cx + (r * 1.05) * angle.cos();
        let y2 = cy + (r * 1.05) * angle.sin();
        d2d.draw_line(x1, y1, x2, y2, col, 1.6);
    }
}

/// Bluetooth rune.
pub fn draw_icon_bluetooth(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_polyline(
        &[
            (cx - r * 0.55, cy - r * 0.45),
            (cx + r * 0.5, cy + r * 0.45),
            (cx, cy + r * 0.95),
            (cx, cy - r * 0.95),
            (cx + r * 0.5, cy - r * 0.45),
            (cx - r * 0.55, cy + r * 0.45),
        ],
        col,
        1.6,
    );
}

/// USB trident: a stem with a circle at the base, and a square, a circle and an arrow head on its branches.
pub fn draw_icon_usb(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let top = cy - r * 0.75;
    let base = cy + r * 0.55;
    d2d.draw_line(cx, top, cx, base, col, 1.5);
    d2d.fill_circle(cx, base + r * 0.2, r * 0.22, col);
    d2d.fill_triangle((cx, top - r * 0.28), (cx - r * 0.2, top + r * 0.1), (cx + r * 0.2, top + r * 0.1), col);
    // Left branch ends in a square, right branch in a ring.
    d2d.draw_polyline(&[(cx, cy + r * 0.1), (cx - r * 0.5, cy - r * 0.15), (cx - r * 0.5, cy - r * 0.32)], col, 1.3);
    d2d.fill_rect(cx - r * 0.62, cy - r * 0.5, r * 0.24, r * 0.2, col);
    d2d.draw_polyline(&[(cx, cy - r * 0.1), (cx + r * 0.5, cy - r * 0.35), (cx + r * 0.5, cy - r * 0.45)], col, 1.3);
    d2d.draw_circle(cx + r * 0.5, cy - r * 0.58, r * 0.14, col, 1.2);
}

fn wifi_arcs(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let oy = cy + r * 0.6;
    for k in 1..=3 {
        d2d.draw_arc_ring(cx, oy, r * 0.42 * k as f32, -135.0, 90.0, col, 1.6);
    }
    d2d.fill_circle(cx, oy, r * 0.13, col);
}

/// Wi-Fi fan.
pub fn draw_icon_wifi(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    wifi_arcs(d2d, cx, cy, r, col);
}

/// Wi-Fi fan with a slash through it.
pub fn draw_icon_wifi_off(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    wifi_arcs(d2d, cx, cy, r, col);
    d2d.draw_line(cx - r * 0.85, cy - r * 0.7, cx + r * 0.85, cy + r * 0.8, ROSE, 1.8);
}

/// A network plug.
pub fn draw_icon_ethernet(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_round_rect(cx - r * 0.7, cy - r * 0.8, r * 1.4, r * 1.0, 2.0, col, 1.5);
    for k in 0..3 {
        let x = cx - r * 0.35 + k as f32 * r * 0.35;
        d2d.draw_line(x, cy - r * 0.62, x, cy - r * 0.25, col, 1.2);
    }
    d2d.draw_line(cx, cy + r * 0.2, cx, cy + r * 0.55, col, 1.5);
    d2d.draw_line(cx - r * 0.55, cy + r * 0.55, cx + r * 0.55, cy + r * 0.55, col, 1.5);
}

/// A stopwatch: a ring with a crown and one hand.
pub fn draw_icon_stopwatch(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    d2d.draw_circle(cx, cy + r * 0.12, r * 0.72, col, 1.5);
    d2d.draw_line(cx - r * 0.2, cy - r * 0.78, cx + r * 0.2, cy - r * 0.78, col, 1.5);
    d2d.draw_line(cx, cy - r * 0.78, cx, cy - r * 0.6, col, 1.5);
    d2d.draw_line(cx, cy + r * 0.12, cx + r * 0.32, cy - r * 0.22, col, 1.5);
}

/// A bell.
pub fn draw_icon_bell(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let (w, top, foot) = (r * 0.58, cy - r * 0.22, cy + r * 0.42);
    d2d.draw_arc_ring(cx, top, w, 180.0, 180.0, col, 1.5);
    d2d.draw_polyline(&[(cx - w, top), (cx - w, cy + r * 0.12), (cx - r * 0.82, foot), (cx + r * 0.82, foot), (cx + w, cy + r * 0.12), (cx + w, top)], col, 1.5);
    d2d.fill_circle(cx, cy + r * 0.74, r * 0.17, col);
}

/// A crescent moon.
pub fn draw_icon_moon(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let r = r * 0.86;
    d2d.draw_arc_ring(cx, cy, r, 0.0, 270.0, col, 1.6);
    d2d.draw_arc_ring(cx + r * 0.6, cy - r * 0.6, r * 0.721, 56.3, 157.4, col, 1.6);
}

/// A cup of coffee.
pub fn draw_icon_cup(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let (l, w, top) = (cx - r * 0.85, r * 1.25, cy - r * 0.2);
    d2d.fill_round_rect(l, top, w, r * 0.98, r * 0.3, col);
    d2d.draw_arc_ring(l + w, top + r * 0.4, r * 0.28, 270.0, 180.0, col, 1.4);
    for x in [l + w * 0.32, l + w * 0.68] {
        d2d.draw_line(x, cy - r * 0.85, x, cy - r * 0.5, col, 1.3);
    }
}
