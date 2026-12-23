//! What the full-screen lyrics window shows.

use super::*;
use crate::modules::lyrics::lyric_lead;

pub fn draw_big_lyrics(
    d2d: &D2dRenderer,
    media: &MediaSnapshot,
    lyrics: &LyricsResult,
    accent: D2D1_COLOR_F,
    (w, h): (f32, f32),
    hits: &mut UiHitMap,
) {
    hits.clear();
    d2d.fill_rect(0.0, 0.0, w, h, rgba(8, 8, 12, 1.0));
    d2d.fill_glow(w * 0.2, h * 0.1, w * 0.6, h * 0.7, with_alpha(accent, 0.22));
    d2d.fill_glow(w * 0.85, h * 0.95, w * 0.5, h * 0.6, with_alpha(accent, 0.14));
    let head = if media.artist.is_empty() { media.title.clone() } else { format!("{}  ·  {}", media.title, media.artist) };
    d2d.draw_text(&head, 40.0, 28.0, w - 80.0, 26.0, TEXT_SECONDARY, &d2d.font_semibold, 1);
    d2d.draw_text("Esc to close  ·  Space to pause  ·  click a line to jump there", 40.0, h - 44.0, w - 80.0, 18.0, TEXT_MUTED, &d2d.font_tiny, 1);

    // The largest ready-made font, scaled up around each line's centre.
    let font = &d2d.font_hero;
    let zoom = (h / 1080.0 * 1.5).clamp(1.0, 2.6);
    let max_w = w * 0.84 / zoom;
    let lines = &lyrics.synced;
    if lines.is_empty() {
        let msg = if lyrics.loading { "Looking for lyrics…" } else { "No timed lyrics for this track" };
        d2d.draw_text(msg, 0.0, 0.0, w, h, TEXT_MUTED, &d2d.font_title, 1);
        return;
    }
    let pos = media.live_position_secs();
    let active = active_line_index(lines, pos);
    let slide = active.map_or(1.0, |a| ease_out(((pos + lyric_lead() - lines[a].time_secs) / 0.38) as f32));
    // Before the first line the list waits one step below the middle.
    let centre = active.map_or(-1.0, |a| a as f32 - (1.0 - slide));
    let row = h * 0.135;
    for (i, line) in lines.iter().enumerate() {
        let off = i as f32 - centre;
        if off.abs() > 3.4 {
            continue;
        }
        let cy = h * 0.5 + off * row;
        let focus = (1.0 - off.abs()).clamp(0.0, 1.0);
        let size = zoom * (0.62 + 0.38 * focus);
        let raw = if line.text.is_empty() { "♪" } else { line.text.as_str() };
        let text = fit_text(d2d, raw, font, max_w);
        let tw = d2d.measure_text(&text, font);
        let r = Rect::new(w * 0.5 - tw * size * 0.5, cy - row * 0.3, tw * size, row * 0.6);
        let hov = hits.hovered(r);
        let fade = (1.0 - off.abs() / 3.6).clamp(0.0, 1.0);
        let dim = with_alpha(if hov { TEXT_PRIMARY } else { TEXT_SECONDARY }, fade * (0.55 + 0.1 * focus));
        d2d.set_scale_around(size, w * 0.5, cy);
        let x = w * 0.5 - tw * 0.5;
        d2d.draw_text(&text, x - 20.0, cy - 30.0, tw + 40.0, 60.0, dim, font, 1);
        if Some(i) == active && !line.text.is_empty() {
            let span = lines.get(i + 1).map_or(5.0, |n| n.time_secs - line.time_secs);
            let px = sung_px(d2d, line, &text, font, pos + lyric_lead() - line.time_secs, span);
            d2d.push_clip(x - 2.0, cy - 30.0, px + 2.0, 60.0);
            d2d.draw_text(&text, x - 20.0, cy - 30.0, tw + 40.0, 60.0, mix(accent, TEXT_PRIMARY, 0.55), font, 1);
            d2d.pop_clip();
        }
        d2d.set_scale_around(1.0, 0.0, 0.0);
        if let Some(t) = lyrics.translated.get(i).filter(|t| !t.is_empty() && focus > 0.3) {
            let t = fit_text(d2d, t, &d2d.font_title, w * 0.8);
            d2d.draw_text(&t, w * 0.1, cy + row * 0.26, w * 0.8, 30.0, with_alpha(TEXT_SECONDARY, focus * 0.9), &d2d.font_title, 1);
        }
        hits.push(r, UiAction::SeekLyric((line.time_secs * 1000.0) as u32));
    }
}
