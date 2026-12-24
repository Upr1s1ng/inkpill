//! Record sleeves for the made-up songs and playlists, painted pixel by pixel.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::modules::spotify::CoverImg;

pub const SIZE: u32 = 240;
type Rgb = [f32; 3];

const fn hex(c: u32) -> Rgb {
    [((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn disc(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) < r * r
}

/// A repeatable number in 0..1 for a pair of whole numbers.
fn dice(a: f32, b: f32) -> f32 {
    let v = (a * 12.9898 + b * 78.233).sin() * 43758.547;
    v - v.floor()
}

/// Colour at a point of the unit square.
fn paint(name: &str, x: f32, y: f32) -> Rgb {
    match name {
        // A harbour town after dark, its windows doubled in the water.
        "night" => {
            let sea = y > 0.66;
            let v = if sea { 1.32 - y } else { y };
            let col = (x * 9.0).floor();
            let top = 0.30 + 0.24 * dice(col, 3.0);
            if v > top && v < 0.66 {
                let (fx, fy) = ((x * 27.0).fract(), (v * 27.0).fract());
                let lit = dice((x * 27.0).floor(), (v * 27.0).floor()) > 0.62;
                let wob = if sea { ((y * 90.0).sin() * 0.5 + 0.5) * 0.55 } else { 1.0 };
                if lit && fx > 0.28 && fx < 0.72 && fy > 0.25 && fy < 0.75 {
                    return mix(hex(0x10142e), hex(0xffc45e), wob);
                }
                return hex(if sea { 0x0b0f24 } else { 0x10142e });
            }
            if disc(x, v, 0.20, 0.17, 0.07) {
                return if sea { mix(hex(0x27306e), hex(0xf0c8a0), 0.35 + 0.35 * (y * 110.0).sin()) } else { hex(0xf0c8a0) };
            }
            mix(hex(0x1b2358), hex(0xc4577e), ((v - 0.12) / 0.54).powf(1.6))
        }
        // One sail, one sun.
        "boat" => {
            let wave = 0.70 + 0.012 * (x * 26.0).sin();
            if y > wave {
                let w2 = 0.82 + 0.012 * (x * 26.0 + 2.0).sin();
                return hex(if y > w2 { 0x123f4e } else { 0x1f6476 });
            }
            if x < 0.50 && x > 0.50 - (y - 0.20) * 0.56 && y < 0.60 {
                return hex(0xfff6e4);
            }
            if x > 0.53 && x < 0.53 + (y - 0.28) * 0.62 && y < 0.60 {
                return hex(0xe9d9b8);
            }
            if y > 0.62 && x > 0.24 + (y - 0.62) * 0.7 && x < 0.80 - (y - 0.62) * 0.9 {
                return hex(0x7a2b20);
            }
            if disc(x, y, 0.24, 0.30, 0.105) {
                return hex(0xe8583a);
            }
            mix(hex(0xf2c879), hex(0xf7dfae), y / 0.7)
        }
        // Egg on toast, from above.
        "toast" => {
            let (dx, dy) = (x - 0.5, y - 0.52);
            let a = dy.atan2(dx);
            let r = (dx * dx + dy * dy).sqrt();
            if r < 0.095 {
                return hex(if disc(x, y, 0.47, 0.485, 0.022) { 0xffe9a0 } else { 0xffb31f });
            }
            if r < 0.205 + 0.028 * (a * 3.0 + 0.6).sin() + 0.016 * (a * 5.0).cos() {
                return hex(0xfffaf0);
            }
            let slab = |g: f32| {
                let (w, t) = (0.30 - g, 0.24 + g);
                (dx.abs() < w && y > t + 0.08 && y < 0.83 - g) || disc(x, y, 0.5 - 0.17, 0.33, 0.15 - g) || disc(x, y, 0.5 + 0.17, 0.33, 0.15 - g) || (dx.abs() < 0.17 && y > t - 0.06 && y < 0.5)
            };
            if slab(0.035) {
                return mix(hex(0xe9a95a), hex(0xd98f3f), dice((x * 60.0).floor(), (y * 60.0).floor()) * 0.35);
            }
            if slab(0.0) {
                return hex(0x9c5524);
            }
            if r < 0.46 { hex(0xe4ecea) } else { hex(0x2f7d62) }
        }
        "road" => {
            if y < 0.42 {
                return mix(hex(0xf0a35e), hex(0xf6d3a0), y / 0.42);
            }
            let d = (y - 0.42) / 0.58;
            let half = 0.03 + 0.42 * d;
            let dx = (x - 0.5).abs();
            if dx < half {
                if dx < half * 0.045 && (3.0 / (d + 0.14)).fract() > 0.45 { hex(0xfbe7b5) } else { hex(0x3b3a42) }
            } else {
                mix(hex(0xb9643c), hex(0x8d4630), d)
            }
        }
        "flow" => {
            let r = ((x - 0.5).powi(2) + (y - 1.02).powi(2)).sqrt();
            let ring = (r * 9.0).floor();
            mix(hex(0x0f4c5c), hex(0xbfe3d6), ring / 9.0)
        }
        "drive" => {
            let near = (y * 7.0).floor();
            let r = 0.10 + 0.05 * near / 7.0;
            let cx = ((x + near * 0.31) * 3.0).fract() - 0.5;
            let cy = (y * 7.0).fract() - 0.5;
            let on = (cx / 3.0).powi(2) + (cy / 7.0).powi(2) < (r * 0.42).powi(2);
            if on { hex(if (near as i32) % 2 == 0 { 0xe64a5f } else { 0xffd9a8 }) } else { mix(hex(0x24133a), hex(0x3f1d55), y) }
        }
        _ => {
            let s = ((x + y) * 6.0).floor() as i32;
            hex(if s % 2 == 0 { 0xd9f04f } else { 0x1d1f1a })
        }
    }
}

thread_local! {
    static DONE: RefCell<HashMap<String, Arc<CoverImg>>> = RefCell::new(HashMap::new());
}

pub fn cover(name: &str) -> Option<Arc<CoverImg>> {
    if name.is_empty() {
        return None;
    }
    if let Some(c) = DONE.with(|d| d.borrow().get(name).cloned()) {
        return Some(c);
    }
    const SUB: u32 = 3;
    let mut bgra = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let step = 1.0 / (SIZE * SUB) as f32;
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut sum = [0.0f32; 3];
            for i in 0..SUB * SUB {
                let x = ((px * SUB + i % SUB) as f32 + 0.5) * step;
                let y = ((py * SUB + i / SUB) as f32 + 0.5) * step;
                let c = paint(name, x, y);
                (0..3).for_each(|k| sum[k] += c[k]);
            }
            let n = (SUB * SUB) as f32;
            bgra.extend_from_slice(&[(sum[2] / n) as u8, (sum[1] / n) as u8, (sum[0] / n) as u8, 255]);
        }
    }
    let c = Arc::new(CoverImg { w: SIZE, h: SIZE, bgra });
    DONE.with(|d| d.borrow_mut().insert(name.to_string(), c.clone()));
    Some(c)
}
