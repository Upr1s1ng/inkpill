//! The little drawing the closed island needs while music plays, done directly on pixels
//! (premultiplied BGRA). Direct2D costs a million processor cycles before it has drawn anything.

/// `a` at 0, `b` at 256, and everything between.
pub fn mix(a: u32, b: u32, k: u32) -> u32 {
    if a == b {
        return a;
    }
    // Two channels at a time.
    const M: u32 = 0x00FF_00FF;
    let half = |a: u32, b: u32| ((a & M) * (256 - k) + (b & M) * k + 0x0080_0080) >> 8 & M;
    half(a, b) | half(a >> 8, b >> 8) << 8
}

/// `top` over `under`.
pub fn over(under: u32, top: u32) -> u32 {
    match top >> 24 {
        0 => under,
        255 => top,
        a => {
            const M: u32 = 0x00FF_00FF;
            let keep = 255 - a;
            let part = |v: u32| {
                let v = (v & M) * keep + 0x0080_0080;
                (v + (v >> 8 & M)) >> 8 & M
            };
            top + (part(under) | part(under >> 8) << 8)
        }
    }
}

/// `c` (premultiplied) with all four channels scaled by `k` (0..=256).
pub fn fade(c: u32, k: u32) -> u32 {
    mix(0, c, k)
}

/// A picture `w` pixels wide.
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
}

impl Canvas<'_> {
    /// An upright bar with round ends, `top` fading into `bottom` (straight RGB, 0..1).
    pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, top: [f32; 3], bottom: [f32; 3]) {
        let (r, cx) = (w * 0.5, x + w * 0.5);
        let rows = self.px.len() / self.w.max(1);
        let from = |v: f32, max: usize| (v.floor().max(0.0) as usize).min(max);
        for py in from(y, rows)..from(y + h + 1.0, rows) {
            let v = py as f32 + 0.5;
            // The nearest point on the line between the middles of the two ends.
            let dy = v - v.clamp(y + r.min(h * 0.5), y + h - r.min(h * 0.5));
            let t = ((v - y) / h).clamp(0.0, 1.0);
            let ch = |i: usize| {
                ((top[i] + (bottom[i] - top[i]) * t).clamp(0.0, 1.0) * 255.0).round() as u32
            };
            let solid = 255 << 24 | ch(0) << 16 | ch(1) << 8 | ch(2);
            for px in from(x, self.w)..from(x + w + 1.0, self.w) {
                let dx = px as f32 + 0.5 - cx;
                let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                let dst = &mut self.px[py * self.w + px];
                *dst = over(*dst, fade(solid, (cover * 256.0) as u32));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_every_channel() {
        assert_eq!(mix(0xFF00_2040, 0xFF80_4000, 0), 0xFF00_2040);
        assert_eq!(mix(0xFF00_2040, 0xFF80_4000, 256), 0xFF80_4000);
        assert_eq!(mix(0xFF00_2040, 0xFF80_4000, 128), 0xFF40_3020);
        assert_eq!(fade(0xFFFF_FFFF, 0), 0);
        assert_eq!(fade(0xFFFF_FFFF, 256), 0xFFFF_FFFF);
    }

    #[test]
    fn puts_one_colour_over_another() {
        assert_eq!(over(0xFF10_2030, 0), 0xFF10_2030);
        assert_eq!(over(0xFF10_2030, 0xFFAA_BBCC), 0xFFAA_BBCC);
        // Half-strength white over black stays opaque.
        assert_eq!(over(0xFF00_0000, 0x8080_8080), 0xFF80_8080);
        for c in 0..=255u32 {
            assert_eq!(over(0xFFFF_FFFF, c << 24) >> 24, 255);
        }
    }

    #[test]
    fn a_bar_is_solid_inside_and_untouched_outside() {
        let mut px = vec![0xFF00_0000u32; 12 * 20];
        let mut c = Canvas { px: &mut px, w: 12 };
        c.bar(4.0, 2.0, 4.0, 14.0, [1.0; 3], [1.0; 3]);
        assert_eq!(px[9 * 12 + 5], 0xFFFF_FFFF);
        assert_eq!(px[9 * 12 + 1], 0xFF00_0000);
        assert_eq!(px[18 * 12 + 5], 0xFF00_0000);
        // The corner of a round end is only partly covered.
        let corner = px[2 * 12 + 4] & 0xFF;
        assert!(corner < 160, "{corner}");
    }

    #[test]
    fn a_bar_outside_the_picture_is_cut_off() {
        let mut px = vec![0u32; 30];
        Canvas { px: &mut px, w: 6 }.bar(-3.0, -2.0, 40.0, 40.0, [0.5; 3], [0.5; 3]);
        Canvas { px: &mut px, w: 6 }.bar(50.0, 50.0, 4.0, 4.0, [0.5; 3], [0.5; 3]);
        assert!(px.iter().any(|p| *p != 0));
    }
}
