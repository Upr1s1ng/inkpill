//! Mirrored Windows notifications: the peek's text and logo, and the list behind the bell.

use super::*;
use crate::modules::notifications::{logo, Row, Toast};

/// Second and third line of a notification peek, split where the text breaks.
pub fn toast_text(d2d: &D2dRenderer, cfg: &AppConfig, t: &Toast) -> String {
    let text = if t.body.is_empty() || t.title == t.app {
        t.body.clone()
    } else {
        format!("{} · {}", t.app, t.body)
    };
    let w = cfg.peek_width - 66.0 - TOAST_TRAIL;
    match wrap_two(d2d, &text, &d2d.font_small, w) {
        (a, Some(b)) => format!("{a}\n{b}"),
        (a, None) => a,
    }
}

/// Fills the first line and puts the rest, trimmed to fit, on a second one.
fn wrap_two(d2d: &D2dRenderer, text: &str, font: &TextFormat, w: f32) -> (String, Option<String>) {
    if d2d.measure_text(text, font) <= w {
        return (text.to_string(), None);
    }
    let cut = text
        .char_indices()
        .filter(|(i, c)| *i > 0 && c.is_whitespace())
        .map(|(i, _)| i)
        .take_while(|i| d2d.measure_text(&text[..*i], font) <= w)
        .last();
    match cut {
        Some(i) => (
            text[..i].trim_end().to_string(),
            Some(fit_text(d2d, text[i..].trim_start(), font, w)),
        ),
        None => (fit_text(d2d, text, font, w), None),
    }
}

/// Room for the buttons at the right end of the peek.
pub(super) const TOAST_TRAIL: f32 = 108.0;

/// The app's own logo; its first letter while there is none.
pub(super) fn draw_app_logo(d2d: &D2dRenderer, app: &str, aumid: &str, r: Rect) {
    if let Some(b) = small_picture(d2d, &format!("logo:{aumid}"), || logo(aumid)) {
        d2d.draw_bitmap_rounded(&b, r.x, r.y, r.w, r.h, r.h * 0.22, 1.0);
        return;
    }
    let col = name_color(app);
    let initial: String = app
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    if r.h > 30.0 {
        badge(d2d, r, col);
        d2d.draw_text(
            &initial,
            r.x,
            r.y,
            r.w,
            r.h,
            lighten(col, 0.45),
            &d2d.font_title,
            1,
        );
    } else {
        d2d.fill_round_rect(r.x, r.y, r.w, r.h, r.h * 0.28, with_alpha(col, 0.24));
        d2d.draw_text(
            &initial,
            r.x,
            r.y,
            r.w,
            r.h,
            lighten(col, 0.25),
            &d2d.font_tiny,
            1,
        );
    }
}

pub(super) fn draw_alerts(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let list = &data.live.toasts;
    card(d2d, b);
    d2d.draw_text(
        "Notifications",
        b.x + 14.0,
        b.y + 8.0,
        200.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    if list.items().is_empty() {
        draw_icon_bell(d2d, b.cx(), b.cy() - 22.0, 12.0, TEXT_MUTED);
        let line = if data.live.toast_denied {
            "Windows doesn't let Inkpill read them"
        } else {
            "Nothing here"
        };
        d2d.draw_text(
            line,
            b.x,
            b.cy(),
            b.w,
            20.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            1,
        );
        let sub = if data.live.toast_denied {
            "Allow it under Windows Settings > Privacy & security > Notifications"
        } else {
            "New ones stay on this list until Inkpill closes"
        };
        d2d.draw_text(
            sub,
            b.x,
            b.cy() + 20.0,
            b.w,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
        return;
    }
    button(
        d2d,
        hits,
        Rect::new(b.x + b.w - 78.0, b.y + 8.0, 66.0, 22.0),
        "Clear all",
        Btn::Secondary,
        UiAction::ToastsClear,
    );

    let area = Rect::new(b.x + 8.0, b.y + 38.0, b.w - 16.0, b.h - 44.0);
    const ROW: f32 = 30.0;
    let rows = list.rows();
    let fit = (area.h / ROW).floor().max(1.0) as usize;
    hits.scroll_area = Some(area);
    hits.scroll_max = rows.len().saturating_sub(fit);
    let start = data.scroll.min(hits.scroll_max);
    for (n, row) in rows.iter().skip(start).take(fit).enumerate() {
        let r = Rect::new(area.x, area.y + n as f32 * ROW, area.w, ROW - 2.0);
        match *row {
            Row::App(i, count) => {
                let t = &list.items()[i];
                draw_app_logo(
                    d2d,
                    &t.app,
                    &t.aumid,
                    Rect::new(r.x + 8.0, r.cy() - 9.0, 18.0, 18.0),
                );
                d2d.draw_text(
                    &t.app,
                    r.x + 34.0,
                    r.y,
                    r.w - 120.0,
                    r.h,
                    TEXT_SECONDARY,
                    &d2d.font_semibold,
                    0,
                );
                let muted = Rect::new(r.x + r.w - 32.0, r.y, 28.0, r.h);
                if hits.hovered(r) {
                    let col = if hits.hovered(muted) {
                        ROSE
                    } else {
                        TEXT_MUTED
                    };
                    draw_icon_speaker(d2d, muted.cx(), muted.cy(), 5.6, col, true);
                    hits.push(muted, UiAction::ToastMute(t.id));
                } else if count > 1 {
                    d2d.draw_text(
                        &count.to_string(),
                        muted.x - 20.0,
                        r.y,
                        40.0,
                        r.h,
                        TEXT_MUTED,
                        &d2d.font_tiny,
                        2,
                    );
                }
            }
            Row::Toast(i) => draw_row(d2d, data, &list.items()[i], r, hits),
        }
    }
    if start < hits.scroll_max {
        d2d.draw_text(
            &format!("+{}", hits.scroll_max - start),
            b.x + b.w - 130.0,
            b.y + 8.0,
            44.0,
            22.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }
}

fn draw_row(d2d: &D2dRenderer, data: &ShellData<'_>, t: &Toast, r: Rect, hits: &mut UiHitMap) {
    let hov = hits.hovered(r);
    if hov {
        d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, CARD_BG_HOVER);
    }
    hits.push(r, UiAction::ToastOpen(t.id));
    let mut right = r.x + r.w - 8.0;
    if hov {
        let x = Rect::new(right - 24.0, r.y, 28.0, r.h);
        draw_icon_x(
            d2d,
            x.cx(),
            x.cy(),
            3.5,
            if hits.hovered(x) { ROSE } else { TEXT_MUTED },
        );
        hits.push(x, UiAction::ToastForget(t.id));
    } else {
        d2d.draw_text(
            &crate::util::past_label(t.at),
            right - 70.0,
            r.y,
            70.0,
            r.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }
    right -= 78.0;
    if t.code.is_some() {
        let done = data.live.copied == Some(t.id);
        let c = Rect::new(right - 80.0, r.y + 3.0, 80.0, r.h - 6.0);
        button(
            d2d,
            hits,
            c,
            if done { "Copied" } else { "Copy code" },
            Btn::Tinted(if done { EMERALD } else { SKY }),
            UiAction::CopyCode(t.id),
        );
        right = c.x - 8.0;
    }
    let x = r.x + 34.0;
    let room = right - x;
    let title = fit_text(
        d2d,
        &t.title,
        &d2d.font_small,
        if t.body.is_empty() { room } else { room * 0.45 },
    );
    let tw = d2d.measure_text(&title, &d2d.font_small) + 2.0;
    d2d.draw_as_is(
        &title,
        x,
        r.y,
        tw + 4.0,
        r.h,
        TEXT_PRIMARY,
        &d2d.font_small,
        0,
    );
    let left = room - tw - 10.0;
    if !t.body.is_empty() && left > 24.0 {
        d2d.draw_as_is(
            &fit_text(d2d, &t.body, &d2d.font_small, left),
            x + tw + 10.0,
            r.y,
            left + 4.0,
            r.h,
            TEXT_MUTED,
            &d2d.font_small,
            0,
        );
    }
}
