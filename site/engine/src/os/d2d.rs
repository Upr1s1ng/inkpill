//! The same drawing calls as the app's `src/os/d2d.rs`, sent to a 2D canvas instead of Direct2D.
//! The other half is `site/src/scripts/canvas.ts`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[link(wasm_import_module = "canvas")]
extern "C" {
    fn solid(c: u32);
    fn linear(x0: f32, y0: f32, x1: f32, y1: f32, c0: u32, c1: u32);
    fn radial(cx: f32, cy: f32, rx: f32, ry: f32, c0: u32, c1: u32);
    fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32);
    fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32);
    fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32);
    fn poly(pts: *const f32, n: usize, close: i32);
    fn edge(x: f32, y: f32, w: f32, h: f32, br: f32, ear: f32);
    fn fill();
    fn stroke(w: f32);
    fn clip(x: f32, y: f32, w: f32, h: f32, snap: i32);
    fn unclip();
    fn layer(opacity: f32);
    fn unlayer();
    fn transform(s: f32, dx: f32, dy: f32);
    fn text(s: *const u8, len: usize, x: f32, y: f32, w: f32, h: f32, font: u32, align: u32);
    fn measure(s: *const u8, len: usize, font: u32) -> f32;
    fn bitmap(w: u32, h: u32, bgra: *const u8) -> u32;
    fn drop_bitmap(id: u32);
    fn draw_bitmap(id: u32, x: f32, y: f32, w: f32, h: f32, r: f32, opacity: f32);
}

/// The app keeps this setting beside its renderer; nothing reads it here.
pub static USE_GPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn pack(c: D2D1_COLOR_F) -> u32 {
    let c = crate::ui::theme::themed(c);
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a)
}

fn clear_of(mut c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    c.a = 0.0;
    c
}

/// Index into the font table in `canvas.ts`.
pub struct TextFormat(u32);

pub struct Pixels(u32);

impl Drop for Pixels {
    fn drop(&mut self) {
        unsafe { drop_bitmap(self.0) }
    }
}

pub type Bitmap = std::rc::Rc<Pixels>;

pub struct D2dRenderer {
    pub generation: Cell<u32>,
    pub font_regular: TextFormat,
    pub font_bold: TextFormat,
    pub font_small: TextFormat,
    pub font_tiny: TextFormat,
    pub font_semibold: TextFormat,
    pub font_lyric: TextFormat,
    font_lyric_alt: [TextFormat; 2],
    pub font_title: TextFormat,
    pub font_hero: TextFormat,
    pub font_mono: TextFormat,
    widths: RefCell<HashMap<(u32, String), f32>>,
}

impl D2dRenderer {
    pub fn new() -> Self {
        Self {
            generation: Cell::new(0),
            font_regular: TextFormat(0),
            font_bold: TextFormat(1),
            font_small: TextFormat(2),
            font_tiny: TextFormat(3),
            font_semibold: TextFormat(4),
            font_lyric: TextFormat(5),
            font_lyric_alt: [TextFormat(6), TextFormat(7)],
            font_title: TextFormat(8),
            font_hero: TextFormat(9),
            font_mono: TextFormat(10),
            widths: Default::default(),
        }
    }

    pub fn lyric_font(&self) -> &TextFormat {
        match crate::state::LYRIC_SIZE.load(Relaxed) {
            0 => &self.font_lyric_alt[0],
            2 => &self.font_lyric_alt[1],
            _ => &self.font_lyric,
        }
    }

    /// Text widths change once the page's fonts have loaded.
    pub fn forget_widths(&self) {
        self.widths.borrow_mut().clear();
    }

    pub fn fill_glow(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: D2D1_COLOR_F) {
        unsafe {
            ellipse(cx, cy, rx, ry);
            radial(cx, cy, rx, ry, pack(color), pack(clear_of(color)));
            fill();
        }
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F) {
        self.fill_round_rect(x, y, w, h, 0.0, color);
    }

    pub fn fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            round_rect(x, y, w, h, r.min(w * 0.5).min(h * 0.5));
            solid(pack(color));
            fill();
        }
    }

    /// Path of a border drawn inside the edge, as the app does.
    fn inset(x: f32, y: f32, w: f32, h: f32, r: f32, line: f32) {
        let i = line * 0.5;
        let r = r.min(w * 0.5).min(h * 0.5);
        unsafe { round_rect(x + i, y + i, (w - line).max(0.0), (h - line).max(0.0), (r - i).max(0.0)) };
    }

    pub fn draw_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F, line: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        Self::inset(x, y, w, h, r, line);
        unsafe {
            solid(pack(color));
            stroke(line);
        }
    }

    pub fn fill_round_rect_v(&self, x: f32, y: f32, w: f32, h: f32, r: f32, top: D2D1_COLOR_F, bottom: D2D1_COLOR_F) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            round_rect(x, y, w, h, r.min(w * 0.5).min(h * 0.5));
            linear(0.0, y, 0.0, y + h, pack(top), pack(bottom));
            fill();
        }
    }

    pub fn fill_round_rect_diag(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            round_rect(x, y, w, h, r.min(w * 0.5).min(h * 0.5));
            linear(x, y, x + w, y + h, pack(c0), pack(c1));
            fill();
        }
    }

    pub fn draw_round_rect_v(&self, x: f32, y: f32, w: f32, h: f32, r: f32, top: D2D1_COLOR_F, bottom: D2D1_COLOR_F, line: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        Self::inset(x, y, w, h, r, line);
        unsafe {
            linear(0.0, y, 0.0, y + h, pack(top), pack(bottom));
            stroke(line);
        }
    }

    pub fn push_clip_aliased(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { clip(x, y, w.max(1.0), h.max(1.0), 1) };
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { clip(x, y, w.max(1.0), h.max(1.0), 0) };
    }

    pub fn pop_clip(&self) {
        unsafe { unclip() };
    }

    pub fn push_opacity(&self, opacity: f32) -> bool {
        if opacity >= 0.999 {
            return false;
        }
        unsafe { layer(opacity.clamp(0.0, 1.0)) };
        true
    }

    pub fn pop_layer(&self) {
        unsafe { unlayer() };
    }

    pub fn set_scale_around(&self, s: f32, cx: f32, cy: f32) {
        unsafe { transform(s, cx * (1.0 - s), cy * (1.0 - s)) };
    }

    pub fn set_offset(&self, dx: f32, dy: f32) {
        unsafe { transform(1.0, dx, dy) };
    }

    fn outline(x: f32, y: f32, w: f32, h: f32, bottom_r: f32, ear_r: f32) {
        let ear = ear_r.min(h * 0.45).max(2.0);
        let br = bottom_r.min(w * 0.45).min(h * 0.9).max(2.0);
        unsafe { edge(x, y, w, h, br, ear) };
    }

    pub fn glow_in_round_rect(&self, rr: (f32, f32, f32, f32, f32), glow: (f32, f32, f32, f32), color: D2D1_COLOR_F) {
        unsafe {
            round_rect(rr.0, rr.1, rr.2, rr.3, rr.4);
            radial(glow.0, glow.1, glow.2, glow.3, pack(color), pack(clear_of(color)));
            fill();
        }
    }

    pub fn glow_in_edge(&self, o: (f32, f32, f32, f32, f32, f32), glow: (f32, f32, f32, f32), color: D2D1_COLOR_F) {
        Self::outline(o.0, o.1, o.2, o.3, o.4, o.5);
        unsafe {
            radial(glow.0, glow.1, glow.2, glow.3, pack(color), pack(clear_of(color)));
            fill();
        }
    }

    pub fn draw_top_edge_island(&self, x: f32, y: f32, w: f32, h: f32, bottom_r: f32, ear_r: f32, top_col: D2D1_COLOR_F, bot_col: D2D1_COLOR_F, border_col: D2D1_COLOR_F) {
        Self::outline(x, y, w, h, bottom_r, ear_r);
        unsafe {
            linear(0.0, y, 0.0, y + h, pack(top_col), pack(bot_col));
            fill();
            if border_col.a > 0.0 {
                solid(pack(border_col));
                stroke(1.0);
            }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
        unsafe {
            ellipse(cx, cy, r, r);
            solid(pack(color));
            fill();
        }
    }

    pub fn draw_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F, line: f32) {
        unsafe {
            ellipse(cx, cy, r, r);
            solid(pack(color));
            stroke(line);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: D2D1_COLOR_F, line: f32) {
        self.draw_polyline(&[(x1, y1), (x2, y2)], color, line);
    }

    pub fn draw_arc_ring(&self, cx: f32, cy: f32, r: f32, start_deg: f32, sweep_deg: f32, color: D2D1_COLOR_F, line: f32) {
        let sweep = sweep_deg.clamp(0.0, 360.0);
        if sweep < 0.5 || r <= 0.5 {
            return;
        }
        unsafe {
            arc(cx, cy, r, start_deg.to_radians(), (start_deg + sweep).to_radians());
            solid(pack(color));
            stroke(line);
        }
    }

    pub fn fill_triangle(&self, p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), color: D2D1_COLOR_F) {
        let p = [p1.0, p1.1, p2.0, p2.1, p3.0, p3.1];
        unsafe {
            poly(p.as_ptr(), 3, 1);
            solid(pack(color));
            fill();
        }
    }

    pub fn draw_polyline(&self, pts: &[(f32, f32)], color: D2D1_COLOR_F, line: f32) {
        if pts.len() < 2 {
            return;
        }
        let flat: Vec<f32> = pts.iter().flat_map(|p| [p.0, p.1]).collect();
        unsafe {
            poly(flat.as_ptr(), pts.len(), 0);
            solid(pack(color));
            stroke(line);
        }
    }

    /// align: 0 = left, 1 = center, 2 = right. Overflowing text is trimmed with an ellipsis.
    pub fn draw_text(&self, s: &str, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F, fmt: &TextFormat, align: u8) {
        // A web page has no exchange rates, so don't suggest that one.
        let s = &crate::i18n::tr(s).replace("20 usd to eur, ", "");
        if s.is_empty() || w <= 1.0 {
            return;
        }
        unsafe {
            solid(pack(crate::ui::theme::text_color(color)));
            text(s.as_ptr(), s.len(), x, y, w, h.max(1.0), fmt.0, align as u32);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_as_is(&self, s: &str, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F, fmt: &TextFormat, align: u8) {
        self.draw_text(s, x, y, w, h, color, fmt, align);
    }

    pub fn measure_text(&self, s: &str, fmt: &TextFormat) -> f32 {
        let s = crate::i18n::tr(s);
        if s.is_empty() {
            return 0.0;
        }
        let key = (fmt.0, s.to_string());
        if let Some(w) = self.widths.borrow().get(&key) {
            return *w;
        }
        let w = unsafe { measure(s.as_ptr(), s.len(), fmt.0) };
        let mut map = self.widths.borrow_mut();
        if map.len() >= 512 {
            map.clear();
        }
        map.insert(key, w);
        w
    }

    pub fn create_bitmap(&self, w: u32, h: u32, bgra: &[u8]) -> Option<Bitmap> {
        if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
            return None;
        }
        Some(std::rc::Rc::new(Pixels(unsafe { bitmap(w, h, bgra.as_ptr()) })))
    }

    pub fn draw_bitmap_rounded(&self, bmp: &Bitmap, x: f32, y: f32, w: f32, h: f32, r: f32, opacity: f32) {
        unsafe { draw_bitmap(bmp.0, x, y, w, h, r, opacity.clamp(0.0, 1.0)) };
    }
}
