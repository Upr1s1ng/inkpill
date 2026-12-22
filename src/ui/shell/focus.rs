//! Focus tab: Pomodoro, quick timer and stopwatch.

use super::*;

pub(super) fn draw_timer_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let left = Rect::new(b.x, b.y, 230.0, b.h);
    let rx = left.x + left.w + 18.0;
    let rw = b.x + b.w - rx;
    let labels: Vec<&str> = FocusMode::ALL.iter().map(|m| m.label()).collect();
    let active = FocusMode::ALL
        .iter()
        .position(|m| *m == data.focus_mode)
        .unwrap_or(0);
    segmented(
        d2d,
        hits,
        Rect::new(rx, b.y, rw, 28.0),
        &labels,
        active,
        |i| UiAction::SetFocusMode(FocusMode::ALL[i]),
    );
    let body = Rect::new(rx, b.y + 40.0, rw, b.h - 40.0);
    match data.focus_mode {
        FocusMode::Pomodoro => draw_countdown(d2d, data.timer, false, left, body, hits),
        FocusMode::Timer => draw_countdown(d2d, data.quick, true, left, body, hits),
        FocusMode::Stopwatch => draw_stopwatch(d2d, data.stopwatch, left, body, hits),
    }
}

/// Big progress ring in the left card; shared by the countdown and stopwatch modes.
pub(super) fn draw_ring_card(
    d2d: &D2dRenderer,
    left: Rect,
    frac: f32,
    col: D2D1_COLOR_F,
    dot: bool,
) -> (f32, f32, f32) {
    card_tinted(d2d, left, col, 0.16);
    let rc = (left.cx(), left.cy());
    let rad = (left.h * 0.5 - 22.0).min(96.0);
    d2d.draw_circle(rc.0, rc.1, rad, rgba(255, 255, 255, 0.08), 8.0);
    d2d.draw_arc_ring(rc.0, rc.1, rad, -90.0, frac * 360.0, col, 8.0);
    if dot {
        let a = (-90.0 + frac * 360.0f32).to_radians();
        d2d.fill_circle(rc.0 + rad * a.cos(), rc.1 + rad * a.sin(), 6.0, PILL_WHITE);
    }
    (rc.0, rc.1, rad)
}

/// Pomodoro (`quick == false`) and the one-shot timer (`quick == true`).
pub(super) fn draw_countdown(
    d2d: &D2dRenderer,
    t: &TimerState,
    quick: bool,
    left: Rect,
    body: Rect,
    hits: &mut UiHitMap,
) {
    let col = if t.is_break {
        EMERALD
    } else if quick {
        VIOLET
    } else {
        SKY
    };
    let (cx, cy, rad) = draw_ring_card(d2d, left, 1.0 - t.progress(), col, t.running);
    d2d.draw_text(
        &t.formatted_remaining(),
        cx - rad,
        cy - 24.0,
        rad * 2.0,
        40.0,
        TEXT_PRIMARY,
        &d2d.font_hero,
        1,
    );
    d2d.draw_text(
        &t.label,
        cx - rad,
        cy + 16.0,
        rad * 2.0,
        18.0,
        col,
        &d2d.font_semibold,
        1,
    );

    let (rx, rw) = (body.x, body.w);
    let state = if t.running {
        "In progress"
    } else if t.remaining_secs < t.total_secs as f64 {
        "Paused"
    } else {
        "Ready"
    };
    d2d.draw_text(
        state,
        rx,
        body.y,
        rw,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    let sub = if t.running {
        format!("Ends at {}", t.until_done_clock())
    } else {
        format!("Would end at {}", t.until_done_clock())
    };
    d2d.draw_text(
        &sub,
        rx,
        body.y + 24.0,
        rw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    // Pomodoro shows its round pips; the one-shot timer has none, so everything moves up.
    let mut by = body.y + 48.0;
    if !quick {
        for i in 0..t.total_rounds.min(8) {
            let filled = i + 1 < t.round || (i + 1 == t.round && t.is_break);
            let current = i + 1 == t.round && !t.is_break;
            d2d.fill_round_rect(
                rx + i as f32 * 22.0,
                by + 4.0,
                16.0,
                6.0,
                3.0,
                if filled {
                    col
                } else if current {
                    with_alpha(col, 0.45)
                } else {
                    TRACK_BG
                },
            );
        }
        d2d.draw_text(
            &format!("Round {} of {}", t.round, t.total_rounds),
            rx + t.total_rounds.min(8) as f32 * 22.0 + 6.0,
            by - 3.0,
            120.0,
            20.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        by += 22.0;
    }

    let step = if quick { 1 } else { 5 };
    button(
        d2d,
        hits,
        Rect::new(rx, by, 120.0, 36.0),
        if t.running { "Pause" } else { "Start" },
        Btn::Primary,
        UiAction::TimerToggle,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 128.0, by, 84.0, 36.0),
        "Reset",
        Btn::Secondary,
        UiAction::TimerReset,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 220.0, by, 52.0, 36.0),
        &format!("−{step}"),
        Btn::Secondary,
        UiAction::TimerAdjust(-step),
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 280.0, by, 52.0, 36.0),
        &format!("+{step}"),
        Btn::Secondary,
        UiAction::TimerAdjust(step),
    );

    d2d.draw_text(
        if quick { "Start a timer" } else { "Presets" },
        rx,
        by + 46.0,
        rw,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let py = by + 66.0;
    if quick {
        let presets: [(&str, u64); 6] = [
            ("1m", 60),
            ("5m", 300),
            ("10m", 600),
            ("15m", 900),
            ("30m", 1800),
            ("1h", 3600),
        ];
        let gap = 6.0;
        let pw = (rw - gap * 5.0) / 6.0;
        for (i, (lbl, secs)) in presets.iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (pw + gap), py, pw, 32.0);
            let is_cur = t.total_secs == *secs;
            button(
                d2d,
                hits,
                r,
                lbl,
                if is_cur {
                    Btn::Tinted(VIOLET)
                } else {
                    Btn::Secondary
                },
                UiAction::QuickTimer(*secs),
            );
        }
    } else {
        let presets: [(&str, u64, bool); 4] = [
            ("Focus 25", 1500, false),
            ("Deep 50", 3000, false),
            ("Break 5", 300, true),
            ("Long 15", 900, true),
        ];
        let pw = (rw - 3.0 * 8.0) / 4.0;
        for (i, (lbl, secs, brk)) in presets.iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (pw + 8.0), py, pw, 32.0);
            let is_cur = t.total_secs == *secs && t.is_break == *brk;
            button(
                d2d,
                hits,
                r,
                lbl,
                if is_cur {
                    Btn::Tinted(if *brk { EMERALD } else { SKY })
                } else {
                    Btn::Secondary
                },
                UiAction::TimerPreset(*secs, *brk),
            );
        }
    }
}

pub(super) fn draw_stopwatch(d2d: &D2dRenderer, sw: &Stopwatch, left: Rect, body: Rect, hits: &mut UiHitMap) {
    let el = sw.elapsed();
    // One lap of the ring per minute.
    let sweep = (el.as_secs_f32() % 60.0) / 60.0;
    let (cx, cy, rad) = draw_ring_card(
        d2d,
        left,
        if sw.is_idle() { 0.0 } else { sweep.max(0.004) },
        AMBER,
        sw.running,
    );
    d2d.draw_text(
        &format_clock(el),
        cx - rad,
        cy - 24.0,
        rad * 2.0,
        40.0,
        TEXT_PRIMARY,
        &d2d.font_hero,
        1,
    );
    d2d.draw_text(
        &format_centis(el),
        cx - rad,
        cy + 16.0,
        rad * 2.0,
        18.0,
        AMBER,
        &d2d.font_semibold,
        1,
    );

    let (rx, rw) = (body.x, body.w);
    let state = if sw.running {
        "Running"
    } else if sw.is_idle() {
        "Ready"
    } else {
        "Paused"
    };
    d2d.draw_text(
        state,
        rx,
        body.y,
        rw,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    let sub = match sw.laps.len() {
        0 => "Press Lap to mark a split".to_string(),
        1 => "1 lap".to_string(),
        n => format!("{n} laps"),
    };
    d2d.draw_text(
        &sub,
        rx,
        body.y + 24.0,
        rw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    let by = body.y + 48.0;
    button(
        d2d,
        hits,
        Rect::new(rx, by, 120.0, 36.0),
        if sw.running { "Pause" } else { "Start" },
        Btn::Primary,
        UiAction::StopwatchToggle,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 128.0, by, 84.0, 36.0),
        "Lap",
        if sw.running {
            Btn::Secondary
        } else {
            Btn::Tinted(TEXT_MUTED)
        },
        UiAction::StopwatchLap,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 220.0, by, 84.0, 36.0),
        "Reset",
        Btn::Secondary,
        UiAction::StopwatchReset,
    );

    // Newest laps first; the fastest and slowest splits get a colour once there are enough to compare.
    let rows = sw.lap_rows();
    let ly = by + 48.0;
    if rows.is_empty() {
        d2d.draw_text(
            "Laps show up here",
            rx,
            ly + 4.0,
            rw,
            18.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        return;
    }
    let (best, worst) = if rows.len() >= 3 {
        let splits = rows.iter().map(|r| r.1);
        (splits.clone().min(), splits.max())
    } else {
        (None, None)
    };
    for (i, (n, split, total)) in rows.iter().take(4).enumerate() {
        let r = Rect::new(rx, ly + i as f32 * 24.0, rw, 22.0);
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            8.0,
            if i % 2 == 0 {
                rgba(255, 255, 255, 0.04)
            } else {
                rgba(255, 255, 255, 0.0)
            },
        );
        let c = if Some(*split) == best {
            EMERALD
        } else if Some(*split) == worst {
            ROSE
        } else {
            TEXT_PRIMARY
        };
        d2d.draw_text(
            &format!("Lap {n}"),
            r.x + 10.0,
            r.y,
            60.0,
            r.h,
            TEXT_MUTED,
            &d2d.font_small,
            0,
        );
        d2d.draw_text(
            &format!("{}{}", format_clock(*split), format_centis(*split)),
            r.x + 70.0,
            r.y,
            100.0,
            r.h,
            c,
            &d2d.font_semibold,
            0,
        );
        d2d.draw_text(
            &format_clock(*total),
            r.x + r.w - 110.0,
            r.y,
            100.0,
            r.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
    }
}
