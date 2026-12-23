//! Fitting, wrapping and sweeping lyric text, and the line on the resting island.

use super::*;

/// `text` shortened at a word boundary (with "…") so it fits `max_w`; never cuts a word in half
/// unless a single word is wider than the space.
pub fn fit_text(
    d2d: &D2dRenderer,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    max_w: f32,
) -> String {
    if d2d.measure_text(text, font) <= max_w {
        return text.to_string();
    }
    let ends: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    for &e in ends.iter().rev() {
        let cand = format!(
            "{}…",
            text[..e].trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—".contains(c))
        );
        if d2d.measure_text(&cand, font) <= max_w {
            return cand;
        }
    }
    let mut cut: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    while let Some(i) = cut.pop() {
        let cand = format!("{}…", &text[..i]);
        if i == 0 || d2d.measure_text(&cand, font) <= max_w {
            return cand;
        }
    }
    text.to_string()
}

/// Splits a lyric that is too wide for one line into two balanced lines (at a space).
/// `None` for the second line means the text fits on one.
pub fn wrap_lyric(
    d2d: &D2dRenderer,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    max_w: f32,
) -> (String, Option<String>) {
    if d2d.measure_text(text, font) <= max_w {
        return (text.to_string(), None);
    }
    let spaces: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    let mut best: Option<(f32, usize)> = None;
    for &i in &spaces {
        let (a, b) = (text[..i].trim_end(), text[i..].trim_start());
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let worst = d2d.measure_text(a, font).max(d2d.measure_text(b, font));
        if best.is_none_or(|(w, _)| worst < w) {
            best = Some((worst, i));
        }
    }
    match best {
        Some((_, i)) => (
            text[..i].trim_end().to_string(),
            Some(fit_text(d2d, text[i..].trim_start(), font, max_w)),
        ),
        None => (fit_text(d2d, text, font, max_w), None),
    }
}

/// Pixels of `text` (what is drawn of `line`) sung `t` seconds after the line began: by the word
/// times when the lyrics have them, else estimated.
pub(super) fn sung_px(
    d2d: &D2dRenderer,
    line: &crate::modules::lyrics::LrcLine,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    t: f64,
    span: f64,
) -> f32 {
    if line.words.is_empty() || text != line.text {
        return karaoke_px(d2d, text, font, t, span);
    }
    let (from, to, f) = word_at(&line.words, text.len(), line.time_secs + t, line.time_secs + span);
    let x = |i: usize| if i == 0 { 0.0 } else { d2d.measure_text(&text[..i], font) };
    x(from) + (x(to) - x(from)) * f
}

/// Byte range of the word being sung at `now` and how far through it is (0..1).
fn word_at(words: &[(f64, usize)], len: usize, now: f64, line_end: f64) -> (usize, usize, f32) {
    let Some(k) = words.iter().rposition(|w| w.0 <= now) else {
        return (0, 0, 0.0);
    };
    let (t0, from) = words[k];
    // Nothing says when the last word ends; few last longer than this.
    let (t1, to) = words.get(k + 1).copied().unwrap_or((line_end.min(t0 + 1.2), len));
    (from, to.max(from), ((now - t0) / (t1 - t0).max(0.05)).clamp(0.0, 1.0) as f32)
}

/// Pixels of `text` that have been "sung" `t` seconds into a line lasting `span` seconds.
/// Words get time in proportion to their length, so the lit edge sweeps word by word.
fn karaoke_px(
    d2d: &D2dRenderer,
    text: &str,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    t: f64,
    span: f64,
) -> f32 {
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                words.push((s, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        words.push((s, text.len()));
    }
    if words.is_empty() {
        return 0.0;
    }
    // Singers rarely fill the whole gap before the next line.
    // Singers start a beat after the timestamp and rarely fill the whole gap, and the lit
    // edge must trail the voice rather than run ahead of it.
    let t = t - 0.12;
    let sing = (span * 0.74).clamp(0.8, 12.0);
    let weights: Vec<f32> = words
        .iter()
        .map(|&(s, e)| text[s..e].chars().count() as f32 + 1.2)
        .collect();
    let total: f32 = weights.iter().sum();
    let p = ((t / sing) as f32).clamp(0.0, 1.0) * total;
    let mut acc = 0.0;
    for (k, &(s, e)) in words.iter().enumerate() {
        if p <= acc + weights[k] {
            let f = ((p - acc) / weights[k]).clamp(0.0, 1.0);
            let x0 = d2d.measure_text(&text[..s], font);
            let x1 = d2d.measure_text(&text[..e], font);
            return x0 + (x1 - x0) * f;
        }
        acc += weights[k];
    }
    d2d.measure_text(text, font)
}

/// Current synced lyric line, sliding up and crossfading as lines change.
/// Returns false when there is nothing to show (caller falls back to the title).
/// `max_w` is the widest text the island will ever grow to fit; lines are trimmed to it (not to
/// the live, still-gliding width) so a long line is never cropped and then suddenly restored.
pub(super) fn draw_lyric_ticker(
    d2d: &D2dRenderer,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    max_w: f32,
) -> bool {
    if !lyric_ticker_active(data.lyrics, data.show_lyrics, data.media.is_playing) {
        return false;
    }
    let lines = &data.lyrics.synced;
    // Lead slightly so the line lands as it's sung, not after.
    let pos = data.media.live_position_secs() + crate::modules::lyrics::lyric_lead();
    // (active_line_index applies the same lead itself.)
    let Some(idx) = active_line_index(lines, data.media.live_position_secs()) else {
        return false;
    };
    // Instrumental gaps show the track title instead of an empty bar.
    let text_of = |i: usize| -> String {
        let t = lines[i].text.trim();
        (if t.is_empty() {
            data.media.title.as_str()
        } else {
            t
        })
        .to_string()
    };
    // Lines wider than the island wrap onto a second row (the island grows taller).
    let split = |s: &str| wrap_lyric(d2d, s, d2d.lyric_font(), max_w);
    const DUR: f64 = 0.38;
    let p = ((pos - lines[idx].time_secs) / DUR).clamp(0.0, 1.0) as f32;
    // easeOutCubic
    let e = 1.0 - (1.0 - p).powi(3);
    let travel = h * 0.55;
    let ink = data.accent_text(0.32);
    // The island is resized to fit the line, so centre it; the box is never narrower than the
    // text, which keeps it from being ellipsised while the width is still catching up.
    // One row of text; `lit` = sung pixels (karaoke) when given.
    let row = |text: &str, bx: f32, ry: f32, bw: f32, rh: f32, col: D2D1_COLOR_F, lit: Option<f32>| {
        let font = d2d.lyric_font();
        match lit {
            Some(px) => {
                let tw = d2d.measure_text(text, font);
                d2d.draw_text(text, bx, ry, bw, rh, with_alpha(col, col.a * 0.42), font, 1);
                let left = bx + (bw - tw) * 0.5;
                d2d.push_clip(left - 2.0, ry, px + 2.0, rh);
                d2d.draw_text(text, bx, ry, bw, rh, col, font, 1);
                d2d.pop_clip();
            }
            None => d2d.draw_text(text, bx, ry, bw, rh, col, font, 1),
        }
    };
    let draw_line = |full: &str, dy: f32, col: D2D1_COLOR_F, lit: Option<f32>| {
        let font = d2d.lyric_font();
        let (text, second) = split(full);
        let text = text.as_str();
        if let Some(s2) = second {
            let hh = h * 0.5;
            let (w1, w2) = (d2d.measure_text(text, font), d2d.measure_text(&s2, font));
            let bw = (w1.max(w2) + 6.0).max(w);
            let bx = x + (w - bw) * 0.5;
            // `lit` is a fraction of the whole line here; spread it over both rows.
            let sung = lit.map(|f| f * (w1 + w2));
            row(text, bx, y + dy, bw, hh + 2.0, col, sung.map(|v| v.min(w1)));
            row(
                &s2,
                bx,
                y + dy + hh - 2.0,
                bw,
                hh + 2.0,
                col,
                sung.map(|v| (v - w1).max(0.0)),
            );
            return;
        }
        let tw0 = d2d.measure_text(text, font);
        let bw = (tw0 + 6.0).max(w);
        let bx = x + (w - bw) * 0.5;
        row(text, bx, y + dy, bw, h, col, lit);
    };
    d2d.push_clip(x, y, w, h);
    if e < 1.0 && idx > 0 {
        draw_line(
            &text_of(idx - 1),
            -travel * e,
            with_alpha(ink, (1.0 - e * 2.0).max(0.0)),
            None,
        );
    }
    let a = if idx > 0 { ((e - 0.2) / 0.8).clamp(0.0, 1.0) } else { 1.0 };
    let cur = &text_of(idx);
    let span = lines
        .get(idx + 1)
        .map(|l| l.time_secs - lines[idx].time_secs)
        .unwrap_or(5.0);
    // Only real lyric text is "sung"; the title shown in a gap stays solid.
    // Karaoke runs over the whole line (both rows when it wraps), as a fraction of its width.
    let lit = (!lines[idx].text.trim().is_empty()).then(|| {
        let font = d2d.lyric_font();
        let full = fit_text(d2d, cur, font, f32::MAX);
        let total = d2d.measure_text(&full, font).max(1.0);
        let px = sung_px(d2d, &lines[idx], &full, font, pos - lines[idx].time_secs, span);
        let frac = (px / total).clamp(0.0, 1.0);
        if split(cur).1.is_some() {
            frac
        } else {
            let t1 = split(cur).0;
            frac * d2d.measure_text(&t1, font)
        }
    });
    draw_line(cur, travel * (1.0 - a), with_alpha(ink, a), lit);
    d2d.pop_clip();
    true
}

#[cfg(test)]
mod word_tests {
    use super::word_at;

    #[test]
    fn follows_the_word_times() {
        let w = [(10.0, 0), (10.5, 6), (12.0, 12)];
        assert_eq!(word_at(&w, 16, 9.0, 14.0), (0, 0, 0.0));
        assert_eq!(word_at(&w, 16, 10.25, 14.0), (0, 6, 0.5));
        assert_eq!(word_at(&w, 16, 11.25, 14.0), (6, 12, 0.5));
        assert_eq!(word_at(&w, 16, 13.9, 14.0), (12, 16, 1.0));
        // Two words stamped alike, and a line that ends before its last word.
        assert_eq!(word_at(&[(1.0, 0), (1.0, 4)], 8, 1.0, 0.5).0, 4);
    }
}
