//! Home tab: greeting, now playing, week strip, stat rings, quick launch and the command bar.

use super::*;
use crate::modules::finder::{Hit, Kind};

pub(super) fn greeting() -> &'static str {
    match local_now().wHour {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        17..=21 => "Good evening",
        _ => "Good night",
    }
}

/// A small progress ring with a value and caption beside it.
pub(super) fn stat_ring(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    frac: f32,
    col: D2D1_COLOR_F,
    value: &str,
    label: &str,
    action: UiAction,
) {
    let hov = hits.hovered(r);
    if hov {
        d2d.fill_round_rect(
            r.x - 3.0,
            r.y - 3.0,
            r.w + 6.0,
            r.h + 6.0,
            12.0,
            rgba(255, 255, 255, 0.06),
        );
    }
    let rc = (r.x + 17.0, r.cy());
    d2d.draw_circle(rc.0, rc.1, 14.0, rgba(255, 255, 255, 0.10), 3.6);
    d2d.draw_arc_ring(
        rc.0,
        rc.1,
        14.0,
        -90.0,
        frac.clamp(0.0, 1.0) * 360.0,
        col,
        3.6,
    );
    if frac > 0.02 {
        d2d.fill_glow(rc.0, rc.1, 20.0, 20.0, with_alpha(col, 0.18));
    }
    d2d.draw_text(
        value,
        r.x + 38.0,
        r.y + 2.0,
        r.w - 38.0,
        18.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        label,
        r.x + 38.0,
        r.y + 19.0,
        r.w - 38.0,
        14.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    hits.push(r, action);
}

/// Resting height of each entry of `HOME_CARDS`.
pub(super) const HOME_CARD_H: [f32; 6] = [86.0, 58.0, 78.0, 58.0, 60.0, 78.0];
const CARD_WEEK: usize = 0;
const CARD_RINGS: usize = 1;
const CARD_WEATHER: usize = 2;
const CARD_SYSTEM: usize = 3;
const CARD_LAUNCH: usize = 4;
const CARD_CALENDAR: usize = 5;

/// Which of the focus rings (tasks, water, focus) are on.
fn rings_on(cfg: &AppConfig) -> [bool; 3] {
    let show = |i: usize| cfg.home_hidden & (1 << i) == 0;
    let tabs = ExpandedTab::visible(cfg.hidden_tabs);
    [
        show(2) && tabs.contains(&ExpandedTab::Tasks),
        show(3) && tabs.contains(&ExpandedTab::Water),
        show(4) && tabs.contains(&ExpandedTab::Timer),
    ]
}

/// Cards of the right column (indices into `HOME_CARDS`) that are switched on, top to bottom.
pub(super) fn home_cards(cfg: &AppConfig) -> Vec<usize> {
    let show = |i: usize| cfg.home_hidden & (1 << i) == 0;
    let on = |c: usize| match c {
        CARD_WEEK => show(1),
        CARD_RINGS => rings_on(cfg).contains(&true),
        CARD_WEATHER => show(7) && !cfg.weather_city.is_empty(),
        CARD_SYSTEM => show(8),
        CARD_LAUNCH => show(5),
        CARD_CALENDAR => show(9),
        _ => false,
    };
    cfg.home_order.iter().map(|c| *c as usize).filter(|c| on(*c)).collect()
}

/// Temperature now, and the coming hours as a line over bars for the chance of rain.
fn draw_weather_card(d2d: &D2dRenderer, r: Rect, city: &str, rep: Option<&crate::modules::weather::Report>) {
    card(d2d, r);
    let Some(w) = rep else {
        d2d.draw_text(&format!("Fetching weather for {city}…"), r.x + 14.0, r.y, r.w - 28.0, r.h, TEXT_MUTED, &d2d.font_small, 0);
        return;
    };
    let ty = r.cy() - 26.0;
    d2d.draw_text(&format!("{:.0}°", w.temp), r.x + 14.0, ty, 64.0, 36.0, TEXT_PRIMARY, &d2d.font_hero, 0);
    let words = match w.rain_in() {
        Some(0) => "Rain now".to_string(),
        Some(h) => format!("Rain in {h}h"),
        None => crate::modules::weather::code_text(w.code).to_string(),
    };
    d2d.draw_text(&words, r.x + 80.0, ty + 1.0, 96.0, 18.0, TEXT_PRIMARY, &d2d.font_semibold, 0);
    let name = fit_text(d2d, &w.name, &d2d.font_tiny, 96.0);
    d2d.draw_text(&name, r.x + 80.0, ty + 19.0, 96.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
    d2d.draw_text(
        &format!("Wind {:.0} km/h", w.wind),
        r.x + 80.0,
        ty + 34.0,
        96.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let n = w.hours.len();
    let g = Rect::new(r.x + 184.0, r.cy() - 26.0, r.w - 184.0 - 16.0, 38.0);
    if n < 2 || g.w < 40.0 {
        return;
    }
    let (lo, hi) = w.hours.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v.0), h.max(v.0)));
    let step = g.w / (n - 1) as f32;
    let at = |i: usize| (g.x + i as f32 * step, g.y + 4.0 + (g.h - 8.0) * (1.0 - (w.hours[i].0 - lo) / (hi - lo).max(1.0)));
    for (i, (_, rain)) in w.hours.iter().enumerate() {
        let bh = g.h * rain.clamp(0.0, 100.0) / 100.0;
        d2d.fill_round_rect(g.x + i as f32 * step - 3.0, g.y + g.h - bh, 6.0, bh, 2.0, with_alpha(SKY, 0.32));
    }
    for i in 1..n {
        let (a, b) = (at(i - 1), at(i));
        d2d.draw_line(a.0, a.1, b.0, b.1, AMBER, 1.8);
    }
    d2d.fill_circle(at(0).0, at(0).1, 2.8, AMBER);
    let hour = local_now().wHour as usize;
    for i in [0, n / 2, n - 1] {
        let label = if i == 0 { "Now".to_string() } else { format!("{:02}", (hour + i) % 24) };
        d2d.draw_text(&label, at(i).0 - 16.0, g.y + g.h + 1.0, 32.0, 14.0, TEXT_MUTED, &d2d.font_tiny, 1);
    }
}

/// What is left of today in the calendar, and what comes after it.
fn draw_calendar_card(d2d: &D2dRenderer, r: Rect, day: &crate::modules::agenda::Day, hits: &mut UiHitMap) {
    card(d2d, r);
    let (x, w) = (r.x + 14.0, r.w - 28.0);
    if !day.known {
        d2d.draw_text("Today's events, right here", x, r.y, w - 84.0, r.h, TEXT_SECONDARY, &d2d.font_small, 0);
        button(d2d, hits, Rect::new(r.x + r.w - 88.0, r.cy() - 14.0, 74.0, 28.0), "Connect", Btn::Tinted(AMBER), UiAction::CalendarSetup);
        return;
    }
    const ROW: f32 = 28.0;
    let fit = ((r.h - 16.0) / ROW).floor().max(1.0) as usize;
    let shown = day.rows.len().min(fit);
    let lines = shown + (shown < fit) as usize;
    let mut y = r.cy() - lines as f32 * ROW * 0.5;
    for (i, e) in day.rows.iter().take(shown).enumerate() {
        let col = if e.now { AMBER } else { TEXT_SECONDARY };
        let time = if e.time.is_empty() { "All day" } else { &e.time };
        d2d.draw_text(time, x, y, 50.0, ROW, col, &d2d.font_semibold, 0);
        let more = day.rows.len() - shown;
        let mut room = w - 54.0;
        if e.join != 0 {
            button(d2d, hits, Rect::new(x + w - 50.0, y + 3.0, 50.0, ROW - 6.0), "Join", if e.now { Btn::Tinted(AMBER) } else { Btn::Secondary }, UiAction::JoinEvent(e.join));
            room -= 58.0;
        }
        if more > 0 && i + 1 == shown {
            d2d.draw_text(&format!("+{more}"), x + 54.0 + room - 28.0, y, 28.0, ROW, TEXT_MUTED, &d2d.font_tiny, 2);
            room -= 34.0;
        }
        let title = fit_text(d2d, &e.title, &d2d.font_small, room);
        d2d.draw_as_is(&title, x + 54.0, y, room + 2.0, ROW, TEXT_PRIMARY, &d2d.font_small, 0);
        y += ROW;
    }
    if shown < fit {
        let none = if shown == 0 { "Nothing more today" } else { "" };
        let text = match &day.later {
            Some((when, what)) if shown == 0 => format!("{none}  ·  {when}  {what}"),
            Some((when, what)) => format!("{when}  {what}"),
            None if shown == 0 => none.to_string(),
            None => "Nothing after that".to_string(),
        };
        d2d.draw_as_is(&fit_text(d2d, &text, &d2d.font_small, w), x, y, w + 2.0, ROW, TEXT_MUTED, &d2d.font_small, 0);
    }
}

/// CPU, memory and battery health with the last minute as bars.
fn draw_system_card(d2d: &D2dRenderer, r: Rect, data: &ShellData<'_>) {
    card(d2d, r);
    let pct = |v: f32| format!("{}%", (v * 100.0).round() as i32);
    let mut cells = vec![("CPU", pct(data.sys.cpu), SKY), ("RAM", pct(data.sys.ram), VIOLET)];
    if let Some(h) = data.live.battery_health {
        cells.push(("Battery health", pct(h), EMERALD));
    }
    let mut x = r.x + 14.0;
    for (label, val, col) in cells {
        let w = d2d.measure_text(label, &d2d.font_tiny).max(36.0);
        d2d.draw_text(&val, x, r.cy() - 19.0, w, 20.0, lighten(col, 0.35), &d2d.font_bold, 0);
        d2d.draw_text(label, x, r.cy() + 2.0, w + 2.0, 14.0, TEXT_MUTED, &d2d.font_tiny, 0);
        x += w + 16.0;
    }
    let w = r.x + r.w - 14.0 - x;
    if w > 30.0 {
        draw_sparkline(d2d, data.sys_hist, x, r.cy() - 16.0, w, 32.0);
    }
}

pub(super) fn draw_home_tab(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    let show = |i: usize| cfg.home_hidden & (1 << i) == 0;
    // ---- Top row: search + greeting/clock ----
    let clock_w = if show(0) { 236.0 } else { 0.0 };
    let sr = Rect::new(
        b.x,
        b.y,
        b.w - clock_w - if show(0) { 14.0 } else { 0.0 },
        36.0,
    );
    let focused = data.focused_input == Some(0);
    let placeholder = if focused {
        "Try 12*8, 20 usd to eur, t 20m tea, open notepad"
    } else {
        "Search, calculate, start a timer…"
    };
    text_input(
        d2d,
        hits,
        sr,
        data.search_text,
        placeholder,
        focused,
        0,
        38.0,
    );
    draw_icon_search(
        d2d,
        sr.x + 20.0,
        sr.cy(),
        6.0,
        if focused { SKY } else { TEXT_MUTED },
    );
    if !focused && data.search_text.is_empty() {
        d2d.draw_text(
            &crate::hotkeys::combo(cfg, crate::hotkeys::SEARCH).short(),
            sr.x + sr.w - 164.0,
            sr.y,
            150.0,
            sr.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }
    if show(0) {
        // Clock on the right, greeting + date stacked beside it with a divider between.
        let cr = Rect::new(b.x + b.w - clock_w, b.y, clock_w, 36.0);
        d2d.draw_text(
            &clock_hhmm(),
            cr.x + cr.w - 76.0,
            cr.y,
            76.0,
            cr.h,
            TEXT_PRIMARY,
            &d2d.font_title,
            2,
        );
        d2d.fill_round_rect(
            cr.x + cr.w - 90.0,
            cr.y + 7.0,
            1.0,
            22.0,
            0.5,
            rgba(255, 255, 255, 0.14),
        );
        d2d.draw_text(
            greeting(),
            cr.x,
            cr.y + 1.0,
            cr.w - 102.0,
            18.0,
            TEXT_PRIMARY,
            &d2d.font_semibold,
            2,
        );
        d2d.draw_text(
            &long_date(),
            cr.x,
            cr.y + 19.0,
            cr.w - 102.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }

    let top = b.y + 46.0;
    let hgt = b.h - 46.0;
    let gap = 10.0;
    let rings_on = rings_on(cfg);
    let cards = home_cards(cfg);
    let n_on = cards.len();
    // The two halves adapt: whichever is switched off hands its space to the other.
    let dc_on = cfg.home_discord;
    let (left_w, right_w) = match (show(6), n_on > 0 || dc_on) {
        (true, true) => ((b.w - gap) * 0.46, b.w - (b.w - gap) * 0.46 - gap),
        (true, false) => (b.w, 0.0),
        (false, true) => (0.0, b.w),
        (false, false) => (0.0, 0.0),
    };
    let left = Rect::new(b.x, top, left_w, hgt);
    let mut right = Rect::new(
        if left_w > 0.0 {
            left.x + left.w + gap
        } else {
            b.x
        },
        top,
        right_w,
        hgt,
    );
    // Optional Discord card: pinned to the bottom of the right column (or alone at the top).
    let dc_rect = if dc_on && right.w > 0.0 {
        if n_on > 0 {
            right.h -= 52.0;
            Some(Rect::new(right.x, top + hgt - 44.0, right.w, 44.0))
        } else {
            Some(Rect::new(right.x, top, right.w, 44.0))
        }
    } else {
        None
    };

    // ---- Left: now playing (cover bleeds in from the right edge), or the day ----
    if left.w > 0.0 {
        card(d2d, left);
    }
    if left.w <= 0.0 {
    } else if data.media.has_track() {
        if let Some(bmp) = data.art {
            let bw = (left.h * 1.25).max(left.w * 0.4).min(left.w);
            // Cover fades in from the left edge of its area: strips with rising opacity.
            let n = 24;
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let a = 0.30 * t * t * (3.0 - 2.0 * t);
                let x0 = left.x + left.w - bw;
                let sx = (x0 + bw * i as f32 / n as f32).round();
                let ex = (x0 + bw * (i + 1) as f32 / n as f32).round();
                d2d.push_clip_aliased(sx, left.y, ex - sx, left.h);
                d2d.draw_bitmap_rounded(bmp, left.x + left.w - bw, left.y, bw, left.h, 20.0, a);
                d2d.pop_clip();
            }
            card(d2d, left);
        }
        let art = Rect::new(left.x + 14.0, left.y + 14.0, 64.0, 64.0);
        d2d.fill_glow(
            art.cx(),
            art.cy() + 4.0,
            70.0,
            56.0,
            with_alpha(data.accent(), 0.30),
        );
        draw_art(d2d, data, art, 14.0);
        hits.push(art, UiAction::SelectTab(ExpandedTab::Media));
        let tx = art.x + art.w + 12.0;
        let tw = left.x + left.w - tx - 12.0;
        let from = if data.sp_ctl {
            crate::modules::spotify::playing_from(data.spotify)
        } else {
            None
        };
        let src_line = match &from {
            Some(n) => format!("{}  ·  {}", data.media.source_name, n),
            None => data.media.source_name.clone(),
        };
        let src_line = fit_text(d2d, &src_line, &d2d.font_tiny, tw);
        d2d.draw_text(
            &src_line,
            tx,
            art.y + 1.0,
            tw,
            14.0,
            data.accent(),
            &d2d.font_tiny,
            0,
        );
        draw_swap_text(
            d2d,
            data,
            &data.media.title,
            data.prev_title,
            tx,
            art.y + 15.0,
            tw,
            22.0,
            TEXT_PRIMARY,
            &d2d.font_bold,
            0,
        );
        draw_swap_text(
            d2d,
            data,
            &data.media.artist,
            data.prev_artist,
            tx,
            art.y + 38.0,
            tw,
            18.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        draw_spectrum(
            d2d,
            tx,
            art.y + 64.0,
            5,
            3.0,
            2.6,
            12.0,
            data.anim_t,
            data.media.is_playing,
            data.accent(),
        );
        if data.sp_ctl {
            let sp = data.spotify;
            let ry = art.y + 63.0;
            let x0 = tx + tw - 11.0;
            let liked = sp.liked == Some(true);
            icon_button(
                d2d,
                hits,
                x0,
                ry,
                11.0,
                liked,
                UiAction::SpLike,
                |d, x, y, c| draw_icon_heart(d, x, y, 5.6, if liked { ROSE } else { c }, liked),
            );
        }

        let sl = Rect::new(left.x + 16.0, art.y + art.h + 10.0, left.w - 32.0, 10.0);
        let pos = data.media.live_position_secs();
        let dur = data.media.duration_secs;
        if dur > 0.0 {
            let ratio = data.seek_preview.unwrap_or((pos / dur) as f32);
            slider_thin(d2d, hits, sl, ratio, data.accent(), SLIDER_SEEK, 0);
        }
        let cy = sl.y + 42.0;
        // Volume row along the bottom: the player's own volume, else the PC master volume.
        {
            let vy = left.y + left.h - 21.0;
            let (shown, muted, id, mute_action) = match data.src_vol {
                Some((v, m)) => (
                    if m { 0.0 } else { v },
                    m,
                    SLIDER_SRC,
                    Some(UiAction::ToggleSourceMute),
                ),
                None => (
                    if data.master_muted {
                        0.0
                    } else {
                        data.master_vol
                    },
                    data.master_muted,
                    SLIDER_VOLUME,
                    None,
                ),
            };
            let ir = Rect::new(left.x + 14.0, vy - 11.0, 22.0, 22.0);
            let hov = hits.hovered(ir);
            draw_icon_speaker(
                d2d,
                ir.cx(),
                ir.cy(),
                5.6,
                if muted {
                    ROSE
                } else if hov {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
                muted,
            );
            if let Some(a) = mute_action {
                hits.push(ir, a);
            }
            slider_thin(
                d2d,
                hits,
                Rect::new(left.x + 44.0, vy - 5.0, left.w - 44.0 - 46.0, 10.0),
                shown,
                data.accent(),
                id,
                0,
            );
            d2d.draw_text(
                &format!("{}", (shown * 100.0).round() as i32),
                left.x + left.w - 40.0,
                vy - 8.0,
                28.0,
                16.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                2,
            );
        }
        let mid = left.cx();
        icon_button(
            d2d,
            hits,
            mid - 48.0,
            cy,
            16.0,
            false,
            UiAction::MediaPrev,
            |d, x, y, c| draw_icon_prev(d, x, y, 6.0, c),
        );
        let play = Rect::new(mid - 20.0, cy - 20.0, 40.0, 40.0);
        d2d.fill_glow(
            play.cx(),
            play.cy() + 3.0,
            34.0,
            28.0,
            with_alpha(data.accent(), 0.32),
        );
        d2d.fill_circle(
            play.cx(),
            play.cy(),
            20.0,
            if hits.hovered(play) {
                rgba(255, 255, 255, 1.0)
            } else {
                PILL_WHITE
            },
        );
        if data.media.is_playing {
            draw_icon_pause(d2d, play.cx(), play.cy(), 7.5, ICON_ON_WHITE);
        } else {
            draw_icon_play(d2d, play.cx() + 1.0, play.cy(), 7.5, ICON_ON_WHITE);
        }
        hits.push(play, UiAction::MediaTogglePlay);
        icon_button(
            d2d,
            hits,
            mid + 48.0,
            cy,
            16.0,
            false,
            UiAction::MediaNext,
            |d, x, y, c| draw_icon_next(d, x, y, 6.0, c),
        );
        let accent = data.accent();
        let (shuffle, repeat) = play_modes(data.media, data.sp_ctl.then_some(data.spotify));
        if let Some(on) = shuffle {
            icon_button(d2d, hits, left.x + 30.0, cy, 13.0, on, UiAction::SpShuffle, |d, x, y, c| {
                draw_icon_shuffle(d, x, y, 6.0, if on { accent } else { c })
            });
        }
        if let Some(mode) = repeat {
            icon_button(d2d, hits, left.x + left.w - 30.0, cy, 13.0, mode > 0, UiAction::SpRepeat, |d, x, y, c| {
                draw_icon_repeat(d, x, y, 6.0, if mode > 0 { accent } else { c }, mode == 2)
            });
        }
    } else {
        let t = local_now();
        let frac = (t.wHour as f32 * 60.0 + t.wMinute as f32) / 1440.0;
        d2d.fill_glow(
            left.x + 50.0,
            left.y + 52.0,
            110.0,
            90.0,
            with_alpha(SKY, 0.10),
        );
        d2d.draw_text(
            &clock_hhmm(),
            left.x + 18.0,
            left.y + 18.0,
            left.w - 36.0,
            50.0,
            TEXT_PRIMARY,
            &d2d.font_hero,
            0,
        );
        d2d.draw_text(
            &long_date(),
            left.x + 18.0,
            left.y + 70.0,
            left.w - 36.0,
            20.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        let pr = Rect::new(left.x + 18.0, left.y + 106.0, left.w - 36.0, 6.0);
        d2d.fill_round_rect(pr.x, pr.y, pr.w, pr.h, 3.0, rgba(255, 255, 255, 0.10));
        d2d.fill_round_rect_diag(pr.x, pr.y, (pr.w * frac).max(6.0), pr.h, 3.0, SKY, VIOLET);
        d2d.draw_text(
            &format!("{}% of the day", (frac * 100.0) as u32),
            left.x + 18.0,
            pr.y + 10.0,
            left.w - 36.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        d2d.draw_text(
            "Play something and it lands here",
            left.x + 18.0,
            left.y + left.h - 34.0,
            left.w - 36.0,
            18.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }

    // ---- Right column: week strip, gauges, quick launch (each can be switched off) ----
    let used: f32 = cards.iter().map(|c| HOME_CARD_H[*c]).sum();
    let spare = (right.h - used - 8.0 * (n_on.max(1) as f32 - 1.0)).max(0.0);
    // Quick launch takes what is left; without it the last card grows instead.
    let grow = cards.iter().copied().find(|c| *c == CARD_LAUNCH).or(cards.last().copied());
    let slot = |k: usize| -> Option<Rect> {
        let mut y = right.y;
        for c in &cards {
            let h = HOME_CARD_H[*c] + if Some(*c) == grow { spare } else { 0.0 };
            if *c == k {
                return Some(Rect::new(right.x, y, right.w, h));
            }
            y += h + 8.0;
        }
        None
    };
    let (rt, rg, rb) = (slot(CARD_WEEK), slot(CARD_RINGS), slot(CARD_LAUNCH));
    if let Some(r) = slot(CARD_WEATHER) {
        draw_weather_card(d2d, r, &cfg.weather_city, data.live.weather.as_ref());
    }
    if let Some(r) = slot(CARD_CALENDAR) {
        draw_calendar_card(d2d, r, &data.live.day, hits);
    }
    if let Some(r) = slot(CARD_SYSTEM) {
        draw_system_card(d2d, r, data);
    }
    if let Some(dr) = dc_rect {
        draw_discord_card(d2d, hits, data, dr);
    }
    if n_on == 0 && left.w <= 0.0 && !dc_on {
        card(d2d, Rect::new(b.x, top, b.w, hgt));
        d2d.draw_text(
            "Nothing here — switch items on in Settings",
            b.x,
            top,
            b.w,
            hgt,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
    }

    if let Some(rt) = rt {
        card(d2d, rt);
        let t = local_now();
        let wd = ((t.wDayOfWeek as usize) + 6) % 7; // Monday = 0
        let days = ["M", "T", "W", "T", "F", "S", "S"];
        let cell = (rt.w - 24.0) / 7.0;
        let oy = ((rt.h - 86.0) * 0.5).max(0.0);
        for (i, d) in days.iter().enumerate() {
            let cx = rt.x + 12.0 + i as f32 * cell;
            if i == wd {
                d2d.fill_glow(
                    cx + cell * 0.5,
                    rt.y + oy + 21.0,
                    22.0,
                    18.0,
                    with_alpha(VIOLET, 0.35),
                );
                d2d.fill_round_rect_v(
                    cx + 4.0,
                    rt.y + oy + 10.0,
                    cell - 8.0,
                    22.0,
                    11.0,
                    rgba(255, 255, 255, 1.0),
                    rgba(222, 226, 246, 1.0),
                );
            }
            d2d.draw_text(
                d,
                cx,
                rt.y + oy + 10.0,
                cell,
                22.0,
                if i == wd { ICON_ON_WHITE } else { TEXT_MUTED },
                &d2d.font_semibold,
                1,
            );
        }
        let row_y = rt.y + oy + 44.0;
        if let Some(task) = data.next_task {
            d2d.fill_round_rect_v(
                rt.x + 12.0,
                row_y,
                62.0,
                24.0,
                12.0,
                with_alpha(SKY, 0.30),
                with_alpha(SKY, 0.14),
            );
            d2d.draw_text(
                &task.due_text(),
                rt.x + 12.0,
                row_y,
                62.0,
                24.0,
                lighten(SKY, 0.3),
                &d2d.font_semibold,
                1,
            );
            d2d.draw_text(
                &task.title,
                rt.x + 84.0,
                row_y,
                rt.w - 96.0,
                24.0,
                TEXT_PRIMARY,
                &d2d.font_small,
                0,
            );
        } else {
            d2d.draw_text(
                if data.live.day.known { "No open tasks" } else { "Nothing scheduled — enjoy the day" },
                rt.x + 14.0,
                row_y,
                rt.w - 28.0,
                24.0,
                TEXT_SECONDARY,
                &d2d.font_small,
                0,
            );
        }
    }

    if let Some(rg) = rg {
        card(d2d, rg);
        let water_frac = data.water.taken_ml as f32 / data.water.goal_ml.max(1) as f32;
        let total = (data.open_tasks + data.done_tasks).max(1);
        let (focus_val, focus_lbl, focus_frac) = match live_timer(data.timer, data.quick) {
            Some(t) => (
                t.formatted_remaining(),
                if t.quick { "timer" } else { "focusing" },
                1.0 - t.progress(),
            ),
            None if data.stopwatch.running => (
                format_clock(data.stopwatch.elapsed()),
                "stopwatch",
                (data.stopwatch.elapsed().as_secs_f32() % 60.0) / 60.0,
            ),
            None => (format!("{}m", data.timer.focus_secs / 60), "focus", 0.0),
        };
        let cells: [(f32, D2D1_COLOR_F, String, &str, UiAction); 3] = [
            (
                data.done_tasks as f32 / total as f32,
                EMERALD,
                format!("{}", data.open_tasks),
                "tasks left",
                UiAction::SelectTab(ExpandedTab::Tasks),
            ),
            (
                water_frac,
                WATER_CYAN,
                format!("{}%", (water_frac * 100.0).round() as u32),
                "hydrated",
                UiAction::SelectTab(ExpandedTab::Water),
            ),
            (
                focus_frac,
                SKY,
                focus_val,
                focus_lbl,
                UiAction::SelectTab(ExpandedTab::Timer),
            ),
        ];
        let shown: Vec<_> = cells
            .iter()
            .enumerate()
            .filter(|(i, _)| rings_on[*i])
            .map(|(_, c)| c)
            .collect();
        let cw = (rg.w - 16.0) / shown.len().max(1) as f32;
        for (i, (f, c, v, l, a)) in shown.iter().enumerate() {
            stat_ring(
                d2d,
                hits,
                Rect::new(rg.x + 10.0 + i as f32 * cw, rg.cy() - 17.0, cw - 8.0, 34.0),
                *f,
                *c,
                v,
                l,
                *a,
            );
        }
    }

    // ---- Quick launch ----
    if let Some(rb) = rb {
        card(d2d, rb);
        if data.focused_input == Some(2) {
            let ir = Rect::new(rb.x + 10.0, rb.cy() - 15.0, rb.w - 20.0, 30.0);
            text_input(
                d2d,
                hits,
                ir,
                data.app_input,
                "App path, URL or folder — Enter to pin",
                true,
                2,
                14.0,
            );
        } else {
            // Chips wrap into rows; the block is centred in the card, the "+" follows the last chip.
            let max_x = rb.x + rb.w - 10.0;
            let widths: Vec<f32> = data
                .shortcuts
                .iter()
                .map(|sc| d2d.measure_text(&sc.name, &d2d.font_small).min(110.0) + 42.0)
                .collect();
            let mut pos: Vec<(f32, usize)> = Vec::new(); // (x offset, row)
            let (mut cx, mut row) = (0.0_f32, 0usize);
            let avail = max_x - (rb.x + 10.0);
            for w in widths.iter().copied().chain(std::iter::once(34.0)) {
                if cx > 0.0 && cx + w > avail {
                    cx = 0.0;
                    row += 1;
                }
                pos.push((cx, row));
                cx += w + 8.0;
            }
            let rows = row + 1;
            let block_h = rows as f32 * 40.0 - 8.0;
            let tall = rb.h > 90.0;
            if tall {
                d2d.draw_text(
                    "Quick launch",
                    rb.x + 14.0,
                    rb.y + 10.0,
                    160.0,
                    16.0,
                    TEXT_MUTED,
                    &d2d.font_tiny,
                    0,
                );
                d2d.draw_text(
                    "Click + to pin an app, folder or link",
                    rb.x + 14.0,
                    rb.y + rb.h - 26.0,
                    rb.w - 28.0,
                    16.0,
                    TEXT_MUTED,
                    &d2d.font_tiny,
                    0,
                );
            }
            let y0 = if tall {
                rb.y + 36.0
            } else {
                rb.y + ((rb.h - block_h) * 0.5).max(8.0)
            };
            for (i, sc) in data.shortcuts.iter().enumerate() {
                let (ox, orow) = pos[i];
                if (y0 + orow as f32 * 40.0 + 32.0) > rb.y + rb.h - if tall { 30.0 } else { 0.0 } {
                    break;
                }
                let r = Rect::new(rb.x + 10.0 + ox, y0 + orow as f32 * 40.0, widths[i], 32.0);
                let label_w = widths[i] - 42.0;
                let hov = hits.hovered(r);
                glass(d2d, r, 16.0, if hov { 2.0 } else { 1.2 });
                let mono = name_color(&sc.name);
                d2d.fill_circle(r.x + 16.0, r.cy(), 10.0, mono);
                let initial: String = sc
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().collect())
                    .unwrap_or_default();
                d2d.draw_text(
                    &initial,
                    r.x + 6.0,
                    r.y,
                    20.0,
                    r.h,
                    ICON_ON_WHITE,
                    &d2d.font_semibold,
                    1,
                );
                d2d.draw_text(
                    &sc.name,
                    r.x + 31.0,
                    r.y,
                    label_w + 6.0,
                    r.h,
                    TEXT_PRIMARY,
                    &d2d.font_small,
                    0,
                );
                hits.push(r, UiAction::LaunchShortcut(i));
                if hov {
                    let xr = Rect::new(r.x + r.w - 12.0, r.y - 4.0, 14.0, 14.0);
                    d2d.fill_circle(xr.cx(), xr.cy(), 7.0, rgba(60, 60, 66, 1.0));
                    draw_icon_x(d2d, xr.cx(), xr.cy(), 2.6, TEXT_PRIMARY);
                    hits.push(xr, UiAction::RemoveShortcut(sc.id));
                }
            }
            let (px, prow) = *pos.last().unwrap_or(&(0.0, 0));
            icon_button(
                d2d,
                hits,
                rb.x + 10.0 + px + 17.0,
                y0 + prow as f32 * 40.0 + 16.0,
                16.0,
                false,
                UiAction::FocusInput(2),
                |d, x, y, c| draw_icon_plus(d, x, y, 5.5, c),
            );
        }
    }

    // Command result floats over the cards, drawn last so it also wins hit-testing.
    let mut y = b.y + 42.0;
    let list = &data.live.finder;
    if data.command.is_some() || focused && !list.hits.is_empty() {
        // The cards step back while there is an answer to read.
        d2d.fill_round_rect(b.x - 2.0, y - 2.0, b.w + 4.0, b.y + b.h - y + 4.0, 16.0, rgba(8, 9, 14, 0.86));
    }
    if let Some(cmd) = data.command {
        let r = Rect::new(b.x, y, b.w, 44.0);
        draw_command_row(d2d, cmd, r, hits);
        if focused && list.sel == 0 && !list.hits.is_empty() {
            d2d.draw_round_rect(r.x, r.y, r.w, r.h, 14.0, rgba(255, 255, 255, 0.5), 1.4);
        }
        y += 48.0;
    }
    if focused && !data.search_text.trim().is_empty() && !list.hits.is_empty() {
        let sel = list.sel.checked_sub(data.command.is_some() as usize);
        draw_found(d2d, &list.hits, sel, Rect::new(b.x, y, b.w, b.y + b.h - y), hits);
    }
}

/// CPU (sky) and RAM (violet) history as thin bars, newest on the right.
pub(super) fn draw_sparkline(
    d2d: &D2dRenderer,
    hist: &std::collections::VecDeque<(f32, f32)>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let n = crate::modules::sysstats::HIST_LEN as f32;
    let bw = w / n;
    let off = crate::modules::sysstats::HIST_LEN - hist.len();
    for (i, (cpu, ram)) in hist.iter().enumerate() {
        let bx = x + (off + i) as f32 * bw;
        let rh = (ram.clamp(0.0, 1.0) * h).max(1.0);
        d2d.fill_rect(bx, y + h - rh, bw * 0.7, rh, with_alpha(VIOLET, 0.35));
        let ch = (cpu.clamp(0.0, 1.0) * h).max(1.0);
        d2d.fill_rect(bx, y + h - ch, bw * 0.7, ch, with_alpha(SKY, 0.9));
    }
}

/// Height of one search result.
pub const FIND_ROW: f32 = 32.0;

/// The ranked results under the search box. `sel` is the row Enter opens.
fn draw_found(d2d: &D2dRenderer, found: &[Hit], sel: Option<usize>, room: Rect, hits: &mut UiHitMap) {
    let rows = found.len().min(((room.h - 8.0) / FIND_ROW).floor().max(1.0) as usize);
    // Keeps the chosen row in view while the panel is still growing.
    let from = sel.map_or(0, |s| (s + 1).saturating_sub(rows));
    let r = Rect::new(room.x, room.y, room.w, FIND_ROW * rows as f32 + 8.0);
    // Swallows clicks meant for the cards underneath.
    hits.push(r, UiAction::FocusInput(0));
    d2d.fill_round_rect(r.x, r.y, r.w, r.h, 14.0, rgba(18, 20, 30, 0.985));
    d2d.draw_round_rect(r.x, r.y, r.w, r.h, 14.0, rgba(255, 255, 255, 0.12), 1.0);
    for (n, (i, h)) in found.iter().enumerate().skip(from).take(rows).enumerate() {
        let c = Rect::new(r.x + 4.0, r.y + 4.0 + FIND_ROW * n as f32, r.w - 8.0, FIND_ROW);
        let (on, hov) = (sel == Some(i), hits.hovered(c));
        if on || hov {
            d2d.fill_round_rect(c.x, c.y, c.w, c.h, 10.0, rgba(255, 255, 255, if on { 0.13 } else { 0.07 }));
        }
        hits.push(c, UiAction::Found(i as u8));
        let (ix, iy) = (c.x + 20.0, c.cy());
        match h.icon().and_then(|k| small_picture(d2d, &k, || crate::modules::lookup::icon(&k))) {
            Some(b) => d2d.draw_bitmap_rounded(&b, ix - 10.0, iy - 10.0, 20.0, 20.0, 3.0, 1.0),
            None => match h.kind {
                Kind::Web => draw_icon_search(d2d, ix, iy, 5.0, SKY),
                Kind::Setting => draw_icon_gear(d2d, ix, iy, 7.0, TEXT_SECONDARY),
                Kind::Clip => draw_icon_tasks_list(d2d, ix, iy, 6.5, AMBER),
                Kind::Command => draw_icon_chevron(d2d, ix, iy, VIOLET),
                Kind::Folder => draw_icon_shelf_folder(d2d, ix, iy, 7.0, AMBER),
                Kind::File => draw_icon_shelf_folder(d2d, ix, iy, 7.0, TEXT_SECONDARY),
                Kind::Window | Kind::App => draw_icon_layers(d2d, ix, iy, 7.0, SKY),
            },
        }
        let folder = matches!(h.kind, Kind::File | Kind::Folder);
        let label_w = 76.0;
        let end = c.x + c.w - 10.0 - label_w;
        let title = fit_text(d2d, &h.title, &d2d.font_small, end - c.x - 38.0);
        let tw = d2d.measure_text(&title, &d2d.font_small);
        d2d.draw_as_is(&title, c.x + 38.0, c.y, tw + 4.0, c.h, TEXT_PRIMARY, &d2d.font_small, 0);
        let left = end - (c.x + 38.0 + tw + 12.0);
        if !h.detail.is_empty() && left > 40.0 {
            // The end of a path says more than its start.
            let detail = if folder { fit_path(d2d, &h.detail, left) } else { fit_text(d2d, crate::i18n::tr(&h.detail), &d2d.font_tiny, left) };
            d2d.draw_as_is(&detail, c.x + 38.0 + tw + 12.0, c.y + 1.0, left, c.h, TEXT_MUTED, &d2d.font_tiny, 0);
        }
        if (on || hov) && folder {
            let f = Rect::new(c.x + c.w - 32.0, c.y + 3.0, 26.0, c.h - 6.0);
            draw_icon_shelf_folder(d2d, f.cx(), f.cy(), 5.5, if hits.hovered(f) { TEXT_PRIMARY } else { TEXT_MUTED });
            hits.push(f, UiAction::FoundFolder(i as u8));
            d2d.draw_text(if on { "Ctrl+Enter" } else { "" }, end, c.y, label_w - 26.0, c.h, TEXT_MUTED, &d2d.font_tiny, 2);
        } else {
            d2d.draw_text(h.kind.label(), end, c.y, label_w, c.h, TEXT_MUTED, &d2d.font_tiny, 2);
        }
    }
}

fn draw_icon_chevron(d2d: &D2dRenderer, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    d2d.draw_line(cx - 5.0, cy - 4.5, cx - 0.5, cy, col, 1.7);
    d2d.draw_line(cx - 0.5, cy, cx - 5.0, cy + 4.5, col, 1.7);
    d2d.draw_line(cx + 1.0, cy + 5.0, cx + 6.5, cy + 5.0, col, 1.7);
}

/// A folder cut from the left: "…\\Projects\\2026".
fn fit_path(d2d: &D2dRenderer, path: &str, w: f32) -> String {
    let mut s = path.to_string();
    while d2d.measure_text(&s, &d2d.font_tiny) > w {
        let rest = s.trim_start_matches('…').trim_start_matches('\\');
        match rest.split_once('\\') {
            Some((_, tail)) => s = format!("…\\{tail}"),
            None => return String::new(),
        }
    }
    s
}

/// The inline answer under the search box: "= 1,056", "Start 20 min timer", "Open Notepad".
pub(super) fn draw_command_row(d2d: &D2dRenderer, cmd: &Command, r: Rect, hits: &mut UiHitMap) {
    let ready = !cmd.hint.is_empty();
    let col = match cmd.kind {
        CmdKind::Calc | CmdKind::Convert => SKY,
        CmdKind::Timer { .. } => SKY,
        CmdKind::Stopwatch => AMBER,
        CmdKind::Accent(rgb) => rgba((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 1.0),
        CmdKind::City(_) | CmdKind::Open { .. } | CmdKind::Focus { .. } | CmdKind::PlayPlaylist { .. } | CmdKind::SpotifySearch { .. } | CmdKind::SpotifyDevice { .. } | CmdKind::PickColor | CmdKind::Translate { .. } => VIOLET,
        CmdKind::Power(_) => ROSE,
    };
    let hov = ready && hits.hovered(r);
    d2d.fill_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        if hov {
            rgba(30, 34, 50, 0.99)
        } else {
            rgba(18, 20, 30, 0.985)
        },
    );
    d2d.draw_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        with_alpha(col, if ready { 0.55 } else { 0.25 }),
        1.2,
    );

    let badge = Rect::new(r.x + 10.0, r.cy() - 14.0, 28.0, 28.0);
    d2d.fill_circle(badge.cx(), badge.cy(), 14.0, with_alpha(col, 0.18));
    match cmd.kind {
        CmdKind::Calc | CmdKind::Convert => {
            d2d.draw_text(
                "=",
                badge.x,
                badge.y - 1.0,
                badge.w,
                badge.h,
                col,
                &d2d.font_bold,
                1,
            );
        }
        CmdKind::Timer { .. } => draw_icon_timer_dial(d2d, badge.cx(), badge.cy(), 7.5, col),
        CmdKind::Stopwatch => draw_icon_stopwatch(d2d, badge.cx(), badge.cy(), 7.5, col),
        CmdKind::Accent(_) => d2d.fill_circle(badge.cx(), badge.cy(), 8.0, col),
        CmdKind::City(_) | CmdKind::Open { .. } | CmdKind::Focus { .. } | CmdKind::PlayPlaylist { .. } | CmdKind::SpotifySearch { .. } | CmdKind::SpotifyDevice { .. } | CmdKind::PickColor | CmdKind::Translate { .. } => {
            draw_icon_widgets(d2d, badge.cx(), badge.cy(), 7.5, col)
        }
        CmdKind::Power(_) => {
            d2d.draw_arc_ring(badge.cx(), badge.cy(), 6.5, -60.0, 300.0, col, 2.0);
            d2d.fill_rect(badge.cx() - 1.0, badge.cy() - 8.0, 2.0, 8.0, col);
        }
    }

    let title = cmd.title.strip_prefix("= ").unwrap_or(&cmd.title);
    let hint_w = if ready { 96.0 } else { 0.0 };
    d2d.draw_text(
        title,
        r.x + 48.0,
        r.y,
        r.w - 48.0 - hint_w - 14.0,
        r.h,
        if ready { TEXT_PRIMARY } else { TEXT_SECONDARY },
        &d2d.font_bold,
        0,
    );
    if ready {
        d2d.draw_text(
            cmd.hint,
            r.x + r.w - hint_w - 14.0,
            r.y,
            hint_w,
            r.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
        hits.push(r, UiAction::SubmitSearch);
    }
}

pub(super) fn name_color(seed: &str) -> D2D1_COLOR_F {
    let hash = seed.bytes().fold(5381u32, |h, b| {
        h.wrapping_mul(33)
            .wrapping_add(b.to_ascii_lowercase() as u32)
    });
    [SKY, EMERALD, VIOLET, AMBER, ROSE, WATER_CYAN][(hash % 6) as usize]
}
