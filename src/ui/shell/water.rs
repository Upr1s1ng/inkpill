//! Water tab.

use super::*;

pub(super) fn draw_water_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let wtr = data.water;
    let left = Rect::new(b.x, b.y, 240.0, b.h);
    card_tinted(d2d, left, WATER_CYAN, 0.16);
    let ratio = (wtr.taken_ml as f32 / wtr.goal_ml.max(1) as f32).clamp(0.0, 1.0);

    // Glass with animated water surface
    let gw = 64.0;
    let gh = left.h - 50.0;
    let gx = left.x + 22.0;
    let gy = left.y + 25.0;
    d2d.fill_round_rect(gx, gy, gw, gh, 16.0, rgba(255, 255, 255, 0.06));
    let fill_h = (gh - 6.0) * ratio;
    if fill_h > 1.0 {
        d2d.push_clip(gx + 3.0, gy + gh - 3.0 - fill_h, gw - 6.0, fill_h);
        d2d.fill_round_rect(gx + 3.0, gy + 3.0, gw - 6.0, gh - 6.0, 13.0, WATER_CYAN);
        // Wave highlight
        let wy = gy + gh - 3.0 - fill_h;
        for i in 0..8 {
            let fx = gx + 3.0 + i as f32 * (gw - 6.0) / 8.0;
            let amp = (data.anim_t * 2.0 + i as f32 * 0.9).sin() * 1.5;
            d2d.fill_circle(fx + 3.5, wy + 1.5 + amp, 4.5, rgba(186, 230, 253, 0.9));
        }
        d2d.pop_clip();
    }
    d2d.draw_round_rect(gx, gy, gw, gh, 16.0, rgba(255, 255, 255, 0.18), 1.2);

    let mx = gx + gw + 18.0;
    let mw = left.x + left.w - mx - 12.0;
    d2d.draw_text(
        "Today",
        mx,
        left.y + 26.0,
        mw,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    d2d.draw_text(
        &format!("{:.2} L", wtr.taken_ml as f32 / 1000.0),
        mx,
        left.y + 42.0,
        mw,
        40.0,
        WATER_CYAN,
        &d2d.font_hero,
        0,
    );
    d2d.draw_text(
        &format!("of {:.1} L goal", wtr.goal_ml as f32 / 1000.0),
        mx,
        left.y + 82.0,
        mw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        &format!("{:.0}%", ratio * 100.0),
        mx,
        left.y + 108.0,
        mw,
        24.0,
        if ratio >= 1.0 { EMERALD } else { TEXT_PRIMARY },
        &d2d.font_title,
        0,
    );
    if ratio >= 1.0 {
        d2d.draw_text(
            "Goal reached",
            mx,
            left.y + 132.0,
            mw,
            18.0,
            EMERALD,
            &d2d.font_small,
            0,
        );
    }

    let rx = left.x + left.w + 12.0;
    let rw = b.x + b.w - rx;
    let right = Rect::new(rx, b.y, rw, b.h);
    card(d2d, right);
    d2d.draw_text(
        "Log a drink",
        rx + 16.0,
        b.y + 12.0,
        rw - 32.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    d2d.draw_text(
        &format!(
            "Reminders hourly, {:02}:00 – {:02}:00",
            wtr.start_hour, wtr.end_hour
        ),
        rx + 16.0,
        b.y + 32.0,
        rw - 32.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );

    let bw = (rw - 32.0 - 16.0) / 3.0;
    let by0 = b.y + 58.0;
    let amounts = [
        (150u32, "Sip"),
        (250u32, "Glass"),
        (wtr.bottle_ml, "Bottle"),
    ];
    for (i, (ml, name)) in amounts.iter().enumerate() {
        let r = Rect::new(rx + 16.0 + i as f32 * (bw + 8.0), by0, bw, 56.0);
        let hov = hits.hovered(r);
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            with_alpha(WATER_CYAN, if hov { 0.26 } else { 0.14 }),
        );
        d2d.draw_text(
            &format!("+{ml}"),
            r.x,
            r.y + 8.0,
            r.w,
            22.0,
            WATER_CYAN,
            &d2d.font_title,
            1,
        );
        d2d.draw_text(
            &format!("ml · {name}"),
            r.x,
            r.y + 30.0,
            r.w,
            16.0,
            TEXT_SECONDARY,
            &d2d.font_tiny,
            1,
        );
        hits.push(r, UiAction::WaterAdd(*ml));
    }
    let by1 = by0 + 66.0;
    let sw = (rw - 32.0 - 16.0) / 3.0;
    button(
        d2d,
        hits,
        Rect::new(rx + 16.0, by1, sw, 30.0),
        "Undo 250",
        Btn::Secondary,
        UiAction::WaterUndo,
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 24.0 + sw, by1, sw, 30.0),
        "Snooze 30m",
        Btn::Secondary,
        UiAction::WaterSnooze(30),
    );
    button(
        d2d,
        hits,
        Rect::new(rx + 32.0 + sw * 2.0, by1, sw, 30.0),
        "Reset day",
        Btn::Secondary,
        UiAction::WaterResetDay,
    );
    d2d.draw_text(
        "Daily goal",
        rx + 16.0,
        by1 + 40.0,
        90.0,
        26.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let goals = [1500u32, 2000, 2500, 3000];
    let gi = goals
        .iter()
        .position(|g| *g == wtr.goal_ml)
        .unwrap_or(usize::MAX);
    segmented(
        d2d,
        hits,
        Rect::new(rx + 90.0, by1 + 40.0, rw - 106.0, 26.0),
        &["1.5 L", "2 L", "2.5 L", "3 L"],
        gi,
        |i| UiAction::SetWaterGoal(goals[i]),
    );
}
