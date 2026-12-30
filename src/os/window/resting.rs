//! The closed island while music plays, put together from pictures that stay the same: the island
//! without its text, and each line of text by itself. Only what moved is brought up to date, and
//! frames in which nothing moved by a visible amount are skipped.

use super::*;
use crate::modules::lyrics::active_line_index;
use crate::os::d2d::Part;
use crate::os::pixels::{fade, mix, over, Canvas};
use crate::ui::shell::{
    bar_height, breath, slide_at, sung_rows, Moving, SungRow, BARS, BREATH_LOW, SLIDE, UNSUNG,
};

/// Steps between the weakest and the strongest glow; one is about two of the screen's 255.
const GLOW_STEPS: f32 = 12.0;
/// The right end of the island, which keeps its look when the width changes.
const CAP: f32 = 48.0;

/// What a frame looks like, as far as the eye can tell.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Look {
    glow: u32,
    rows: Option<[SungRow; 2]>,
    /// Pixels sung in each row, in quarters.
    sung: [i32; 2],
    bars: [i32; BARS.0],
}

/// The island at one width, without text and bars.
struct Base {
    w: f32,
    /// With the weakest and, if the glow is on, with the strongest glow.
    low: Vec<u32>,
    high: Option<Vec<u32>>,
}

/// A line by itself, over nothing.
struct Line {
    idx: Option<usize>,
    px: Vec<u32>,
}

pub(super) struct Rest {
    /// What the pictures depend on, apart from the width and the line.
    key: u64,
    /// The part of the window they show.
    part: Part,
    moving: Moving,
    bases: Vec<Base>,
    line: Line,
    /// The line before, while it slides away.
    gone: Option<Line>,
    /// The island as it is now, without and with text and bars.
    back: Vec<u32>,
    front: Vec<u32>,
    look: Look,
    /// Left and right edge at the last frame, in pixels, and whether a line was sliding.
    edges: (i32, i32),
    sliding: bool,
}

impl WindowInner {
    /// Is there nothing but the song itself moving?
    fn only_music_moves(&self) -> bool {
        let s = &self.sm;
        s.state == IslandState::Collapsed
            && self.stage()
                == (Stage {
                    main: Some(Live::Music),
                    side: None,
                })
            && self.cfg.style != IslandStyle::Minimal
            && !s.tucked
            && !self.anim_active
            && (s.height.value - s.height.target).abs() < 0.5
            && (self.glide.is_some() || (s.width.value - s.width.target).abs() < 0.5)
            && self.seek_preview.is_none()
            && !(self.cfg.open_click && s.hover_active)
            && !self.swapping()
            && !self.accent_settling()
            && self.last_slots == 0
    }

    /// Changes when all pictures have to be drawn again.
    fn rest_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (
            self.show_lyrics,
            self.lyrics_res.synced.len(),
            self.d2d.generation.get(),
        )
            .hash(&mut h);
        (
            &self.media_snap.title,
            &self.media_snap.artist,
            self.accent_rgb(),
        )
            .hash(&mut h);
        self.media_snap.art.as_ref().map(|a| a.id).hash(&mut h);
        (self.sensors.mic, self.sensors.camera, self.last_badge).hash(&mut h);
        (self.sm.height.target.to_bits(), self.canvas_px).hash(&mut h);
        crate::ui::shell::agent_dot_w(&self.live_info, &self.stage())
            .to_bits()
            .hash(&mut h);
        self.live_info
            .agents
            .summary
            .as_ref()
            .map(|s| (s.show as u8, s.count))
            .hash(&mut h);
        self.live_info.quick.awake.is_some().hash(&mut h);
        h.finish()
    }

    /// The pictures can be used: `step_rest` is all a frame needs.
    pub(super) fn rests(&self) -> bool {
        self.rest.as_ref().is_some_and(|r| r.key == self.rest_key()) && self.only_music_moves()
    }

    /// Draws the closed island for `paint`. False when this frame has to be drawn as usual.
    pub(super) fn draw_rest(&mut self) -> bool {
        self.rest = None;
        if !self.d2d.draws_parts() || !self.only_music_moves() {
            return false;
        }
        self.rest = Some(Rest {
            key: self.rest_key(),
            part: self.last_region,
            moving: Moving::default(),
            bases: Vec::new(),
            line: Line {
                idx: None,
                px: Vec::new(),
            },
            gone: None,
            back: Vec::new(),
            front: Vec::new(),
            look: Look::default(),
            edges: (0, 0),
            sliding: true,
        });
        self.step_rest();
        self.rest.is_some()
    }

    /// Draws the pictures this frame needs and doesn't have yet.
    fn rest_pictures(&mut self, r: &mut Rest) -> Option<()> {
        // The window only grows for a glide, so its region says how much room there is.
        let (reg, p) = (self.last_region, r.part);
        if reg.0 < p.0 || reg.2 > p.2 || reg.3 > p.3 {
            r.part = (reg.0.min(p.0), 0, reg.2.max(p.2), reg.3.max(p.3));
            r.bases.clear();
            r.line.px.clear();
            r.gone = None;
        }
        let widths = match &self.glide {
            Some(g) => [g.from, g.to],
            None => [self.sm.width.value; 2],
        };
        r.bases.retain(|b| widths.contains(&b.w));
        let missing: Vec<f32> = widths[..if widths[0] == widths[1] { 1 } else { 2 }]
            .iter()
            .copied()
            .filter(|w| r.bases.iter().all(|b| b.w != *w))
            .collect();
        let line = active_line_index(
            &self.lyrics_res.synced,
            self.media_snap.live_position_secs(),
        )
        .filter(|_| {
            lyric_ticker_active(
                &self.lyrics_res,
                self.show_lyrics,
                self.media_snap.is_playing,
            )
        });
        if missing.is_empty() && !r.line.px.is_empty() && r.line.idx == line {
            return Some(());
        }
        let f = self.frame();
        let mut hits = std::mem::take(&mut self.hits);
        let live_w = self.sm.width.value;
        let glows = self.cfg.on(Flag::Glow)
            && self.cfg.style == IslandStyle::TopEdge
            && !crate::state::REDUCED_MOTION.load(Ordering::Relaxed);
        let canvas = self.canvas_dip().0;
        let mut ok = true;
        for &w in &missing {
            self.sm.width.value = w;
            let mut data = self.shell_data(&f, &[]);
            let mut picture = |k: f32| {
                data.still = Some(k);
                self.d2d.capture(r.part, || {
                    draw_shell(&self.d2d, &self.sm, &self.cfg, &data, canvas, &mut hits)
                })
            };
            let low = picture(if glows { BREATH_LOW } else { 1.0 });
            let high = if glows { picture(1.0) } else { None };
            match (low, hits.moving) {
                (Some(low), Some(m)) => {
                    r.moving = m;
                    r.bases.push(Base { w, low, high });
                }
                _ => ok = false,
            }
        }
        self.sm.width.value = live_w;
        self.hits = hits;
        if ok && (r.line.px.is_empty() || r.line.idx != line) {
            let data = self.shell_data(&f, &[]);
            let px = self.d2d.capture(r.part, || {
                crate::ui::shell::draw_line_alone(&self.d2d, &data, line, &r.moving)
            })?;
            let old = std::mem::replace(&mut r.line, Line { idx: line, px });
            r.gone = Some(old).filter(|o| {
                !o.px.is_empty() && line.is_some_and(|l| l > 0 && o.idx == Some(l - 1))
            });
            r.sliding = true;
        }
        ok.then_some(())
    }

    fn look(&self, r: &Rest) -> Look {
        let t = self.started.elapsed().as_secs_f32();
        let s = self.scale();
        let now = self.media_snap.live_position_secs();
        let rows = r
            .line
            .idx
            .and_then(|_| sung_rows(&self.d2d, &self.lyrics_res, now, &r.moving));
        let (n, _, _, max_h) = BARS;
        Look {
            glow: ((breath(t) - BREATH_LOW) / (1.0 - BREATH_LOW) * GLOW_STEPS).round() as u32,
            rows: rows.map(|r| r.map(|r| SungRow { sung: 0.0, ..r })),
            sung: rows.map_or([0; 2], |r| r.map(|r| (r.sung * s * 4.0) as i32)),
            bars: std::array::from_fn(|i| {
                (bar_height(i, n, max_h, t, true) * s * 2.0).round() as i32
            }),
        }
    }

    /// Brings the closed island up to date and shows what changed.
    pub(super) fn step_rest(&mut self) {
        let Some(mut r) = self.rest.take() else {
            return;
        };
        self.apply_glide();
        self.update_region(self.last_badge);
        self.last_part = self.last_region;
        if self.rest_pictures(&mut r).is_none() {
            return;
        }
        let (old, mut new) = (r.look, self.look(&r));
        let s = self.scale();
        let stride = (r.part.2 - r.part.0) as usize;

        // The background, when its glow or width changed.
        let (cw, w) = (self.canvas_dip().0, self.sm.width.value);
        let side = |w: f32| {
            (
                ((cw - w) * 0.5 * s).round() as i32,
                ((cw + w) * 0.5 * s).round() as i32,
            )
        };
        let edges = side(w);
        let moved = edges != r.edges;
        let was_sliding = std::mem::replace(&mut r.sliding, false);
        if !moved && !was_sliding {
            // The bars get by with half of the frames the words need.
            self.rest_frame = self.rest_frame.wrapping_add(1);
            if r.line.idx.is_some() && !self.rest_frame.is_multiple_of(2) {
                new.bars = old.bars;
            }
        } else if !r.back.is_empty() {
            // One thing at a time.
            new.glow = old.glow;
        }
        let fresh = moved || r.back.is_empty() || new.glow != old.glow && r.bases[0].high.is_some();
        if fresh {
            let base = |w: f32| r.bases.iter().find(|b| b.w == w);
            let (a, b, k) = match &self.glide {
                Some(g) => (base(g.from), base(g.to), (w - g.from) / (g.to - g.from)),
                None => (base(w), None, 0.0),
            };
            let Some(a) = a else { return };
            let ends = |b: &Base| {
                let e = side(b.w);
                (e.0 - r.part.0, e.1 - r.part.0)
            };
            let at = (edges.0 - r.part.0, edges.1 - r.part.0);
            stretch(
                &mut r.back,
                stride,
                at,
                (CAP * s) as i32,
                (a, ends(a)),
                b.map(|b| (b, ends(b))),
                (k * 256.0) as u32,
                (new.glow as f32 / GLOW_STEPS * 256.0) as u32,
            );
        }

        // The text.
        let m = r.moving;
        let now = self.media_snap.live_position_secs();
        let (up, gone, here) = match r.line.idx {
            Some(i) => slide_at(&self.lyrics_res.synced, i, now),
            None => (1.0, 0.0, 1.0),
        };
        r.sliding = here < 1.0;
        let inset = 46.0 * s;
        let whole = fresh || r.sliding || was_sliding;
        let rows_y = {
            let t = m.text;
            let mid = if new.rows.is_some_and(|r| r[1].w > 0.0) {
                t.y + t.h * 0.5
            } else {
                t.y + t.h
            };
            [
                ((t.y * s).floor() as i32, (mid * s).floor() as i32),
                ((mid * s).floor() as i32, ((t.y + t.h) * s).floor() as i32),
            ]
        };
        let trim = (r.part.0, r.part.2);
        let text_x = (
            (edges.0 as f32 + inset) as i32,
            (edges.1 as f32 - (w - self.content_w(w)) * s - inset).ceil() as i32,
        );
        let mut shown = Vec::with_capacity(2);
        if whole {
            r.front.clone_from(&r.back);
            let area = (
                text_x.0.max(trim.0),
                rows_y[0].0,
                text_x.1.min(trim.1),
                rows_y[1].1.min(r.part.3),
            );
            let travel = m.text.h * SLIDE * s;
            if let Some(g) = r.gone.as_ref().filter(|_| gone > 0.0) {
                lay(&mut r.front, &g.px, r.part, area, -travel * up, |_, _| gone);
            }
            if gone <= 0.0 {
                r.gone = None;
            }
            let sung_to = |y: i32| {
                let i = (y >= rows_y[0].1) as usize;
                new.rows
                    .map(|rows| rows[i].x * s + new.sung[i] as f32 / 4.0)
            };
            let down = travel * (1.0 - here);
            lay(
                &mut r.front,
                &r.line.px,
                r.part,
                area,
                down,
                |x, y| match sung_to(y) {
                    Some(to) => here * (UNSUNG + (1.0 - UNSUNG) * (to - x as f32).clamp(0.0, 1.0)),
                    None => here,
                },
            );
        } else if new.sung != old.sung {
            for (i, (y0, y1)) in rows_y.into_iter().enumerate() {
                let Some(rows) = new.rows else { break };
                let edge = |q: i32| rows[i].x * s + q as f32 / 4.0;
                let (from, to) = (
                    edge(new.sung[i].min(old.sung[i])) - 1.0,
                    edge(new.sung[i].max(old.sung[i])) + 1.0,
                );
                let area = (
                    from.max(text_x.0 as f32) as i32,
                    y0,
                    (to.ceil() as i32).min(text_x.1),
                    y1.min(r.part.3),
                );
                if new.sung[i] == old.sung[i] || area.2 <= area.0 {
                    continue;
                }
                copy(&mut r.front, &r.back, r.part, area);
                let to = edge(new.sung[i]);
                lay(&mut r.front, &r.line.px, r.part, area, 0.0, |x, _| {
                    UNSUNG + (1.0 - UNSUNG) * (to - x as f32).clamp(0.0, 1.0)
                });
                shown.push(area);
            }
        }

        // The bars.
        if whole || new.bars != old.bars {
            let (n, bar_w, gap, max_h) = BARS;
            // They keep their distance from the right end.
            let x = edges.1 as f32 - (w - self.content_w(w) + 38.0) * s;
            let cy = m.bars.1 * s;
            let area = (
                (x as i32 - 1).max(trim.0),
                ((cy - max_h * 0.5 * s) as i32 - 1).max(0),
                ((x + n as f32 * (bar_w + gap) * s) as i32 + 1).min(trim.1),
                ((cy + max_h * 0.5 * s) as i32 + 2).min(r.part.3),
            );
            if !whole {
                copy(&mut r.front, &r.back, r.part, area);
            }
            let (cr, cg, cb) = self.accent_rgb();
            let col = rgba(cr, cg, cb, 1.0);
            let rgb = |c| {
                let c = crate::ui::theme::themed(c);
                [c.r, c.g, c.b]
            };
            let (top, bottom) = (rgb(crate::ui::shell::lighten(col, 0.35)), rgb(col));
            let mut canvas = Canvas {
                px: &mut r.front,
                w: stride,
            };
            for (i, h) in new.bars.iter().enumerate() {
                let (bx, h) = (x + i as f32 * (bar_w + gap) * s, *h as f32 * 0.5);
                canvas.bar(
                    bx - r.part.0 as f32,
                    cy - h * 0.5 - r.part.1 as f32,
                    bar_w * s,
                    h,
                    top,
                    bottom,
                );
            }
            shown.push(area);
        }
        if whole {
            // Both the old and the new outline, with the parts beside it.
            let ear = (46.0 * s) as i32;
            let (l, right) = (edges.0.min(r.edges.0) - ear, edges.1.max(r.edges.1) + ear);
            shown = vec![(l.max(trim.0), r.part.1, right.min(trim.1), r.part.3)];
        }
        for a in shown {
            self.d2d.show(a, &r.front, r.part);
        }
        r.edges = edges;
        r.look = new;
        self.rest = Some(r);
    }

    /// The island's width without the marks at its right end.
    fn content_w(&self, w: f32) -> f32 {
        let dots = self.sensors.mic as u8 + self.sensors.camera as u8;
        w - crate::ui::shell::agent_dot_w(&self.live_info, &self.stage())
            - crate::ui::shell::awake_mark_w(&self.live_info)
            - if dots > 0 {
                6.0 + 9.0 * dots as f32
            } else {
                0.0
            }
    }
}

/// Is a line about to slide in, or sliding in right now?
pub(super) fn line_sliding(lines: &[crate::modules::lyrics::LrcLine], now: f64) -> bool {
    let at = now + crate::modules::lyrics::lyric_lead();
    let since = |i: usize| at - lines[i].time_secs;
    match active_line_index(lines, now) {
        None => lines.first().is_some_and(|l| l.time_secs - at < 0.05),
        Some(i) => since(i) < 0.42 || i + 1 < lines.len() && since(i + 1) > -0.05,
    }
}

/// The island between the edges `at`, made from `a` and, `k` of the way (0..=256), from `b`. The
/// last `cap` pixels stay with the right edge, the rest with the left one. `glow` is 0..=256.
#[allow(clippy::too_many_arguments)]
fn stretch(
    out: &mut Vec<u32>,
    stride: usize,
    at: (i32, i32),
    cap: i32,
    a: (&Base, (i32, i32)),
    b: Option<(&Base, (i32, i32))>,
    k: u32,
    glow: u32,
) {
    let column = |x: i32, e: (i32, i32)| -> usize {
        let c = if x >= at.1 - cap {
            e.1 + (x - at.1)
        } else {
            (e.0 + (x - at.0)).min(e.1 - cap)
        };
        // There is nothing outside.
        if c < 0 || c >= stride as i32 {
            usize::MAX
        } else {
            c as usize
        }
    };
    let columns: Vec<(usize, usize)> = (0..stride as i32)
        .map(|x| (column(x, a.1), b.map_or(usize::MAX, |b| column(x, b.1))))
        .collect();
    let pick = |base: &Base, row: usize, c: usize| -> u32 {
        if c == usize::MAX {
            return 0;
        }
        let low = base.low[row + c];
        base.high
            .as_ref()
            .map_or(low, |h| mix(low, h[row + c], glow))
    };
    out.clear();
    for row in (0..a.0.low.len()).step_by(stride) {
        out.extend(columns.iter().map(|&(ca, cb)| {
            let pa = pick(a.0, row, ca);
            match b {
                Some((b, _)) => mix(pa, pick(b, row, cb), k),
                None => pa,
            }
        }));
    }
}

/// Lays `area` of the picture `top` over `front`, moved `down` pixels, each pixel as strong as
/// `alpha(x, y)` says. All in pixels of the window; both pictures show `part` of it.
fn lay(
    front: &mut [u32],
    top: &[u32],
    part: Part,
    area: Part,
    down: f32,
    alpha: impl Fn(i32, i32) -> f32,
) {
    let stride = (part.2 - part.0) as usize;
    let rows = top.len() / stride.max(1);
    let (whole, frac) = (down.floor(), ((down - down.floor()) * 256.0) as u32);
    let pixel = |x: usize, y: i32| {
        if y < 0 || y as usize >= rows {
            0
        } else {
            top[y as usize * stride + x]
        }
    };
    for y in area.1..area.3 {
        let from = y - part.1 - whole as i32;
        for x in area.0..area.2 {
            let col = (x - part.0) as usize;
            let c = pixel(col, from);
            let c = if frac == 0 {
                c
            } else {
                mix(c, pixel(col, from - 1), frac)
            };
            if c != 0 {
                let dst = &mut front[(y - part.1) as usize * stride + col];
                *dst = over(*dst, fade(c, (alpha(x, y) * 256.0) as u32));
            }
        }
    }
}

fn copy(front: &mut [u32], back: &[u32], part: Part, area: Part) {
    let stride = (part.2 - part.0) as usize;
    for y in area.1..area.3 {
        let row = (y - part.1) as usize * stride;
        let (a, b) = (
            row + (area.0 - part.0) as usize,
            row + (area.2 - part.0) as usize,
        );
        front[a..b].copy_from_slice(&back[a..b]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_slides_only_around_its_start() {
        let lead = crate::modules::lyrics::lyric_lead();
        let lines: Vec<_> = [10.0, 20.0]
            .map(|t| crate::modules::lyrics::LrcLine {
                time_secs: t,
                text: "x".into(),
                ..Default::default()
            })
            .into();
        for (at, want) in [
            (5.0, false),
            (9.97, true),
            (10.1, true),
            (15.0, false),
            (19.97, true),
            (20.3, true),
            (25.0, false),
        ] {
            assert_eq!(line_sliding(&lines, at - lead), want, "{at}");
        }
    }

    #[test]
    fn text_moves_by_parts_of_a_pixel() {
        // One white pixel in a picture of 1 x 4.
        let top = [0, 0xFFFF_FFFF, 0, 0];
        let part = (5, 0, 6, 4);
        let mut f = [0xFF00_0000u32; 4];
        lay(&mut f, &top, part, part, 1.5, |_, _| 1.0);
        assert_eq!(f[1], 0xFF00_0000);
        assert!(
            (0x78..0x88).contains(&(f[2] & 0xFF)) && (0x78..0x88).contains(&(f[3] & 0xFF)),
            "{f:x?}"
        );
    }

    #[test]
    fn a_wider_island_keeps_both_ends() {
        // Ten pixels: 'left' colours 1.., a plain middle 5, right end 8, 9.
        let base = Base {
            w: 0.0,
            low: vec![0, 1, 2, 5, 5, 5, 8, 9, 0, 0],
            high: None,
        };
        let mut out = Vec::new();
        stretch(&mut out, 10, (1, 9), 2, (&base, (1, 8)), None, 0, 0);
        assert_eq!(out, [0, 1, 2, 5, 5, 5, 8, 8, 9, 0]);
    }
}
