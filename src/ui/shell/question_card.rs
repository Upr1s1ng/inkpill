//! The card of a question that a script asks (`modules::question`).

use super::*;
use crate::modules::activity::Card;

const ASK_W: f32 = 480.0;
const PAD: f32 = 18.0;
const ROW: f32 = 20.0;
const TOP: f32 = 15.0;
/// Rows of the question itself.
const ROWS: usize = 4;

pub fn question_rows(d2d: &D2dRenderer, text: &str) -> Vec<String> {
    let f = &d2d.font_semibold;
    let mut rows: Vec<String> = Vec::new();
    // Whole words where they fit, else wherever the row ends.
    for word in text.split_whitespace() {
        for (i, part) in crate::modules::agents::wrap(word, ASK_W - 2.0 * PAD - 34.0, |c| {
            d2d.measure_text(c.encode_utf8(&mut [0; 4]), f)
        })
        .into_iter()
        .enumerate()
        {
            let joined = rows
                .last()
                .map(|r| format!("{r} {part}"))
                .filter(|j| i == 0 && d2d.measure_text(j, f) <= ASK_W - 2.0 * PAD - 34.0);
            match (joined, rows.last_mut()) {
                (Some(j), Some(last)) => *last = j,
                _ => rows.push(part),
            }
        }
    }
    if rows.len() > ROWS {
        rows.truncate(ROWS);
        rows[ROWS - 1].push('…');
    }
    rows
}

pub fn question_size(rows: usize) -> (f32, f32) {
    (
        ASK_W,
        TOP + rows.clamp(1, ROWS) as f32 * ROW + 20.0 + 32.0 + 26.0,
    )
}

/// The question and its buttons. All look the same: none is recommended.
pub(super) fn draw_question(d2d: &D2dRenderer, c: &Card, b: Rect, hits: &mut UiHitMap) {
    let ready = c.shown.elapsed() >= crate::modules::agents::ASK_GUARD;
    // A bubble with a question mark.
    d2d.fill_round_rect(
        b.x + PAD,
        b.y + TOP - 1.0,
        24.0,
        24.0,
        8.0,
        with_alpha(SKY, 0.20),
    );
    d2d.draw_text(
        "?",
        b.x + PAD,
        b.y + TOP - 2.0,
        24.0,
        24.0,
        SKY,
        &d2d.font_semibold,
        1,
    );
    let tx = b.x + PAD + 34.0;
    let mut y = b.y + TOP;
    for row in &c.rows {
        d2d.draw_as_is(
            row,
            tx,
            y,
            b.x + b.w - PAD - tx + 4.0,
            ROW,
            TEXT_PRIMARY,
            &d2d.font_semibold,
            0,
        );
        y += ROW;
    }
    d2d.draw_text(
        "Asked by a script on this PC",
        tx,
        y,
        240.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    if c.more > 0 {
        d2d.draw_text(
            &format!("+{}", c.more),
            b.x + b.w - PAD - 60.0,
            y,
            60.0,
            16.0,
            TEXT_SECONDARY,
            &d2d.font_tiny,
            2,
        );
    }
    y += 20.0 + 9.0;
    let gap = 8.0;
    let n = c.buttons.len().max(1) as f32;
    let bw = (b.w - 2.0 * PAD - gap * (n - 1.0)) / n;
    let layered = d2d.push_opacity(if ready { 1.0 } else { 0.45 });
    for (i, label) in c.buttons.iter().enumerate() {
        let r = Rect::new(b.x + PAD + i as f32 * (bw + gap), y, bw, 32.0);
        let label = fit_text(d2d, label, &d2d.font_semibold, bw - 16.0);
        button(
            d2d,
            hits,
            r,
            &label,
            Btn::Secondary,
            UiAction::AnswerQuestion(c.id, i as u8),
        );
    }
    if layered {
        d2d.pop_layer();
    }
}
