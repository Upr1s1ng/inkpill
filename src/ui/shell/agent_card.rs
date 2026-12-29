//! AI agents on the island: the quiet dot, the wide note on the closed island, the permission
//! card, and their part of the Integrations page.

use super::settings::{choice_row, integration_card, section_label, toggle_card};
use super::*;
use crate::modules::agents::{Agent, Ask, Limits, Link, Show, Summary};

pub const ASK_W: f32 = 480.0;
/// Rows shown at once; the wheel moves through the rest.
pub const ASK_ROWS: usize = 8;
const ROW: f32 = 17.0;
const PAD: f32 = 16.0;
const TOP: f32 = 52.0;
const FOOT: f32 = 54.0;
/// Room for the text inside its box. A little less than the box, so that no row can be cut off
/// by a rounding error.
const TEXT_W: f32 = ASK_W - 2.0 * PAD - 24.0 - 10.0;

pub fn agent_color(s: Show) -> D2D1_COLOR_F {
    match s {
        Show::Needs => AMBER,
        Show::Failed => ROSE,
        Show::Done => EMERALD,
        Show::Working => VIOLET,
    }
}

/// The prompt of a terminal.
pub(super) fn draw_icon_prompt(d2d: &D2dRenderer, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
    let t = (r * 0.28).max(1.4);
    d2d.draw_polyline(
        &[
            (cx - r * 0.85, cy - r * 0.65),
            (cx - r * 0.15, cy),
            (cx - r * 0.85, cy + r * 0.65),
        ],
        col,
        t,
    );
    d2d.draw_line(
        cx + r * 0.1,
        cy + r * 0.7,
        cx + r * 0.9,
        cy + r * 0.7,
        col,
        t,
    );
}

/// Splits a request into the rows of the card.
pub fn ask_rows(d2d: &D2dRenderer, text: &str) -> Vec<String> {
    let f = &d2d.font_mono;
    let one = d2d.measure_text("0", f);
    crate::modules::agents::wrap(&crate::modules::agents::plain(text), TEXT_W, |c| {
        if c.is_ascii() {
            one
        } else {
            d2d.measure_text(c.encode_utf8(&mut [0; 4]), f)
        }
    })
}

pub fn ask_size(rows: usize) -> (f32, f32) {
    (
        ASK_W,
        TOP + 16.0 + rows.clamp(1, ASK_ROWS) as f32 * ROW + FOOT,
    )
}

/// Room the dot takes at the right end of the closed island, when there is one.
pub fn agent_dot_w(data: &LiveInfo, stage: &Stage) -> f32 {
    match dot_of(data, stage) {
        Some(s) if s.count > 1 => 22.0,
        Some(_) => 12.0,
        None => 0.0,
    }
}

/// Something is going on that is not worth more than a dot.
fn dot_of<'a>(live: &'a LiveInfo, stage: &Stage) -> Option<&'a Summary> {
    let s = live.agents.summary.as_ref()?;
    (![stage.main, stage.side].contains(&Some(Live::Agent))).then_some(s)
}

/// The dot, ending at `right`. Square, to be told from the round ones for camera and microphone.
pub(super) fn draw_agent_dot(d2d: &D2dRenderer, data: &ShellData<'_>, right: f32, cy: f32) {
    let Some(s) = dot_of(data.live, &data.stage) else {
        return;
    };
    let col = agent_color(s.show);
    let mut x = right - 7.0;
    if s.count > 1 {
        let t = s.count.min(9).to_string();
        d2d.draw_text(
            &t,
            right - 9.0,
            cy - 8.0,
            10.0,
            16.0,
            col,
            &d2d.font_tiny,
            0,
        );
        x -= 10.0;
    }
    d2d.fill_round_rect(x, cy - 3.5, 7.0, 7.0, 2.2, col);
}

/// The wide note: what it is about on the left, what happened on the right.
pub(super) fn draw_agent_live(d2d: &D2dRenderer, s: &Summary, x: f32, y: f32, w: f32, h: f32) {
    let col = agent_color(s.show);
    let cy = y + h * 0.5;
    if s.show == Show::Needs {
        d2d.fill_glow(x + 22.0, cy, 24.0, 16.0, with_alpha(col, 0.40));
    }
    if s.show == Show::Done {
        draw_icon_check(d2d, x + 22.0, cy, 7.0, col);
    } else {
        draw_icon_prompt(d2d, x + 22.0, cy, 7.0, col);
    }
    let dw = d2d.measure_text(s.detail, &d2d.font_semibold) + 4.0;
    let room = w - 38.0 - dw - 24.0;
    let label = fit_text(d2d, &s.label, &d2d.font_small, room);
    d2d.draw_text(
        &label,
        x + 38.0,
        y,
        room + 4.0,
        h,
        TEXT_PRIMARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        s.detail,
        x + w - 16.0 - dw,
        y,
        dw,
        h,
        col,
        &d2d.font_semibold,
        2,
    );
}

pub fn agent_live_width(d2d: &D2dRenderer, s: &Summary) -> f32 {
    let w = d2d.measure_text(&s.label, &d2d.font_small)
        + d2d.measure_text(s.detail, &d2d.font_semibold)
        + 90.0;
    w.clamp(if s.show == Show::Needs { 280.0 } else { 220.0 }, 420.0)
}

/// The request, all of it, and two buttons. Neither is chosen in advance.
pub(super) fn draw_ask(d2d: &D2dRenderer, a: &Ask, b: Rect, hits: &mut UiHitMap) {
    hits.push(b, UiAction::AgentOpen);
    let left = a.until.saturating_duration_since(std::time::Instant::now());
    let ready = a.shown.elapsed() >= crate::modules::agents::ASK_GUARD;

    // Who asks, and for which tool.
    d2d.fill_round_rect(
        b.x + PAD,
        b.y + 13.0,
        28.0,
        28.0,
        9.0,
        with_alpha(AMBER, 0.20),
    );
    draw_icon_prompt(d2d, b.x + PAD + 14.0, b.y + 27.0, 7.5, AMBER);
    let tx = b.x + PAD + 38.0;
    let more = if a.more > 0 {
        format!("+{}", a.more)
    } else {
        String::new()
    };
    let mw = if a.more > 0 {
        d2d.measure_text(&more, &d2d.font_small) + 16.0
    } else {
        0.0
    };
    let tw = b.x + b.w - PAD - mw - tx;
    let title = format!(
        "{} wants to use {}",
        a.agent.name(),
        crate::modules::agents::plain(&a.tool)
    );
    let title = fit_text(d2d, &title, &d2d.font_semibold, tw);
    d2d.draw_as_is(
        &title,
        tx,
        b.y + 11.0,
        tw,
        17.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    let who = fit_text(
        d2d,
        &crate::modules::agents::plain(&a.project),
        &d2d.font_small,
        tw,
    );
    d2d.draw_as_is(
        &who,
        tx,
        b.y + 28.0,
        tw,
        15.0,
        TEXT_MUTED,
        &d2d.font_small,
        0,
    );
    if a.more > 0 {
        let r = Rect::new(b.x + b.w - PAD - mw + 6.0, b.y + 17.0, mw - 6.0, 20.0);
        d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, rgba(255, 255, 255, 0.10));
        d2d.draw_text(
            &more,
            r.x,
            r.y,
            r.w,
            r.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            1,
        );
    }

    let view = a.rows.len().clamp(1, ASK_ROWS);
    let top = a.top.min(a.rows.len().saturating_sub(view));
    let area = Rect::new(
        b.x + PAD,
        b.y + TOP,
        b.w - 2.0 * PAD,
        16.0 + view as f32 * ROW,
    );
    d2d.fill_round_rect(area.x, area.y, area.w, area.h, 10.0, rgba(0, 0, 0, 0.36));
    d2d.draw_round_rect(
        area.x,
        area.y,
        area.w,
        area.h,
        10.0,
        rgba(255, 255, 255, 0.08),
        1.0,
    );
    for (i, row) in a.rows.iter().skip(top).take(view).enumerate() {
        let y = area.y + 8.0 + i as f32 * ROW;
        d2d.draw_as_is(
            row,
            area.x + 12.0,
            y,
            area.w - 20.0,
            ROW,
            TEXT_PRIMARY,
            &d2d.font_mono,
            0,
        );
    }
    let hidden = a.rows.len() - view;
    if hidden > 0 {
        let track = area.h - 12.0;
        let th = (track * view as f32 / a.rows.len() as f32).max(14.0);
        let ty = area.y + 6.0 + (track - th) * top as f32 / hidden as f32;
        d2d.fill_round_rect(
            area.x + area.w - 6.0,
            ty,
            3.0,
            th,
            1.5,
            rgba(255, 255, 255, 0.30),
        );
    }

    let by = area.y + area.h + 11.0;
    let below = a.rows.len() - top - view;
    let note = match below {
        0 => format!("{} s", left.as_secs_f32().ceil() as u32),
        1 => "1 more line, scroll to see it".to_string(),
        n => format!("{n} more lines, scroll to see them"),
    };
    let nc = if below > 0 { AMBER } else { TEXT_MUTED };
    d2d.draw_text(
        &note,
        b.x + PAD + 2.0,
        by,
        230.0,
        30.0,
        nc,
        &d2d.font_small,
        0,
    );
    let (bw, x) = (88.0, b.x + b.w - PAD);
    let layered = d2d.push_opacity(if ready { 1.0 } else { 0.45 });
    button(
        d2d,
        hits,
        Rect::new(x - bw * 2.0 - 8.0, by, bw, 30.0),
        "Deny",
        Btn::Secondary,
        UiAction::AgentAnswer(a.id, false),
    );
    button(
        d2d,
        hits,
        Rect::new(x - bw, by, bw, 30.0),
        "Allow",
        Btn::Tinted(EMERALD),
        UiAction::AgentAnswer(a.id, true),
    );
    if layered {
        d2d.pop_layer();
    }

    // Time left.
    let part = (left.as_secs_f32() / a.hold.as_secs_f32().max(0.1)).clamp(0.0, 1.0);
    let line = Rect::new(b.x + 26.0, b.y + b.h - 4.5, b.w - 52.0, 2.0);
    d2d.fill_round_rect(
        line.x,
        line.y,
        line.w,
        line.h,
        1.0,
        rgba(255, 255, 255, 0.10),
    );
    d2d.fill_round_rect(
        line.x,
        line.y,
        line.w * part,
        line.h,
        1.0,
        with_alpha(AMBER, 0.85),
    );
}

/// "42%, starts again at 14:20" for both windows.
fn limits_text(l: Limits) -> String {
    let now = crate::util::unix_now();
    let one = |name: &str, w: Option<(f32, u64)>| {
        let (pct, resets) = w?;
        let left = resets.saturating_sub(now) / 60;
        let when = match left {
            _ if resets == 0 => String::new(),
            m @ 0..=59 => format!(", resets in {m} min"),
            m @ 60..=2879 => format!(", resets in {} h", m / 60),
            m => format!(", resets in {} days", m / 1440),
        };
        Some(format!("{name}: {pct:.0}% used{when}"))
    };
    let parts: Vec<String> = [one("5 hours", l.five_hour), one("7 days", l.seven_day)]
        .into_iter()
        .flatten()
        .collect();
    if parts.is_empty() {
        "Shows after the next answer. Only subscriptions have limits.".into()
    } else {
        parts.join("   ·   ")
    }
}

/// Their part of the Integrations page. Returns where it ends.
pub(super) fn settings_agents(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) -> f32 {
    let v = &data.live.agents;
    let mut y = b.y;
    section_label(d2d, b.x, y, b.w, "AI AGENTS");
    y += 22.0;
    for agent in Agent::ALL {
        let link = v.links[agent as usize];
        let connect = UiAction::AgentPreview(agent, false);
        let off = UiAction::AgentDisconnect(agent, false);
        let (status, col, buttons): (&str, _, Vec<(&str, Btn, UiAction)>) = match link {
            Link::Missing => ("Not found on this PC", TEXT_MUTED, vec![]),
            Link::Off => (
                "Not connected",
                TEXT_MUTED,
                vec![("Connect", Btn::Tinted(AMBER), connect)],
            ),
            Link::On => (
                "Connected",
                EMERALD,
                vec![("Disconnect", Btn::Secondary, off)],
            ),
            Link::Broken => (
                "Needs a repair",
                AMBER,
                vec![
                    ("Remove", Btn::Secondary, off),
                    ("Repair", Btn::Tinted(AMBER), connect),
                ],
            ),
            Link::Unreadable => (
                "Its settings file can't be read, so it is left alone",
                ROSE,
                vec![],
            ),
        };
        let hint = match agent {
            Agent::Codex if link == Link::On => "One more step: type /hooks in Codex and trust the new entries.",
            _ => "Connecting adds hooks to its settings file; you see every line first. What they report stays on this PC.",
        };
        integration_card(
            d2d,
            hits,
            Rect::new(b.x, y, b.w, 118.0),
            AMBER,
            agent.name(),
            status,
            col,
            "Shows when it works, needs you or is done, and lets you allow or deny what it asks for.",
            Some(hint),
            |d, x, y, c| draw_icon_prompt(d, x, y, 9.0, c),
            &buttons,
        );
        y += 132.0;
    }
    if !v.error.is_empty() {
        d2d.draw_text(
            &v.error,
            b.x + 4.0,
            y - 8.0,
            b.w - 8.0,
            16.0,
            ROSE,
            &d2d.font_small,
            0,
        );
        y += 18.0;
    }
    if v.links.iter().any(|l| matches!(l, Link::On | Link::Broken)) {
        // In the order of time; the default comes first in the settings.
        const ORDER: [u8; 5] = [1, 2, 0, 3, 4];
        let r = Rect::new(b.x, y, b.w, 52.0);
        glass(d2d, r, 18.0, 1.0);
        let at = ORDER
            .iter()
            .position(|i| *i == cfg.pick(Pick::AgentHold))
            .unwrap_or(2);
        choice_row(
            d2d,
            hits,
            r,
            "Time to answer",
            "Then the agent asks in its own window",
            270.0,
            &["Off", "5 s", "8 s", "15 s", "30 s"],
            at,
            |i| UiAction::SetPick(Pick::AgentHold, ORDER[i]),
        );
        y += 66.0;
    }
    if matches!(v.limits_link, Link::On | Link::Off | Link::Broken) {
        let on = v.limits_link == Link::On;
        let act = if on {
            UiAction::AgentDisconnect(Agent::Claude, true)
        } else {
            UiAction::AgentPreview(Agent::Claude, true)
        };
        let limits = limits_text(v.limits);
        let desc = if on {
            limits.as_str()
        } else {
            "Reads them from its status line. Yours goes on working as before."
        };
        y = toggle_card(
            d2d,
            hits,
            b.x,
            y,
            b.w,
            &[("Claude Code limits", desc, on, act)],
        ) + 14.0;
    }
    y
}

/// What connecting would write, shown in place of the page until it is answered.
pub(super) fn settings_agent_preview(
    d2d: &D2dRenderer,
    p: &crate::modules::agents::Preview,
    b: Rect,
    hits: &mut UiHitMap,
) {
    let title = if p.limits {
        "Show the limits of Claude Code".to_string()
    } else {
        format!("Connect {}", p.agent.name())
    };
    d2d.draw_text(
        &title,
        b.x + 4.0,
        b.y,
        b.w,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    let mut y = b.y + 30.0;
    let mut put = |t: &str, col, f: &TextFormat, as_is: bool| {
        let one = d2d.measure_text("0", f);
        let rows = crate::modules::agents::wrap(t, b.w - 40.0, |c| {
            if as_is && c.is_ascii() {
                one
            } else {
                d2d.measure_text(c.encode_utf8(&mut [0; 4]), f)
            }
        });
        for r in rows {
            if as_is {
                d2d.draw_as_is(&r, b.x + 14.0, y, b.w - 24.0, 16.0, col, f, 0);
            } else {
                d2d.draw_text(&r, b.x + 4.0, y, b.w - 8.0, 16.0, col, f, 0);
            }
            y += 16.0;
        }
        y += 6.0;
    };
    put(
        if p.limits {
            "This is written to"
        } else {
            "This is added under \"hooks\" in"
        },
        TEXT_SECONDARY,
        &d2d.font_small,
        false,
    );
    put(&p.file, TEXT_PRIMARY, &d2d.font_mono, true);
    for r in &p.rows {
        put(r, SKY, &d2d.font_mono, true);
    }
    put(p.note, TEXT_SECONDARY, &d2d.font_small, false);
    if !p.backup.is_empty() {
        put(
            "The file as it is now is saved as",
            TEXT_SECONDARY,
            &d2d.font_small,
            false,
        );
        put(&p.backup, TEXT_PRIMARY, &d2d.font_mono, true);
    }
    y += 6.0;
    button(
        d2d,
        hits,
        Rect::new(b.x + 4.0, y, 110.0, 32.0),
        "Cancel",
        Btn::Secondary,
        UiAction::AgentCancel,
    );
    button(
        d2d,
        hits,
        Rect::new(b.x + 122.0, y, 110.0, 32.0),
        "Add it",
        Btn::Tinted(AMBER),
        UiAction::AgentConnect,
    );
}
