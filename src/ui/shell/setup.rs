//! Setup in three short steps, drawn in the Settings window. The real island changes with every
//! click, and each step can be skipped.

use super::settings::{choice_row, clock_of, slot_editor, toggle_card};
use super::*;

/// (heading, what the step is for)
const STEPS: [(&str, &str); 3] = [
    (
        "Pick a look",
        "The island at the top of your screen changes right away",
    ),
    (
        "What it shows when closed",
        "Click a place, then choose what it shows",
    ),
    ("Extras", "All of these can be changed later"),
];

pub(super) fn draw_setup(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    let step = (data.live.setup as usize).clamp(1, 3);
    d2d.fill_rect(0.0, 0.0, w, h, rgba(11, 13, 21, 1.0));
    d2d.fill_glow(w * 0.5, 0.0, w * 0.6, 190.0, rgba(132, 118, 255, 0.18));
    let b = Rect::new(64.0, 132.0, w - 128.0, h - 132.0 - 92.0);

    let of = format!("{step} / 3");
    d2d.draw_as_is(&of, b.x, 34.0, 60.0, 18.0, TEXT_MUTED, &d2d.font_small, 0);
    let (head, sub) = STEPS[step - 1];
    d2d.draw_text(head, b.x, 54.0, b.w, 34.0, TEXT_PRIMARY, &d2d.font_title, 0);
    d2d.draw_text(
        sub,
        b.x,
        90.0,
        b.w,
        20.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    match step {
        1 => draw_looks(d2d, cfg, b, hits),
        2 => {
            let r = slot_editor(d2d, cfg, data, b, hits);
            if cfg.style == IslandStyle::Minimal {
                let y = r.y + r.h + 14.0;
                d2d.draw_text(
                    "The minimal line has no room for these. Edge and Pill show them",
                    b.x,
                    y,
                    b.w,
                    20.0,
                    AMBER,
                    &d2d.font_small,
                    0,
                );
            }
        }
        _ => draw_extras(d2d, cfg, data, b, hits),
    }

    let y = h - 64.0;
    d2d.fill_rect(0.0, h - 84.0, w, 1.0, rgba(255, 255, 255, 0.07));
    button(
        d2d,
        hits,
        Rect::new(b.x, y, 120.0, 34.0),
        "Skip setup",
        Btn::Secondary,
        UiAction::Setup(0),
    );
    let next = Rect::new(b.x + b.w - 130.0, y, 130.0, 34.0);
    if step > 1 {
        button(
            d2d,
            hits,
            Rect::new(next.x - 110.0, y, 100.0, 34.0),
            "Back",
            Btn::Secondary,
            UiAction::Setup(step as u8 - 1),
        );
    }
    let (label, to) = if step == 3 {
        ("Done", 0)
    } else {
        ("Next", step as u8 + 1)
    };
    button(d2d, hits, next, label, Btn::Primary, UiAction::Setup(to));
}

/// The three styles, each on the top of a little screen.
fn draw_looks(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    let looks = [
        (IslandStyle::TopEdge, "Edge", "Part of the screen's edge"),
        (
            IslandStyle::FloatingPill,
            "Pill",
            "Floats just below the edge",
        ),
        (
            IslandStyle::Minimal,
            "Minimal",
            "A thin line until you need it",
        ),
    ];
    let gap = 14.0;
    let w = (b.w - 2.0 * gap) / 3.0;
    for (i, (style, name, what)) in looks.into_iter().enumerate() {
        let r = Rect::new(b.x + i as f32 * (w + gap), b.y, w, 196.0);
        let on = cfg.style == style;
        glass(d2d, r, 18.0, if hits.hovered(r) { 1.7 } else { 1.0 });
        if on {
            d2d.draw_round_rect(r.x, r.y, r.w, r.h, 18.0, rgba(150, 138, 255, 0.9), 1.6);
        }
        let s = Rect::new(r.x + 12.0, r.y + 12.0, r.w - 24.0, 112.0);
        d2d.fill_round_rect_v(
            s.x,
            s.y,
            s.w,
            s.h,
            10.0,
            rgba(86, 106, 156, 1.0),
            rgba(42, 50, 82, 1.0),
        );
        // Windows below it, so that it reads as a screen.
        d2d.fill_round_rect(
            s.x + 18.0,
            s.y + 44.0,
            s.w * 0.5,
            58.0,
            5.0,
            rgba(255, 255, 255, 0.13),
        );
        d2d.fill_round_rect(
            s.x + s.w * 0.5,
            s.y + 58.0,
            s.w * 0.4,
            44.0,
            5.0,
            rgba(255, 255, 255, 0.2),
        );
        d2d.push_clip(s.x, s.y, s.w, s.h);
        let ink = rgba(4, 5, 9, 1.0);
        let (cx, iw) = (s.cx(), 92.0);
        match style {
            IslandStyle::TopEdge => d2d.draw_top_edge_island(
                cx - iw * 0.5,
                s.y,
                iw,
                22.0,
                11.0,
                6.0,
                ink,
                ink,
                rgba(255, 255, 255, 0.0),
            ),
            IslandStyle::FloatingPill => {
                d2d.fill_round_rect(cx - iw * 0.5, s.y + 7.0, iw, 22.0, 11.0, ink)
            }
            IslandStyle::Minimal => d2d.fill_round_rect(cx - 26.0, s.y - 3.0, 52.0, 7.0, 3.5, ink),
        }
        if style != IslandStyle::Minimal {
            let y = s.y
                + if style == IslandStyle::TopEdge {
                    11.0
                } else {
                    18.0
                };
            for dx in [-4.5, 4.5] {
                d2d.fill_round_rect(
                    cx + dx - 1.5,
                    y - 3.0,
                    3.0,
                    6.0,
                    1.5,
                    rgba(255, 255, 255, 0.92),
                );
            }
        }
        d2d.pop_clip();
        d2d.draw_text(
            name,
            r.x + 16.0,
            r.y + 134.0,
            r.w - 50.0,
            22.0,
            TEXT_PRIMARY,
            &d2d.font_semibold,
            0,
        );
        d2d.draw_text(
            what,
            r.x + 16.0,
            r.y + 157.0,
            r.w - 28.0,
            18.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        if on {
            draw_icon_check(
                d2d,
                r.x + r.w - 24.0,
                r.y + 145.0,
                6.5,
                rgba(170, 160, 255, 1.0),
            );
        }
        hits.push(r, UiAction::SetStyle(style));
    }
    let y = b.y + 196.0 + 14.0;
    let r = Rect::new(b.x, y, b.w, 56.0 * 2.0);
    glass(d2d, r, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        Rect::new(r.x, r.y, r.w, 56.0),
        "Theme",
        "Auto follows Windows",
        230.0,
        &["Dark", "Light", "Auto"],
        cfg.theme.min(2) as usize,
        |i| UiAction::SetTheme(i as u8),
    );
    choice_row(
        d2d,
        hits,
        Rect::new(r.x, r.y + 56.0, r.w, 56.0),
        "Island size",
        "Scales the whole island",
        230.0,
        &["Compact", "Regular", "Large"],
        cfg.ui_size.min(2) as usize,
        |i| UiAction::SetUiSize(i as u8),
    );
}

fn draw_extras(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    let quiet = format!(
        "Between {} and {} only volume, battery and media show",
        clock_of(cfg.quiet_from),
        clock_of(cfg.quiet_to)
    );
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        b.y,
        b.w,
        &[
            (
                "Start with Windows",
                "Launch Inkpill when you sign in",
                data.autostart,
                UiAction::ToggleAutostart,
            ),
            (
                "Lyrics on the closed island",
                "Looks each song up on the internet by its title and artist",
                data.show_lyrics,
                UiAction::MediaToggleLyrics,
            ),
            (
                "Windows notifications",
                "Shows and lists them here. They are read on this PC only and never saved",
                cfg.on(Flag::MirrorToasts),
                UiAction::ToggleFlag(Flag::MirrorToasts),
            ),
            (
                "Quiet hours",
                &quiet,
                cfg.quiet_hours,
                UiAction::ToggleQuietHours,
            ),
            (
                "Thin line over games",
                "Time, battery and load over borderless games. Any overlay can cost a little speed",
                cfg.on(Flag::GameBar),
                UiAction::ToggleFlag(Flag::GameBar),
            ),
        ],
    );
    let y = b.y + h + 14.0;
    d2d.draw_text(
        "Discord, Spotify, a calendar and AI agents are linked in Settings > Integrations",
        b.x,
        y,
        b.w,
        20.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
}
