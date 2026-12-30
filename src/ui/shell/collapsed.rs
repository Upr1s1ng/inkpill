//! The closed island: one activity, a second one in the bubble beside it, or the three slots.

use super::*;
use crate::modules::activity::Live;
use crate::modules::slots::Slot;

/// Room the bubble takes right of the island, in DIPs.
pub const BUBBLE: f32 = 36.0;
const BUBBLE_R: f32 = 14.0;
/// Empty space at either end of the island, and between two slots.
const PAD: f32 = 16.0;
const GAP: f32 = 14.0;
/// Titles in a slot are cut to this, and to less when all three have one.
const SLOT_TEXT: [f32; 2] = [120.0, 84.0];

pub(super) fn draw_collapsed(
    d2d: &D2dRenderer,
    sm: &IslandStateMachine,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    let cy = y + h * 0.5;
    let main = data.stage.main;
    let click = if main == Some(Live::Agent) {
        UiAction::AgentOpen
    } else {
        UiAction::ToggleExpand
    };
    hits.push(Rect::new(x, y, w, h), click);
    let media_view = data.media.has_track() && matches!(main, None | Some(Live::Music));

    // Dragging along the bar scrubs the song.
    if let (Some(r), true) = (data.seek_preview, media_view) {
        let at = fmt_duration(data.media.duration_secs * r as f64);
        d2d.draw_text(
            &at,
            x + 14.0,
            y,
            50.0,
            h,
            TEXT_PRIMARY,
            &d2d.font_semibold,
            0,
        );
        let bar = Rect::new(x + 66.0, cy - 2.5, w - 132.0, 5.0);
        d2d.fill_round_rect(bar.x, bar.y, bar.w, bar.h, 2.5, rgba(255, 255, 255, 0.16));
        d2d.fill_round_rect(
            bar.x,
            bar.y,
            (bar.w * r).max(5.0),
            bar.h,
            2.5,
            data.accent(),
        );
        let total = fmt_duration(data.media.duration_secs);
        d2d.draw_text(
            &total,
            x + w - 64.0,
            y,
            50.0,
            h,
            TEXT_MUTED,
            &d2d.font_small,
            2,
        );
        return;
    }

    // Click-to-open leaves hover free: it offers the transport instead.
    if cfg.open_click && sm.hover_active && media_view {
        draw_art(d2d, data, Rect::new(x + 10.0, cy - 11.0, 22.0, 22.0), 8.0);
        let mid = x + w * 0.5;
        for (dx, act) in [
            (-40.0, UiAction::MediaPrev),
            (0.0, UiAction::MediaTogglePlay),
            (40.0, UiAction::MediaNext),
        ] {
            let r = Rect::new(mid + dx - 16.0, cy - 13.0, 32.0, 26.0);
            let hov = hits.hovered(r);
            if hov {
                d2d.fill_round_rect(r.x, r.y, r.w, r.h, 13.0, rgba(255, 255, 255, 0.12));
            }
            let col = if hov { TEXT_PRIMARY } else { TEXT_SECONDARY };
            match act {
                UiAction::MediaPrev => draw_icon_prev(d2d, r.cx(), cy, 5.5, col),
                UiAction::MediaNext => draw_icon_next(d2d, r.cx(), cy, 5.5, col),
                _ if data.media.is_playing => draw_icon_pause(d2d, r.cx(), cy, 6.0, col),
                _ => draw_icon_play(d2d, r.cx() + 1.0, cy, 6.0, col),
            }
            hits.push_priority(r, act);
        }
        return;
    }

    match main {
        Some(Live::Timer) => {
            if let Some(t) = live_timer(data.timer, data.quick) {
                let col = timer_color(t);
                ring(d2d, x + 22.0, cy, 7.5, 1.0 - t.progress(), col, 2.2);
                draw_counter(d2d, &t.label, &t.formatted_remaining(), col, x, y, w, h);
            }
        }
        Some(Live::Stopwatch) => {
            let el = data.stopwatch.elapsed();
            ring(d2d, x + 22.0, cy, 7.5, once_a_minute(el), AMBER, 2.2);
            draw_counter(d2d, "Stopwatch", &format_clock(el), AMBER, x, y, w, h);
        }
        Some(Live::Music) => draw_music(d2d, cfg, data, x, y, w, h, hits),
        Some(Live::Agent) => {
            if let Some(s) = &data.live.agents.summary {
                draw_agent_live(d2d, s, x, y, w, h);
            }
        }
        Some(l) => {
            if let Some(a) = data.live.activity(l) {
                draw_activity(d2d, a, data.anim_t, x, y, w, h);
            }
        }
        None => {
            hits.rest_w = slots_width(d2d, cfg, (sm.mascot_mood, sm.look_x), data);
            draw_slots(
                d2d,
                cfg,
                (sm.mascot_mood, sm.look_x),
                data,
                Rect::new(x, y, w, h),
            );
        }
    }
}

fn timer_color(t: &TimerState) -> D2D1_COLOR_F {
    if t.is_break {
        EMERALD
    } else if t.quick {
        VIOLET
    } else {
        SKY
    }
}

fn once_a_minute(el: std::time::Duration) -> f32 {
    (el.as_secs_f32() % 60.0) / 60.0
}

fn ring(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, frac: f32, col: D2D1_COLOR_F, stroke: f32) {
    d2d.draw_circle(cx, cy, r, rgba(255, 255, 255, 0.15), stroke);
    d2d.draw_arc_ring(cx, cy, r, -90.0, frac * 360.0, col, stroke);
}

/// What is being counted on the left, the time on the right.
fn draw_counter(
    d2d: &D2dRenderer,
    label: &str,
    time: &str,
    col: D2D1_COLOR_F,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    d2d.draw_text(
        label,
        x + 36.0,
        y,
        w * 0.5 - 36.0,
        h,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        time,
        x + w * 0.5,
        y,
        w * 0.5 - 16.0,
        h,
        col,
        &d2d.font_semibold,
        2,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_music(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    let cy = y + h * 0.5;
    let art = Rect::new(x + 10.0, cy - 11.0, 22.0, 22.0);
    // A soft halo of the cover colour behind the art.
    d2d.fill_glow(
        art.cx(),
        art.cy(),
        20.0,
        14.0,
        with_alpha(data.accent(), 0.28),
    );
    draw_art(d2d, data, art, 8.0);
    // Same gutter on both sides so the text is centred on the island.
    const GUTTER: f32 = 46.0;
    let tw = w - 2.0 * GUTTER;
    let m = f32::from_bits(crate::state::MAX_ISLAND_W.load(std::sync::atomic::Ordering::Relaxed));
    let full = cfg.expanded_width + 36.0;
    let max_w = (if m >= 252.0 { m.min(full) } else { full }) - 2.0 * GUTTER - 10.0;
    if data.still.is_some() {
        hits.moving = Some(Moving { text: Rect::new(x + GUTTER, y, tw, h), max_w, bars: (x + w - 38.0, cy) });
        return;
    }
    if !draw_lyric_ticker(d2d, data, x + GUTTER, y, tw, h, max_w) {
        draw_swap_text(
            d2d,
            data,
            &data.media.title,
            data.prev_title,
            x + GUTTER,
            y,
            tw,
            h,
            TEXT_PRIMARY,
            d2d.lyric_font(),
            1,
        );
    }
    let (n, bar_w, gap, max_h) = BARS;
    draw_spectrum(
        d2d,
        x + w - 38.0,
        cy,
        n,
        bar_w,
        gap,
        max_h,
        data.anim_t,
        true,
        data.accent(),
    );
}

/// The second activity, right of the island; `p` grows from 0 to 1 while it slides out.
pub(super) fn draw_bubble(
    d2d: &D2dRenderer,
    data: &ShellData<'_>,
    x_right: f32,
    cy: f32,
    p: f32,
    hits: &mut UiHitMap,
) {
    let r = BUBBLE_R * p.clamp(0.0, 1.15);
    let cx = x_right - BUBBLE_R + (BUBBLE_R * 2.0 + 9.0) * p;
    d2d.fill_circle(cx, cy, r, rgba(14, 16, 26, 0.96));
    d2d.draw_circle(cx, cy, r, rgba(255, 255, 255, 0.10), 1.0);
    let Some(side) = data.stage.side.filter(|_| p > 0.5) else {
        return;
    };
    hits.push_priority(
        Rect::new(cx - BUBBLE_R, cy - BUBBLE_R, BUBBLE_R * 2.0, BUBBLE_R * 2.0),
        UiAction::SwapActivity,
    );
    let number =
        |t: &str, col| d2d.draw_text(t, cx - r, cy - r, r * 2.0, r * 2.0, col, &d2d.font_tiny, 1);
    match side {
        Live::Music => draw_art(d2d, data, Rect::new(cx - 10.5, cy - 10.5, 21.0, 21.0), 10.5),
        Live::Timer => {
            if let Some(t) = live_timer(data.timer, data.quick) {
                ring(d2d, cx, cy, 10.5, 1.0 - t.progress(), timer_color(t), 1.8);
                number(&short_time(t.remaining_secs), TEXT_PRIMARY);
            }
        }
        Live::Stopwatch => {
            let el = data.stopwatch.elapsed();
            ring(d2d, cx, cy, 10.5, once_a_minute(el), AMBER, 1.8);
            number(&format!("{}", el.as_secs() / 60), TEXT_PRIMARY);
        }
        Live::Call => draw_icon_mic(d2d, cx, cy, 6.5, EMERALD, false),
        Live::Agent => {
            if let Some(s) = &data.live.agents.summary {
                draw_icon_prompt(d2d, cx, cy, 6.0, agent_color(s.show));
            }
        }
        Live::Meeting => {
            if let Some((mins, a)) = &data.live.meeting {
                draw_activity_ring(d2d, a, data.anim_t, cx, cy, 10.5, 1.8);
                number(&mins.to_string(), TEXT_PRIMARY);
            }
        }
        Live::Job | Live::Download => {
            if let Some(a) = data.live.activity(side) {
                draw_activity_ring(d2d, a, data.anim_t, cx, cy, 10.5, 1.8);
                match a.frac {
                    Some(f) => number(&format!("{:.0}", f * 100.0), TEXT_PRIMARY),
                    None if side == Live::Download => {
                        draw_icon_download(d2d, cx, cy, 4.5, TEXT_PRIMARY)
                    }
                    None => {}
                }
            }
        }
    }
}

/// Whole minutes, rounded up; seconds in the last minute.
fn short_time(secs: f64) -> String {
    match secs.ceil() as u64 {
        s @ 0..=60 => s.to_string(),
        s if s <= 99 * 60 => s.div_ceil(60).to_string(),
        s => format!("{}h", s / 3600),
    }
}

// ---- the three slots --------------------------------------------------------

/// Mood of the eyes and where they look.
type Look = (MascotMood, f32);
/// Up to this width the centre slot stays in the middle; wider islands pack their slots instead.
const EVEN_MAX: f32 = 420.0;

/// How wide the island has to be for its slots.
pub fn slots_width(d2d: &D2dRenderer, cfg: &AppConfig, look: Look, data: &ShellData<'_>) -> f32 {
    let [l, c, r] = cfg.slots.map(|s| draw_slot(d2d, cfg, look, data, s, None));
    let packed = 2.0 * PAD + l + r + if l > 0.0 && r > 0.0 { GAP } else { 0.0 };
    if c == 0.0 {
        return packed;
    }
    // The centre stays in the middle, so both ends get the room of the wider one.
    let even = 2.0 * (PAD + l.max(r) + GAP) + c;
    let floor = if l > 0.0 && r > 0.0 {
        EVEN_MAX
    } else {
        cfg.collapsed_width
    };
    even.min((2.0 * (PAD + GAP) + l + c + r).max(floor))
}

/// Draws the slots into `b` and returns where each one is.
pub(super) fn draw_slots(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    look: Look,
    data: &ShellData<'_>,
    b: Rect,
) -> [Rect; 3] {
    let [l, c, r] = cfg.slots.map(|s| draw_slot(d2d, cfg, look, data, s, None));
    let (from, to) = (b.x + PAD + l + GAP, b.x + b.w - PAD - r - GAP - c);
    let xs = [
        b.x + PAD,
        (b.cx() - c * 0.5).min(to).max(from),
        b.x + b.w - PAD - r,
    ];
    let mut out = [b; 3];
    for (i, w) in [l, c, r].into_iter().enumerate() {
        // While the island is still growing the centre may not fit yet.
        if w > 0.0 && (i != 1 || to >= from - GAP) {
            draw_slot(d2d, cfg, look, data, cfg.slots[i], Some((xs[i], b)));
        }
        out[i] = Rect::new(xs[i], b.y, w, b.h);
    }
    out
}

/// Width of one slot (0 = nothing to show), and with `at` (left edge, island) its picture.
fn draw_slot(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    look: Look,
    data: &ShellData<'_>,
    s: Slot,
    at: Option<(f32, Rect)>,
) -> f32 {
    let small = &d2d.font_small;
    let (x, b) = at.unwrap_or((0.0, Rect::new(0.0, 0.0, 0.0, 0.0)));
    let (y, h, cy) = (b.y, b.h, b.cy());
    // Text at `dx` in a box of `tw`.
    let put = |t: &str, dx: f32, tw: f32, col: D2D1_COLOR_F, f: &TextFormat, align: u8| {
        if at.is_some() {
            d2d.draw_text(t, x + dx, y, tw + 2.0, h, col, f, align);
        }
    };
    let icon_text = |iw: f32, t: &str, col: D2D1_COLOR_F| {
        let tw = d2d.measure_text(t, small);
        put(t, iw, tw, col, small, 0);
        iw + tw
    };
    let budget = SLOT_TEXT[cfg
        .slots
        .iter()
        .all(|s| matches!(s, Slot::Event | Slot::Task)) as usize];
    match s {
        Slot::Nothing => 0.0,
        Slot::Clock => {
            put(
                &clock_hhmm(),
                0.0,
                58.0,
                TEXT_PRIMARY,
                &d2d.font_semibold,
                0,
            );
            // A small progress dial may sit beside it.
            let (part, all, col) = match cfg.status_ring {
                0 => (
                    data.water.taken_ml as f32,
                    data.water.goal_ml.max(1) as f32,
                    WATER_CYAN,
                ),
                1 => (
                    data.done_tasks as f32,
                    (data.open_tasks + data.done_tasks) as f32,
                    EMERALD,
                ),
                _ => (0.0, 0.0, SKY),
            };
            if all <= 0.0 || (part <= 0.0 && cfg.status_ring == 0) {
                return d2d.measure_text("00:00", &d2d.font_semibold);
            }
            if at.is_some() {
                let r = Rect::new(x + 54.0, cy, 6.0, 1.6);
                d2d.draw_circle(r.x, r.y, r.w, rgba(255, 255, 255, 0.10), r.h);
                d2d.draw_arc_ring(
                    r.x,
                    r.y,
                    r.w,
                    -90.0,
                    (part / all).clamp(0.0, 1.0) * 360.0,
                    col,
                    r.h,
                );
            }
            60.0
        }
        Slot::Date => icon_text(0.0, &crate::util::short_date(), TEXT_SECONDARY),
        Slot::Eyes => {
            if at.is_some() {
                draw_mascot_eyes(d2d, x + 11.0, cy, look.0, look.1);
            }
            22.0
        }
        // Gives way to the microphone during a Discord call, and to a paused song's cover on a
        // PC without a battery.
        Slot::Battery => {
            if data.discord.in_voice() {
                if at.is_some() {
                    let c = if data.discord.muted { ROSE } else { EMERALD };
                    draw_icon_mic(d2d, x + 8.0, cy, 6.5, c, data.discord.muted);
                }
                16.0
            } else if let Some(p) = data.power {
                let t = format!("{}%", p.pct);
                let tw = d2d.measure_text(&t, small);
                if at.is_some() {
                    d2d.draw_text(&t, x + tw - 40.0, y, 40.0, h, TEXT_SECONDARY, small, 2);
                    draw_battery_glyph(d2d, x + tw + 2.0, cy, 20.0, p.pct, p.charging);
                }
                tw + 22.0
            } else if data.media.has_track() {
                if at.is_some() {
                    draw_art(d2d, data, Rect::new(x + 2.0, cy - 9.0, 18.0, 18.0), 5.0);
                }
                18.0
            } else {
                0.0
            }
        }
        // The emptiest one is the one to know about.
        Slot::Devices => {
            let Some((name, pct)) = data
                .bt_devices
                .iter()
                .filter_map(|d| Some((d.name.as_str(), d.level?)))
                .min_by_key(|d| d.1)
            else {
                return 0.0;
            };
            if at.is_some() {
                level_ring(d2d, x + 9.0, cy, 8.5, 1.6, pct);
                if crate::modules::audio::looks_like_headphones(name) {
                    draw_icon_headphones(d2d, x + 9.0, cy, 4.2, TEXT_PRIMARY, false);
                } else {
                    draw_icon_bluetooth(d2d, x + 9.0, cy, 4.6, TEXT_PRIMARY);
                }
            }
            let col = if pct <= crate::modules::bluetooth::LOW {
                ROSE
            } else {
                TEXT_SECONDARY
            };
            icon_text(23.0, &format!("{pct}%"), col)
        }
        Slot::Weather => {
            let Some(rep) = data
                .live
                .weather
                .as_ref()
                .filter(|_| !cfg.weather_city.is_empty())
            else {
                return 0.0;
            };
            if at.is_some() {
                let hour = local_now().wHour;
                draw_icon_weather(d2d, x + 8.0, cy, 7.5, rep.code, !(6..19).contains(&hour));
            }
            icon_text(21.0, &format!("{:.0}°", rep.temp), TEXT_SECONDARY)
        }
        Slot::Event => {
            let Some((title, when)) = &data.live.next_event else {
                return 0.0;
            };
            if at.is_some() {
                d2d.fill_round_rect(x, cy - 6.5, 3.0, 13.0, 1.5, SKY);
            }
            two_texts(d2d, &put, 9.0, budget, title, when)
        }
        Slot::Task => {
            let Some(t) = data.next_task else { return 0.0 };
            if at.is_some() {
                d2d.draw_circle(x + 5.5, cy, 5.0, EMERALD, 1.5);
            }
            two_texts(
                d2d,
                &put,
                17.0,
                budget,
                &t.title,
                &t.due_ts.map(crate::util::due_label_of).unwrap_or_default(),
            )
        }
        Slot::Cpu | Slot::Ram => {
            let (name, v) = if s == Slot::Cpu {
                ("CPU", data.sys.cpu)
            } else {
                ("RAM", data.sys.ram)
            };
            let nw = d2d.measure_text(name, &d2d.font_tiny) + 5.0;
            let vw = d2d.measure_text("100%", small);
            put(name, 0.0, nw, TEXT_MUTED, &d2d.font_tiny, 0);
            put(
                &format!("{:.0}%", v * 100.0),
                nw,
                vw,
                if v >= 0.9 { ROSE } else { TEXT_SECONDARY },
                small,
                0,
            );
            nw + vw
        }
        Slot::Net => {
            let vw = d2d.measure_text("99.9 MB/s", &d2d.font_tiny);
            if at.is_some() {
                for (dy, up, v) in [
                    (-6.0, false, data.sys.net_down),
                    (6.0, true, data.sys.net_up),
                ] {
                    let (c, tip) = (cy + dy, if up { -3.0 } else { 3.0 });
                    let col = if up { VIOLET } else { SKY };
                    d2d.draw_line(x + 4.0, c - 3.0, x + 4.0, c + 3.0, col, 1.3);
                    d2d.draw_polyline(
                        &[
                            (x + 1.5, c + tip * 0.2),
                            (x + 4.0, c + tip),
                            (x + 6.5, c + tip * 0.2),
                        ],
                        col,
                        1.3,
                    );
                    d2d.draw_text(
                        &crate::modules::sysstats::fmt_rate(v),
                        x + 11.0,
                        c - 7.0,
                        vw + 2.0,
                        14.0,
                        TEXT_SECONDARY,
                        &d2d.font_tiny,
                        0,
                    );
                }
            }
            11.0 + vw
        }
        Slot::AiLimit => {
            let l = data.live.agents.limits;
            let Some((pct, _)) = l.five_hour.or(l.seven_day) else {
                return 0.0;
            };
            let col = match pct {
                p if p >= 90.0 => ROSE,
                p if p >= 75.0 => AMBER,
                _ => VIOLET,
            };
            if at.is_some() {
                ring(d2d, x + 7.0, cy, 6.0, pct / 100.0, col, 1.8);
            }
            icon_text(19.0, &format!("{pct:.0}%"), TEXT_SECONDARY)
        }
        Slot::Water => {
            if at.is_some() {
                draw_icon_water(d2d, x + 6.0, cy, 6.0, WATER_CYAN);
            }
            let pct = data.water.taken_ml * 100 / data.water.goal_ml.max(1);
            icon_text(17.0, &format!("{pct}%"), TEXT_SECONDARY)
        }
        Slot::Focus => {
            if at.is_some() {
                draw_icon_timer_dial(d2d, x + 7.0, cy, 6.0, SKY);
            }
            let left = data.timer.remaining_secs;
            let t = if left < data.timer.total_secs as f64 {
                data.timer.formatted_remaining()
            } else {
                format!("{} min", data.timer.total_secs / 60)
            };
            icon_text(19.0, &t, TEXT_SECONDARY)
        }
    }
}

/// A title, cut to size, and a quieter detail behind it. Returns where it ends.
fn two_texts(
    d2d: &D2dRenderer,
    put: &dyn Fn(&str, f32, f32, D2D1_COLOR_F, &TextFormat, u8),
    dx: f32,
    budget: f32,
    title: &str,
    detail: &str,
) -> f32 {
    let small = &d2d.font_small;
    let title = fit_text(d2d, title, small, budget);
    let tw = d2d.measure_text(&title, small);
    put(&title, dx, tw, TEXT_PRIMARY, small, 0);
    if detail.is_empty() {
        return dx + tw;
    }
    let dw = d2d.measure_text(detail, small);
    put(detail, dx + tw + 7.0, dw, TEXT_MUTED, small, 0);
    dx + tw + 7.0 + dw
}

/// Why a slot stays empty although it was picked; `None` when it has something to show.
pub(super) fn slot_note(cfg: &AppConfig, data: &ShellData<'_>, s: Slot) -> Option<&'static str> {
    Some(match s {
        Slot::Battery if data.power.is_none() => "This PC has no battery",
        Slot::Devices if data.bt_devices.is_empty() => "Shows once a Bluetooth device is connected",
        Slot::Devices if data.bt_devices.iter().all(|d| d.level.is_none()) => {
            "The connected device doesn't tell its level"
        }
        Slot::Weather if cfg.weather_city.is_empty() => "Set a weather city under Appearance first",
        Slot::Event if data.live.next_event.is_none() => {
            "Needs calendar.ics in the data folder (About page)"
        }
        Slot::AiLimit if data.live.agents.limits == Default::default() => {
            "Turn on Claude Code limits under Integrations"
        }
        Slot::Task if data.next_task.is_none() => "Shows once a task has a time",
        _ => return None,
    })
}

// ---- the line over a game ---------------------------------------------------

/// One thin line for fullscreen games. Returns where it is.
pub fn draw_game_bar(d2d: &D2dRenderer, data: &ShellData<'_>, canvas_w: f32) -> Rect {
    let f = &d2d.font_tiny;
    let mut parts: Vec<(String, D2D1_COLOR_F)> = vec![(clock_hhmm(), TEXT_PRIMARY)];
    if let Some(t) = live_timer(data.timer, data.quick) {
        parts.push((t.formatted_remaining(), timer_color(t)));
    } else if data.stopwatch.running {
        parts.push((format_clock(data.stopwatch.elapsed()), AMBER));
    }
    if let Some(p) = data.power {
        let col = if p.charging {
            EMERALD
        } else if p.pct <= 20 {
            ROSE
        } else {
            TEXT_SECONDARY
        };
        parts.push((format!("{}%", p.pct), col));
    }
    for (name, v) in [("CPU", data.sys.cpu), ("GPU", data.sys.gpu)] {
        parts.push((
            format!("{name} {:.0}%", v * 100.0),
            if v >= 0.95 { ROSE } else { TEXT_SECONDARY },
        ));
    }
    if let Some(s) = data.live.agents.summary.as_ref().filter(|_| data.live.agents.needs_you()) {
        let t = format!("{} {}", fit_text(d2d, &s.label, f, 120.0), s.detail);
        parts.push((t, AMBER));
    }
    let talking = talkers(data.discord);
    if !talking.is_empty() {
        parts.push((fit_text(d2d, &talking, f, 160.0), EMERALD));
    }
    let widths: Vec<f32> = parts.iter().map(|(t, _)| d2d.measure_text(t, f)).collect();
    let w = widths.iter().sum::<f32>() + 14.0 * (parts.len() as f32 - 1.0) + 24.0;
    let b = Rect::new((canvas_w - w) * 0.5, 0.0, w, 18.0);
    // Square at the screen edge, like the island.
    d2d.push_clip(b.x, 0.0, b.w, b.h);
    d2d.fill_round_rect(b.x, -10.0, b.w, b.h + 10.0, 7.0, rgba(9, 10, 16, 0.80));
    d2d.pop_clip();
    let mut x = b.x + 12.0;
    for ((t, col), tw) in parts.iter().zip(widths) {
        d2d.draw_text(t, x, 0.0, tw + 2.0, b.h - 1.0, *col, f, 0);
        x += tw + 14.0;
    }
    b
}

/// Names of the others speaking in the Discord call.
pub fn talkers(dc: &DiscordVoiceState) -> String {
    if dc.rpc != crate::modules::discord::RpcStatus::Ready || dc.channel.is_none() {
        return String::new();
    }
    let v: Vec<&str> = dc
        .users
        .iter()
        .filter(|u| u.speaking && !u.is_me)
        .map(|u| u.name.as_str())
        .collect();
    v.join(", ")
}

fn activity_color(kind: ActivityKind) -> D2D1_COLOR_F {
    match kind {
        ActivityKind::Call | ActivityKind::Download => EMERALD,
        ActivityKind::Job => VIOLET,
        ActivityKind::Meeting => AMBER,
    }
}

/// Progress ring, or a slowly turning arc while the total is unknown.
fn draw_activity_ring(
    d2d: &D2dRenderer,
    a: &Activity,
    t: f32,
    cx: f32,
    cy: f32,
    r: f32,
    stroke: f32,
) {
    let col = activity_color(a.kind);
    d2d.draw_circle(cx, cy, r, rgba(255, 255, 255, 0.15), stroke);
    match a.frac {
        Some(f) => d2d.draw_arc_ring(cx, cy, r, -90.0, f.clamp(0.0, 1.0) * 360.0, col, stroke),
        None => d2d.draw_arc_ring(cx, cy, r, (t * 120.0) % 360.0, 100.0, col, stroke),
    }
}

/// Icon or ring | what it is | how far along it is.
fn draw_activity(d2d: &D2dRenderer, a: &Activity, t: f32, x: f32, y: f32, w: f32, h: f32) {
    let col = activity_color(a.kind);
    let cy = y + h * 0.5;
    if a.kind == ActivityKind::Call {
        draw_icon_mic(d2d, x + 22.0, cy, 6.5, col, false);
    } else {
        draw_activity_ring(d2d, a, t, x + 22.0, cy, 7.5, 2.2);
    }
    let detail = if a.detail.is_empty() {
        format_clock(a.since.elapsed())
    } else {
        a.detail.clone()
    };
    let dw = d2d.measure_text(&detail, &d2d.font_semibold) + 4.0;
    let label = fit_text(d2d, &a.label, &d2d.font_small, w - 36.0 - dw - 24.0);
    d2d.draw_text(
        &label,
        x + 36.0,
        y,
        w - 36.0 - dw - 20.0,
        h,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        &detail,
        x + w - 16.0 - dw,
        y,
        dw,
        h,
        col,
        &d2d.font_semibold,
        2,
    );
}

/// Whether the collapsed bar should show the live lyric line.
pub fn lyric_ticker_active(data_lyrics: &LyricsResult, show: bool, playing: bool) -> bool {
    show && playing && !data_lyrics.synced.is_empty()
}

fn draw_mascot_eyes(d2d: &D2dRenderer, cx: f32, cy: f32, mood: MascotMood, look_x: f32) {
    let offset = 7.5;
    let pupil_dx = look_x * 1.4;
    match mood {
        MascotMood::Awake => {
            d2d.fill_round_rect(
                cx - offset - 2.6 + pupil_dx,
                cy - 4.2,
                5.2,
                8.4,
                2.6,
                PILL_WHITE,
            );
            d2d.fill_round_rect(
                cx + offset - 2.6 + pupil_dx,
                cy - 4.2,
                5.2,
                8.4,
                2.6,
                PILL_WHITE,
            );
        }
        MascotMood::Doze => {
            d2d.draw_line(
                cx - offset - 3.0,
                cy + 1.0,
                cx - offset + 3.0,
                cy + 1.0,
                TEXT_MUTED,
                1.8,
            );
            d2d.draw_line(
                cx + offset - 3.0,
                cy + 1.0,
                cx + offset + 3.0,
                cy + 1.0,
                TEXT_MUTED,
                1.8,
            );
            d2d.draw_text(
                "z",
                cx + offset + 5.0,
                cy - 9.0,
                10.0,
                10.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                0,
            );
        }
        MascotMood::Blink => {
            d2d.draw_line(
                cx - offset - 2.6,
                cy,
                cx - offset + 2.6,
                cy,
                PILL_WHITE,
                2.0,
            );
            d2d.draw_line(
                cx + offset - 2.6,
                cy,
                cx + offset + 2.6,
                cy,
                PILL_WHITE,
                2.0,
            );
        }
        MascotMood::Wave => {
            d2d.draw_arc_ring(cx - offset, cy + 2.0, 3.6, 200.0, 140.0, PILL_WHITE, 2.0);
            d2d.draw_arc_ring(cx + offset, cy + 2.0, 3.6, 200.0, 140.0, PILL_WHITE, 2.0);
        }
    }
}
