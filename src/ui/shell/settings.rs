//! The Settings window.

use super::*;

/// Settings window size in DIPs (client area).
pub const SETTINGS_W: f32 = 760.0;
pub const SETTINGS_H: f32 = 680.0;
/// Number of pages in the Settings window (snapshots render each).
pub const SETTINGS_PAGE_COUNT: usize = 8;
pub(super) const SIDEBAR_W: f32 = 196.0;

/// (label, subtitle) of each settings page, in sidebar order.
pub(super) const SETTINGS_PAGES: [(&str, &str); SETTINGS_PAGE_COUNT] = [
    ("General", "How Inkpill starts, hides and what keys it answers to"),
    ("Closed island", "What it shows at rest, and when it hides"),
    ("Behaviour", "Timing and placement of the island"),
    ("Alerts", "What pops out of the island, and for how long"),
    ("Appearance", "Make the island look and feel like yours"),
    ("Music & Focus", "Lyrics, water and focus timer"),
    ("Integrations", "Link the apps Inkpill can control"),
    ("About", "Version, updates and credits"),
];

thread_local! {
    /// While searching, every row drawn is noted here: (title, description, y).
    static ROWS: std::cell::RefCell<Option<Vec<(String, String, f32)>>> = const { std::cell::RefCell::new(None) };
}

fn note_row(title: &str, desc: &str, y: f32) {
    ROWS.with(|r| {
        if let Some(v) = r.borrow_mut().as_mut() {
            v.push((title.into(), desc.into(), y));
        }
    });
}

/// Does a setting answer `query` (every word, in English or the interface language)?
fn row_matches(query: &str, title: &str, desc: &str) -> bool {
    let hay = format!("{title} {desc} {} {}", crate::i18n::tr(title), crate::i18n::tr(desc)).to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

fn draw_page(d2d: &D2dRenderer, page: usize, cfg: &AppConfig, data: &ShellData<'_>, body: Rect, hits: &mut UiHitMap) {
    match page {
        0 => settings_general(d2d, cfg, data, body, hits),
        1 => settings_island(d2d, cfg, data, body, hits),
        2 => settings_behaviour(d2d, cfg, body, hits),
        3 => settings_alerts(d2d, cfg, data, body, hits),
        4 => settings_appearance(d2d, cfg, data, body, hits),
        5 => settings_music_focus(d2d, cfg, body, hits),
        6 => settings_integrations(d2d, cfg, data, body, hits),
        _ => settings_about(d2d, cfg, data, body, hits),
    }
}

/// Every row of every page. The pages themselves are the index: they are laid out unseen and
/// report their rows, so the search can never go stale. Call it while a frame is being drawn.
pub fn settings_index(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>) -> Vec<crate::modules::finder::SettingRow> {
    let mut all = Vec::new();
    for (page, (page_name, _)) in SETTINGS_PAGES.iter().enumerate() {
        ROWS.with(|r| *r.borrow_mut() = Some(Vec::new()));
        d2d.push_clip(0.0, 0.0, 0.0, 0.0);
        draw_page(d2d, page, cfg, data, Rect::new(0.0, 0.0, SETTINGS_W - SIDEBAR_W - 68.0, SETTINGS_H), &mut UiHitMap::default());
        d2d.pop_clip();
        for (title, desc, y) in ROWS.with(|r| r.borrow_mut().take()).unwrap_or_default() {
            all.push(crate::modules::finder::SettingRow { page: page as u8, page_name, title, desc, y: (y - 24.0).max(0.0) as u16 });
        }
    }
    all
}

/// Settings matching the search box, each leading to its page.
fn draw_search_results(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, body: Rect, hits: &mut UiHitMap) {
    let mut found = settings_index(d2d, cfg, data);
    found.retain(|r| row_matches(&data.live.find, &r.title, &r.desc));
    if found.is_empty() {
        d2d.draw_text("No setting matches", body.x, body.y, body.w, 60.0, TEXT_MUTED, &d2d.font_small, 1);
        return;
    }
    for (i, row) in found.iter().enumerate() {
        let r = Rect::new(body.x, body.y + i as f32 * 54.0, body.w, 48.0);
        glass(d2d, r, 14.0, if hits.hovered(r) { 1.8 } else { 1.0 });
        d2d.draw_text(&row.title, r.x + 18.0, r.y + 6.0, r.w - 150.0, 20.0, TEXT_PRIMARY, &d2d.font_small, 0);
        d2d.draw_text(&row.desc, r.x + 18.0, r.y + 25.0, r.w - 150.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
        d2d.draw_text(row.page_name, r.x + r.w - 128.0, r.y, 112.0, r.h, TEXT_SECONDARY, &d2d.font_tiny, 2);
        hits.push(r, UiAction::SettingsGoto(row.page, row.y));
    }
}

pub(super) fn settings_page_icon(page: usize, d2d: &D2dRenderer, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    match page {
        0 => draw_icon_gear(d2d, cx, cy, 7.5, col),
        1 => {
            d2d.draw_line(cx - 8.0, cy - 5.0, cx + 8.0, cy - 5.0, col, 1.4);
            d2d.fill_round_rect(cx - 5.5, cy - 5.0, 11.0, 7.0, 3.5, col);
        }
        2 => draw_icon_sliders_hud(d2d, cx, cy, 7.5, col),
        3 => draw_icon_timer_dial(d2d, cx, cy, 7.5, col),
        4 => draw_icon_layers(d2d, cx, cy, 7.5, col),
        5 => draw_icon_music(d2d, cx, cy, 7.5, col),
        6 => draw_icon_widgets(d2d, cx, cy, 7.5, col),
        _ => draw_icon_check(d2d, cx, cy, 7.5, col),
    }
}

/// The standalone Settings window: a sidebar of pages and the selected page beside it.
pub fn draw_settings_window(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    w: f32,
    h: f32,
    hits: &mut UiHitMap,
) {
    hits.clear();
    if data.live.setup > 0 {
        setup::draw_setup(d2d, cfg, data, w, h, hits);
        draw_nav(d2d, hits);
        return;
    }
    let page = (data.settings_page as usize).min(SETTINGS_PAGES.len() - 1);
    d2d.fill_rect(0.0, 0.0, w, h, rgba(11, 13, 21, 1.0));
    d2d.fill_glow(w * 0.55, 0.0, w * 0.5, 160.0, rgba(132, 118, 255, 0.18));
    d2d.fill_glow(w * 0.95, h, w * 0.45, 170.0, rgba(60, 160, 255, 0.10));

    // Sidebar.
    d2d.fill_rect(0.0, 0.0, SIDEBAR_W, h, rgba(255, 255, 255, 0.028));
    d2d.fill_rect(SIDEBAR_W - 1.0, 0.0, 1.0, h, rgba(255, 255, 255, 0.06));
    d2d.fill_round_rect_v(
        22.0,
        26.0,
        38.0,
        20.0,
        10.0,
        rgba(40, 42, 58, 1.0),
        rgba(6, 7, 12, 1.0),
    );
    d2d.draw_round_rect(22.0, 26.0, 38.0, 20.0, 10.0, rgba(255, 255, 255, 0.22), 1.0);
    d2d.fill_circle(49.0, 36.0, 3.2, rgba(132, 118, 255, 1.0));
    d2d.draw_text(
        "Inkpill",
        70.0,
        22.0,
        100.0,
        28.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        &format!("Settings  ·  v{}", env!("CARGO_PKG_VERSION")),
        24.0,
        56.0,
        SIDEBAR_W - 36.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    // Search box: typing anywhere in this window goes here.
    let find = &data.live.find;
    let sb = Rect::new(12.0, 82.0, SIDEBAR_W - 24.0, 32.0);
    glass(d2d, sb, 16.0, if find.is_empty() { 0.9 } else { 1.8 });
    draw_icon_search(d2d, sb.x + 17.0, sb.cy(), 5.0, TEXT_MUTED);
    let (txt, col) = if find.is_empty() { ("Type to search", TEXT_MUTED) } else { (find.as_str(), TEXT_PRIMARY) };
    d2d.draw_text(txt, sb.x + 32.0, sb.y, sb.w - 42.0, sb.h, col, &d2d.font_small, 0);
    for (i, (name, _)) in SETTINGS_PAGES.iter().enumerate() {
        let r = Rect::new(12.0, 126.0 + i as f32 * 44.0, SIDEBAR_W - 24.0, 38.0);
        let active = i == page && find.is_empty();
        let hov = hits.hovered(r);
        if active {
            d2d.fill_round_rect_v(
                r.x,
                r.y,
                r.w,
                r.h,
                12.0,
                rgba(255, 255, 255, 0.17),
                rgba(255, 255, 255, 0.07),
            );
            d2d.draw_round_rect_v(
                r.x,
                r.y,
                r.w,
                r.h,
                12.0,
                rgba(255, 255, 255, 0.24),
                rgba(255, 255, 255, 0.04),
                1.0,
            );
            d2d.fill_round_rect(
                r.x + 1.0,
                r.cy() - 8.0,
                3.0,
                16.0,
                1.5,
                rgba(150, 138, 255, 1.0),
            );
        } else if hov {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, rgba(255, 255, 255, 0.06));
        }
        let col = if active || hov {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        settings_page_icon(i, d2d, r.x + 24.0, r.cy(), col);
        d2d.draw_text(
            name,
            r.x + 46.0,
            r.y,
            r.w - 52.0,
            r.h,
            col,
            if active {
                &d2d.font_semibold
            } else {
                &d2d.font_small
            },
            0,
        );
        hits.push(r, UiAction::SettingsPage(i as u8));
    }
    d2d.draw_text(
        "Esc closes this window",
        24.0,
        h - 34.0,
        SIDEBAR_W - 36.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );

    // Page header + body.
    let cx = SIDEBAR_W + 28.0;
    let cw = w - cx - 28.0;
    let (head, sub) = if find.is_empty() { SETTINGS_PAGES[page] } else { ("Search", "Click a result to go to it") };
    d2d.draw_text(
        head,
        cx,
        20.0,
        cw,
        34.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    d2d.draw_text(
        sub,
        cx,
        56.0,
        cw,
        18.0,
        TEXT_MUTED,
        &d2d.font_small,
        0,
    );
    if page < 6 && find.is_empty() {
        let r = Rect::new(w - 28.0 - 132.0, 26.0, 132.0, 28.0);
        button(d2d, hits, r, "Restore defaults", Btn::Secondary, UiAction::ResetPage(page as u8));
    }
    // Scrollable body: pages draw top-down from `body.y`; we shift by the scroll offset, clip to
    // the visible band, then derive the scroll range from the lowest control that was placed.
    let view = Rect::new(cx - 8.0, 88.0, cw + 16.0, h - 88.0);
    let scroll = data.scroll as f32;
    let body = Rect::new(cx, 92.0 - scroll, cw - 12.0, h - 92.0 - 20.0);
    let first = hits.buttons.len();
    let first_sl = hits.sliders.len();
    d2d.push_clip(view.x, view.y, view.w, view.h);
    if find.is_empty() {
        draw_page(d2d, page, cfg, data, body, hits);
    } else {
        draw_search_results(d2d, cfg, data, body, hits);
    }
    d2d.pop_clip();
    let mut bottom = 0.0f32;
    for (r, _) in &hits.buttons[first..] {
        bottom = bottom.max(r.y + r.h);
    }
    for (r, _, _) in &hits.sliders[first_sl..] {
        bottom = bottom.max(r.y + r.h);
    }
    let content_h = bottom + scroll - 92.0 + 28.0;
    let visible_h = h - 92.0;
    let max_scroll = (content_h - visible_h).max(0.0);
    hits.scroll_max = max_scroll as usize;
    // Controls scrolled out of view must not take clicks.
    let clip = |r: &mut Rect| -> bool {
        let (x0, y0) = (r.x.max(view.x), r.y.max(view.y));
        let (x1, y1) = ((r.x + r.w).min(view.x + view.w), (r.y + r.h).min(view.y + view.h));
        if x1 <= x0 || y1 <= y0 {
            return false;
        }
        *r = Rect::new(x0, y0, x1 - x0, y1 - y0);
        true
    };
    let mut keep = first;
    for i in first..hits.buttons.len() {
        let mut item = hits.buttons[i];
        if clip(&mut item.0) {
            hits.buttons[keep] = item;
            keep += 1;
        }
    }
    hits.buttons.truncate(keep);
    let mut keep = first_sl;
    for i in first_sl..hits.sliders.len() {
        let mut item = hits.sliders[i];
        if clip(&mut item.0) {
            hits.sliders[keep] = item;
            keep += 1;
        }
    }
    hits.sliders.truncate(keep);
    if max_scroll > 0.0 {
        let track_y = 96.0;
        let track_h = h - track_y - 16.0;
        let thumb_h = (track_h * visible_h / content_h).max(32.0);
        let ty = track_y + (track_h - thumb_h) * (scroll / max_scroll);
        d2d.fill_round_rect(w - 10.0, ty, 4.0, thumb_h, 2.0, rgba(255, 255, 255, 0.22));
    }
    draw_nav(d2d, hits);
}

/// A numeric row: title + description, with a `−  value  +` stepper on the right.
pub(super) fn stepper_row(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    title: &str,
    desc: &str,
    value: &str,
    knob: Knob,
) {
    note_row(title, desc, r.y);
    d2d.draw_text(title, r.x + 18.0, r.y + 10.0, r.w - 240.0, 20.0, TEXT_PRIMARY, &d2d.font_small, 0);
    d2d.draw_text(desc, r.x + 18.0, r.y + 30.0, r.w - 240.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
    let (bw, vw) = (30.0, 84.0);
    let x0 = r.x + r.w - 16.0 - (bw * 2.0 + vw + 8.0);
    let y0 = r.cy() - 15.0;
    let minus = Rect::new(x0, y0, bw, 30.0);
    let plus = Rect::new(x0 + bw + vw + 8.0, y0, bw, 30.0);
    for (b, label, d) in [(minus, "−", -1i8), (plus, "+", 1i8)] {
        let hov = hits.hovered(b);
        glass(d2d, b, 15.0, if hov { 1.6 } else { 1.0 });
        d2d.draw_text(label, b.x, b.y, b.w, b.h, TEXT_PRIMARY, &d2d.font_semibold, 1);
        hits.push(b, UiAction::Adjust(knob, d));
    }
    d2d.draw_text(value, x0 + bw + 4.0, y0, vw, 30.0, TEXT_PRIMARY, &d2d.font_small, 1);
}

pub(super) fn clock_of(mins: u16) -> String {
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

/// Display text for a knob's current value.
pub(super) fn knob_text(cfg: &AppConfig, k: Knob) -> String {
    match k {
        Knob::HoverOpenDelay => format!("{} ms", cfg.hover_expand_delay_ms),
        Knob::HoverCloseDelay => format!("{} ms", cfg.hover_collapse_delay_ms),
        Knob::TopMargin => format!("{} px", cfg.top_margin_px as i32),
        Knob::MascotIdle => format!("{} s", cfg.mascot_idle_secs),
        Knob::WaterGoal => format!("{} ml", cfg.daily_goal_ml),
        Knob::BottleSize => format!("{} ml", cfg.bottle_size_ml),
        Knob::FocusMins => format!("{} min", cfg.pomodoro_focus_mins),
        Knob::BreakMins => format!("{} min", cfg.pomodoro_short_break_mins),
        Knob::QuietFrom => clock_of(cfg.quiet_from),
        Knob::QuietTo => clock_of(cfg.quiet_to),
        Knob::LyricOffset => format!("{:+.1} s", cfg.lyric_offset_ms as f32 / 1000.0),
    }
}

/// A glass card of stepper rows: `(title, description, knob)`.
pub(super) fn stepper_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    cfg: &AppConfig,
    x: f32,
    y: f32,
    w: f32,
    rows: &[(&str, &str, Knob)],
) -> f32 {
    const ROW_H: f32 = 56.0;
    let card = Rect::new(x, y, w, ROW_H * rows.len() as f32);
    glass(d2d, card, 18.0, 1.0);
    for (i, (t, d, k)) in rows.iter().enumerate() {
        let r = Rect::new(x, y + i as f32 * ROW_H, w, ROW_H);
        if i > 0 {
            row_divider(d2d, r);
        }
        stepper_row(d2d, hits, r, t, d, &knob_text(cfg, *k), *k);
    }
    card.h
}

pub(super) fn settings_behaviour(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    section_label(d2d, b.x, b.y, b.w, "OPENING AND CLOSING");
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        b.y + 22.0,
        b.w,
        &[
            (
                "Open on hover",
                "Off means click the island to open it",
                !cfg.open_click,
                UiAction::ToggleOpenClick,
            ),
            (
                "Step aside for tabs and buttons",
                "Lets clicks through. Hold Ctrl or rest at the top edge to use the island",
                cfg.step_aside,
                UiAction::ToggleStepAside,
            ),
        ],
    );
    let y = b.y + 22.0 + h + 10.0;
    let h2 = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y,
        b.w,
        &[
            ("Hover to open", "How long the pointer must rest before it opens", Knob::HoverOpenDelay),
            ("Hover to close", "How long after the pointer leaves before it closes", Knob::HoverCloseDelay),
        ],
    );
    let y = y + h2 + 20.0;
    section_label(d2d, b.x, y, b.w, "PLACEMENT");
    let h3 = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y + 22.0,
        b.w,
        &[("Gap from the top", "Space between the island and the screen edge", Knob::TopMargin)],
    );
    let y = y + 22.0 + h3 + 20.0;
    section_label(d2d, b.x, y, b.w, "MOTION");
    let r = Rect::new(b.x, y + 22.0, b.w, 56.0);
    glass(d2d, r, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        r,
        "Movement",
        "Calm glides into place without a bounce",
        230.0,
        &["Springy", "Quick", "Calm"],
        cfg.pick(Pick::Motion) as usize,
        |i| UiAction::SetPick(Pick::Motion, i as u8),
    );
}

/// A live preview of the closed island, and what its three places show. Returns the last card.
pub(super) fn slot_editor(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) -> Rect {
    use crate::modules::slots::{Slot, PLACES};
    let edit = (data.live.slot_edit as usize).min(2);

    // Preview: the top edge of a screen with the island as it will look.
    let p = Rect::new(b.x, b.y, b.w, 78.0);
    d2d.fill_round_rect_v(p.x, p.y, p.w, p.h, 18.0, rgba(74, 92, 138, 1.0), rgba(38, 46, 76, 1.0));
    let look = (MascotMood::Awake, 0.0);
    let w = slots_width(d2d, cfg, look, data).max(cfg.collapsed_width).min(p.w - 40.0);
    let isle = Rect::new(p.cx() - w * 0.5, p.y, w, cfg.collapsed_height);
    d2d.push_clip(p.x, p.y, p.w, p.h);
    d2d.fill_round_rect(isle.x, isle.y - 20.0, isle.w, isle.h + 20.0, isle.h * 0.5, BG_TOP);
    d2d.pop_clip();
    for (i, r) in draw_slots(d2d, cfg, look, data, isle).into_iter().enumerate() {
        // An empty slot can still be clicked at its place.
        let r = match (r.w > 0.0, i) {
            (true, _) => Rect::new(r.x - 6.0, r.y + 4.0, r.w + 12.0, r.h - 8.0),
            (false, 0) => Rect::new(isle.x + 8.0, r.y + 4.0, 24.0, r.h - 8.0),
            (false, 1) => Rect::new(isle.cx() - 12.0, r.y + 4.0, 24.0, r.h - 8.0),
            (false, _) => Rect::new(isle.x + isle.w - 32.0, r.y + 4.0, 24.0, r.h - 8.0),
        };
        if i == edit || hits.hovered(r) {
            d2d.draw_round_rect(r.x, r.y, r.w, r.h, r.h * 0.5, rgba(255, 255, 255, if i == edit { 0.55 } else { 0.2 }), 1.0);
        }
        hits.push(r, UiAction::EditSlot(i as u8));
    }
    let note = slot_note(cfg, data, cfg.slots[edit]).unwrap_or("Music, timers and calls take its place while they run");
    d2d.draw_text(note, p.x + 20.0, p.y + 50.0, p.w - 40.0, 16.0, rgba(255, 255, 255, 0.72), &d2d.font_tiny, 1);

    let r = Rect::new(b.x, p.y + p.h + 10.0, b.w, 52.0);
    glass(d2d, r, 18.0, 1.0);
    choice_row(d2d, hits, r, "Slots", "Pick a place, then what it shows", 230.0, &PLACES, edit, |i| UiAction::EditSlot(i as u8));
    let r = Rect::new(b.x, r.y + r.h + 8.0, b.w, 120.0);
    chip_card(
        d2d,
        hits,
        r,
        &Slot::ALL.map(|s| s.2),
        |k| Slot::ALL[k].0 == cfg.slots[edit],
        |k| UiAction::SetSlot(k as u8),
    );
    r
}

/// The closed island: its three slots with a live preview, auto-hide, and the line over games.
pub(super) fn settings_island(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let r = slot_editor(d2d, cfg, data, b, hits);
    let r = Rect::new(b.x, r.y + r.h + 10.0, b.w, 56.0);
    glass(d2d, r, 18.0, 1.0);
    choice_row(d2d, hits, r, "Ring beside the clock", "Fills up during the day", 230.0, &["Water", "Tasks", "Off"], cfg.status_ring.min(2) as usize, |i| {
        UiAction::SetStatusRing(i as u8)
    });
    let y = r.y + r.h + 10.0;
    let h = stepper_card(d2d, hits, cfg, b.x, y, b.w, &[("Eyes doze off after", "Time without you near the island", Knob::MascotIdle)]);

    let y = y + h + 20.0;
    section_label(d2d, b.x, y, b.w, "AUTO-HIDE");
    let hide = cfg.pick(Pick::AutoHide) as usize;
    let card = Rect::new(b.x, y + 22.0, b.w, if hide == 3 { 112.0 } else { 56.0 });
    glass(d2d, card, 18.0, 1.0);
    let r = Rect::new(card.x, card.y, card.w, 56.0);
    choice_row(d2d, hits, r, "Slide out of view", "Point at the top edge to see it", 280.0, &["Never", "Always", "Maximised", "Apps"], hide, |i| {
        UiAction::SetPick(Pick::AutoHide, i as u8)
    });
    if hide == 3 {
        let r = Rect::new(r.x, r.y + r.h, r.w, 56.0);
        row_divider(d2d, r);
        app_list_row(d2d, hits, r, "Apps to hide from", "One program name per line, like code.exe", 0);
    }
    let y = card.y + card.h + 10.0;
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        y,
        b.w,
        &[("Leave a thin line", "Shows where the island went", cfg.on(Flag::HideLine), UiAction::ToggleFlag(Flag::HideLine))],
    );

    let y = y + h + 20.0;
    section_label(d2d, b.x, y, b.w, "IN GAMES");
    let on = cfg.on(Flag::GameBar);
    let card = Rect::new(b.x, y + 22.0, b.w, if on { 108.0 } else { 52.0 });
    glass(d2d, card, 18.0, 1.0);
    let r = Rect::new(card.x, card.y, card.w, 52.0);
    setting_row(
        d2d,
        hits,
        r,
        "Thin line over games",
        "Time, battery and load over borderless games. Any overlay can cost a little speed",
        on,
        UiAction::ToggleFlag(Flag::GameBar),
    );
    if on {
        let r = Rect::new(r.x, r.y + r.h, r.w, 56.0);
        row_divider(d2d, r);
        app_list_row(d2d, hits, r, "Not recognised as a game?", "Add its program name to the list", 1);
    }
}

/// A row that opens one of `util::APP_LISTS`.
fn app_list_row(d2d: &D2dRenderer, hits: &mut UiHitMap, r: Rect, title: &str, desc: &str, list: u8) {
    button_row(d2d, hits, r, title, desc, "Edit list", UiAction::EditAppList(list));
}

/// Title, description and one button.
fn button_row(d2d: &D2dRenderer, hits: &mut UiHitMap, r: Rect, title: &str, desc: &str, label: &str, act: UiAction) {
    note_row(title, desc, r.y);
    d2d.draw_text(title, r.x + 18.0, r.y + 10.0, r.w - 150.0, 20.0, TEXT_PRIMARY, &d2d.font_small, 0);
    d2d.draw_text(desc, r.x + 18.0, r.y + 30.0, r.w - 150.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
    button(d2d, hits, Rect::new(r.x + r.w - 116.0, r.cy() - 15.0, 100.0, 30.0), label, Btn::Secondary, act);
}

pub(super) fn settings_music_focus(d2d: &D2dRenderer, cfg: &AppConfig, b: Rect, hits: &mut UiHitMap) {
    section_label(d2d, b.x, b.y, b.w, "LYRICS");
    let h = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        b.y + 22.0,
        b.w,
        &[("Default lyric sync", "Shift for songs without their own offset", Knob::LyricOffset)],
    );
    let h1 = toggle_card(
        d2d,
        hits,
        b.x,
        b.y + 22.0 + h + 10.0,
        b.w,
        &[
            (
                "Translate lyrics",
                "In your interface language, under each line. Sends the lyrics to mymemory.translated.net",
                cfg.on(Flag::TranslateLyrics),
                UiAction::ToggleFlag(Flag::TranslateLyrics),
            ),
            (
                "Bars follow the sound",
                "The music bars move with what the PC is playing. Nothing is recorded",
                cfg.on(Flag::LiveSpectrum),
                UiAction::ToggleFlag(Flag::LiveSpectrum),
            ),
        ],
    );
    let y = b.y + 22.0 + h + 10.0 + h1 + 20.0;
    section_label(d2d, b.x, y, b.w, "WATER");
    let h2 = stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y + 22.0,
        b.w,
        &[
            ("Daily goal", "How much you aim to drink per day", Knob::WaterGoal),
            ("Bottle size", "Amount added by one tap", Knob::BottleSize),
        ],
    );
    let y = y + 22.0 + h2 + 20.0;
    section_label(d2d, b.x, y, b.w, "FOCUS TIMER");
    stepper_card(
        d2d,
        hits,
        cfg,
        b.x,
        y + 22.0,
        b.w,
        &[
            ("Focus length", "Minutes per focus session", Knob::FocusMins),
            ("Break length", "Minutes per short break", Knob::BreakMins),
        ],
    );
}

pub(super) fn section_label(d2d: &D2dRenderer, x: f32, y: f32, w: f32, text: &str) {
    d2d.draw_text(text, x + 4.0, y, w, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
}

pub(super) fn row_divider(d2d: &D2dRenderer, r: Rect) {
    d2d.fill_rect(r.x + 18.0, r.y, r.w - 36.0, 1.0, rgba(255, 255, 255, 0.06));
}

/// One toggle row: title and a one-line description on the left, switch on the right.
pub(super) fn setting_row(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    title: &str,
    desc: &str,
    on: bool,
    action: UiAction,
) {
    note_row(title, desc, r.y);
    let hov = hits.hovered(r);
    if hov {
        d2d.fill_round_rect(
            r.x + 6.0,
            r.y + 3.0,
            r.w - 12.0,
            r.h - 6.0,
            12.0,
            rgba(255, 255, 255, 0.045),
        );
    }
    d2d.draw_text(
        title,
        r.x + 18.0,
        r.y + 8.0,
        r.w - 100.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        desc,
        r.x + 18.0,
        r.y + 28.0,
        r.w - 100.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let (sw, sh) = (38.0, 22.0);
    let (sx, sy) = (r.x + r.w - 18.0 - sw, r.cy() - sh * 0.5);
    if on {
        d2d.fill_round_rect_v(
            sx,
            sy,
            sw,
            sh,
            sh * 0.5,
            lighten(EMERALD, 0.15),
            rgba(30, 190, 130, 1.0),
        );
    } else {
        d2d.fill_round_rect(sx, sy, sw, sh, sh * 0.5, rgba(255, 255, 255, 0.14));
    }
    let kx = if on {
        sx + sw - sh * 0.5
    } else {
        sx + sh * 0.5
    };
    d2d.fill_circle(kx, sy + sh * 0.5 + 0.8, sh * 0.5 - 2.0, rgba(0, 0, 0, 0.25));
    d2d.fill_circle(kx, sy + sh * 0.5, sh * 0.5 - 2.0, PILL_WHITE);
    hits.push(r, action);
}

/// A card of toggle rows: `(title, description, on, action)`.
pub(super) fn toggle_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    x: f32,
    y: f32,
    w: f32,
    rows: &[(&str, &str, bool, UiAction)],
) -> f32 {
    const ROW_H: f32 = 52.0;
    let card_r = Rect::new(x, y, w, ROW_H * rows.len() as f32);
    glass(d2d, card_r, 18.0, 1.0);
    for (i, (t, d, on, a)) in rows.iter().enumerate() {
        let r = Rect::new(x, y + i as f32 * ROW_H, w, ROW_H);
        if i > 0 {
            row_divider(d2d, r);
        }
        setting_row(d2d, hits, r, t, d, *on, *a);
    }
    card_r.h
}

/// A row with a title/description on the left and a segmented control on the right.
pub(super) fn choice_row(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    title: &str,
    desc: &str,
    seg_w: f32,
    labels: &[&str],
    active: usize,
    action: impl Fn(usize) -> UiAction,
) {
    note_row(title, desc, r.y);
    d2d.draw_text(
        title,
        r.x + 18.0,
        r.y + 10.0,
        r.w - seg_w - 50.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_small,
        0,
    );
    d2d.draw_text(
        desc,
        r.x + 18.0,
        r.y + 30.0,
        r.w - seg_w - 50.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    segmented(
        d2d,
        hits,
        Rect::new(r.x + r.w - 16.0 - seg_w, r.cy() - 15.0, seg_w, 30.0),
        labels,
        active,
        action,
    );
}

/// A pill-shaped on/off chip.
pub(super) fn chip(d2d: &D2dRenderer, hits: &mut UiHitMap, r: Rect, label: &str, on: bool, action: UiAction) {
    let hov = hits.hovered(r);
    if on {
        d2d.fill_round_rect_v(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            rgba(255, 255, 255, 0.26),
            rgba(255, 255, 255, 0.12),
        );
        d2d.draw_round_rect_v(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            rgba(255, 255, 255, 0.28),
            rgba(255, 255, 255, 0.05),
            1.0,
        );
    } else {
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            rgba(255, 255, 255, if hov { 0.10 } else { 0.04 }),
        );
    }
    d2d.draw_text(
        label,
        r.x,
        r.y,
        r.w,
        r.h,
        if on { TEXT_PRIMARY } else { TEXT_MUTED },
        &d2d.font_small,
        1,
    );
    hits.push(r, action);
}

/// One shortcut: click it, then press the new keys.
fn hotkey_row(d2d: &D2dRenderer, cfg: &AppConfig, live: &LiveInfo, row: Rect, i: usize, hits: &mut UiHitMap) {
    let (what, _, _) = crate::hotkeys::ACTIONS[i];
    note_row(what, "Keyboard shortcut", row.y);
    let recording = live.key_rec == Some(i as u8);
    let taken = live.keys_taken & (1 << i) != 0;
    let hov = hits.hovered(row);
    let pill = Rect::new(row.x + 16.0, row.y + 6.0, 148.0, 24.0);
    d2d.fill_round_rect(pill.x, pill.y, pill.w, pill.h, 8.0, rgba(255, 255, 255, if hov { 0.15 } else { 0.09 }));
    let combo = crate::hotkeys::combo(cfg, i).text();
    let (text, col) = match (recording, taken) {
        (true, _) => ("Press the new keys", TEXT_PRIMARY),
        (_, true) => (combo.as_str(), TEXT_MUTED),
        _ => (combo.as_str(), TEXT_PRIMARY),
    };
    if recording {
        d2d.draw_round_rect(pill.x, pill.y, pill.w, pill.h, 8.0, rgba(132, 118, 255, 1.0), 1.5);
    }
    d2d.draw_text(text, pill.x, pill.y, pill.w, pill.h, col, &d2d.font_tiny, 1);
    let tx = pill.x + pill.w + 16.0;
    d2d.draw_text(what, tx, row.y, 180.0, row.h, TEXT_SECONDARY, &d2d.font_small, 0);
    let (note, col) = match (recording, taken) {
        (true, _) if !live.key_note.is_empty() => (live.key_note, AMBER),
        (true, _) => ("Esc cancels, Backspace resets", TEXT_MUTED),
        (_, true) => ("Taken by another app", AMBER),
        _ if hov => ("Change", TEXT_SECONDARY),
        _ => ("", TEXT_MUTED),
    };
    let nx = tx + 130.0;
    d2d.draw_text(note, nx, row.y, row.x + row.w - 16.0 - nx, row.h, col, &d2d.font_tiny, 2);
    hits.push(row, UiAction::RecordHotkey(i as u8));
}

pub(super) fn settings_general(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        b.y,
        b.w,
        &[
            (
                "Hide in fullscreen apps",
                "Stay out of the way of games and videos",
                cfg.hide_in_fullscreen,
                UiAction::ToggleHideFullscreen,
            ),
            (
                "Hide from screen capture",
                "Keep the island out of recordings and screen sharing",
                cfg.exclude_from_capture,
                UiAction::TogglePrivacy,
            ),
            (
                "Start with Windows",
                "Launch Inkpill when you sign in",
                data.autostart,
                UiAction::ToggleAutostart,
            ),
        ],
    );
    let y = b.y + h + 18.0;
    section_label(d2d, b.x, y, b.w, "KEYBOARD SHORTCUTS");
    let keys: Vec<usize> = crate::hotkeys::SHOWN.into_iter().filter(|i| crate::hotkeys::active(cfg, *i)).collect();
    let r = Rect::new(b.x, y + 22.0, b.w, 36.0 * keys.len() as f32);
    glass(d2d, r, 18.0, 1.0);
    for (n, i) in keys.into_iter().enumerate() {
        let row = Rect::new(r.x, r.y + n as f32 * 36.0, r.w, 36.0);
        if n > 0 {
            row_divider(d2d, row);
        }
        hotkey_row(d2d, cfg, data.live, row, i, hits);
    }
    let mr = Rect::new(b.x, r.y + r.h + 10.0, b.w, 56.0);
    glass(d2d, mr, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        mr,
        "Shortcut keys",
        "For the default ones",
        300.0,
        &["Ctrl+Alt", "Ctrl+Shift", "Win+Alt"],
        cfg.hotkey_mods.min(2) as usize,
        |i| UiAction::SetHotkeyMods(i as u8),
    );
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        mr.y + mr.h + 10.0,
        b.w,
        &[(
            "Extra shortcuts",
            "Play or pause, mute Discord or the microphone, and start or pause focus",
            cfg.on(Flag::MediaKeys),
            UiAction::ToggleFlag(Flag::MediaKeys),
        )],
    );
    let y = mr.y + mr.h + 10.0 + h + 18.0;
    section_label(d2d, b.x, y, b.w, "CLIPBOARD HISTORY");
    let r = Rect::new(b.x, y + 22.0, b.w, 56.0);
    glass(d2d, r, 18.0, 1.0);
    app_list_row(d2d, hits, r, "Never record from", "Password managers are always left out. Add your own programs", 2);
    toggle_card(
        d2d,
        hits,
        b.x,
        r.y + r.h + 10.0,
        b.w,
        &[(
            "Send to phone",
            "The shelf can put files on a page on your own Wi-Fi for 10 minutes, unencrypted",
            cfg.on(Flag::SendToPhone),
            UiAction::ToggleFlag(Flag::SendToPhone),
        )],
    );
}

pub(super) fn settings_alerts(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let stays = [1250u64, 1875, 2500, 3750, 5000];
    let cur = stays
        .iter()
        .position(|v| *v >= cfg.peek_duration_ms)
        .unwrap_or(2);
    let r = Rect::new(b.x, b.y, b.w, 64.0);
    glass(d2d, r, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        r,
        "Alerts stay",
        "How long a peek stays on screen",
        270.0,
        &["0.5×", "0.75×", "1×", "1.5×", "2×"],
        cur,
        |i| UiAction::SetPeekStay(stays[i]),
    );
    let y = b.y + r.h + 18.0;
    section_label(d2d, b.x, y, b.w, "SHOW ALERTS FOR");
    let tc_h = toggle_card(
        d2d,
        hits,
        b.x,
        y + 22.0,
        b.w,
        &[
            (
                "Volume & brightness",
                "A slider peek when you change either",
                cfg.hud_enabled,
                UiAction::ToggleHud,
            ),
            (
                "Downloads",
                "Finished downloads, with an Open button",
                cfg.download_alerts,
                UiAction::ToggleDownloadAlerts,
            ),
            (
                "USB, Bluetooth & network",
                "Plug-ins, connections, device batteries, VPN and going offline",
                cfg.device_alerts,
                UiAction::ToggleDeviceAlerts,
            ),
            (
                "Charger & battery",
                "Plugged in, unplugged and fully charged (low battery always shows)",
                cfg.power_alerts,
                UiAction::TogglePowerAlerts,
            ),
            (
                "Reminders",
                "Water, task and timer banners",
                cfg.reminder_alerts,
                UiAction::ToggleReminderAlerts,
            ),
            (
                "Caps Lock & layout",
                "When you toggle Caps Lock or switch keyboard layout",
                cfg.key_alerts,
                UiAction::ToggleKeyAlerts,
            ),
            (
                "Windows notifications",
                if data.live.toast_denied {
                    "Allow Inkpill under Windows Settings > Privacy & security > Notifications"
                } else {
                    "Shows and lists them here. They are read on this PC only and never saved"
                },
                cfg.on(Flag::MirrorToasts),
                UiAction::ToggleFlag(Flag::MirrorToasts),
            ),
            (
                "Rain soon",
                "A heads-up for the city on your Home weather card",
                cfg.on(Flag::RainAlerts),
                UiAction::ToggleFlag(Flag::RainAlerts),
            ),
            (
                "Quiet hours",
                "Between the times below only volume, battery and media show",
                cfg.quiet_hours,
                UiAction::ToggleQuietHours,
            ),
            (
                "Quiet while you focus",
                "Messages wait until a focus round is over. Timers and tasks still show",
                cfg.on(Flag::FocusQuiet),
                UiAction::ToggleFlag(Flag::FocusQuiet),
            ),
            (
                "Reminder sounds",
                "A soft chime with timers and water reminders",
                cfg.chimes_enabled,
                UiAction::ToggleChimes,
            ),
            (
                "Interface sounds",
                "A quiet blip when an alert appears or the island opens",
                cfg.on(Flag::UiSounds),
                UiAction::ToggleFlag(Flag::UiSounds),
            ),
            (
                "Mute / deafen badge",
                "A badge beside the island while you're muted in a call",
                cfg.mute_indicator,
                UiAction::ToggleMuteIndicator,
            ),
        ],
    );
    let wr = Rect::new(b.x, y + 22.0 + tc_h + 10.0, b.w, 56.0);
    glass(d2d, wr, 18.0, 1.0);
    button_row(
        d2d,
        hits,
        wr,
        "Windows' own pop-ups",
        "Seeing everything twice? Switch the banners off in Windows",
        "Open",
        UiAction::WindowsAlerts,
    );
    let qy = wr.y + wr.h + 10.0;
    let times = [
        ("Quiet from", "When quiet hours begin", Knob::QuietFrom),
        ("Quiet until", "When alerts come back", Knob::QuietTo),
    ];
    let ly = qy + stepper_card(d2d, hits, cfg, b.x, qy, b.w, &times) + 18.0;
    section_label(d2d, b.x, ly, b.w, "LIVE ON THE ISLAND");
    let lh = toggle_card(
        d2d,
        hits,
        b.x,
        ly + 22.0,
        b.w,
        &[
            (
                "Call timer",
                "Zoom, Teams, Webex, Slack, Skype or WhatsApp using the microphone",
                cfg.on(Flag::CallTimer),
                UiAction::ToggleFlag(Flag::CallTimer),
            ),
            (
                "Downloads in progress",
                "Size and speed while a browser download is running",
                cfg.on(Flag::DownloadProgress),
                UiAction::ToggleFlag(Flag::DownloadProgress),
            ),
        ],
    );
    // Discord call speakers beside the island.
    let sy = ly + 22.0 + lh + 18.0;
    section_label(d2d, b.x, sy, b.w, "DISCORD SPEAKERS");
    let sr = Rect::new(b.x, sy + 22.0, b.w, 56.0 * 2.0);
    glass(d2d, sr, 18.0, 1.0);
    choice_row(
        d2d,
        hits,
        Rect::new(sr.x, sr.y, sr.w, 56.0),
        "Show speakers",
        "Profile pictures right of the island during a call",
        300.0,
        &["Off", "When talking", "Always"],
        cfg.speaker_mode.min(2) as usize,
        |i| UiAction::SetSpeakerMode(i as u8),
    );
    choice_row(
        d2d,
        hits,
        Rect::new(sr.x, sr.y + 56.0, sr.w, 56.0),
        "Max shown",
        "Beyond this, the rest fold into one +N chip",
        300.0,
        &["1", "2", "3", "4", "5", "6"],
        (cfg.speaker_max.clamp(1, 6) - 1) as usize,
        |i| UiAction::SetSpeakerMax(i as u8 + 1),
    );
}

pub(super) fn settings_appearance(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let styles = [
        IslandStyle::TopEdge,
        IslandStyle::FloatingPill,
        IslandStyle::Minimal,
    ];
    let si = styles.iter().position(|s| *s == cfg.style).unwrap_or(0);
    let monitors: Vec<String> = (1..=data.live.monitors.min(3)).map(|i| i.to_string()).collect();
    let mut monitor_labels = vec!["Main"];
    monitor_labels.extend(monitors.iter().map(String::as_str));
    // Then the values from 4 up (see `Pick::Monitor`).
    let last = monitors.len();
    monitor_labels.push("Pointer");
    let monitor = match cfg.pick(Pick::Monitor) as usize {
        p @ 4.. => last + p - 3,
        p => p.min(last),
    };
    let set_monitor = |i: usize| UiAction::SetPick(Pick::Monitor, if i > last { i - last + 3 } else { i } as u8);
    // (title, description, control width, choices, active, action)
    type Row<'a> = (&'a str, &'a str, f32, &'a [&'a str], usize, &'a dyn Fn(usize) -> UiAction);
    let set_style = |i: usize| UiAction::SetStyle(styles[i]);
    let mut rows: Vec<Row> = vec![
        ("Style", "Shape and position of the island", 230.0, &["Edge", "Pill", "Minimal"], si, &set_style),
        ("Theme", "Dark, light, or follow Windows", 230.0, &["Dark", "Light", "Auto"], cfg.theme.min(2) as usize, &|i| UiAction::SetTheme(i as u8)),
        (
            "Accent colour",
            "Auto: cover art",
            362.0,
            &["Auto", "Blue", "Violet", "Rose", "Green", "Amber", "Custom"],
            cfg.accent_theme.min(6) as usize,
            &|i| if i == 6 { UiAction::PromptAccent } else { UiAction::SetAccentTheme(i as u8) },
        ),
        (
            "Background",
            "Lets the desktop show through",
            230.0,
            &["Solid", "Soft", "Glass"],
            cfg.pick(Pick::Opacity) as usize,
            &|i| UiAction::SetPick(Pick::Opacity, i as u8),
        ),
        (
            "Drawing",
            "The graphics card costs ~100 MB of memory",
            230.0,
            &["Low memory", "Graphics card"],
            cfg.pick(Pick::Renderer) as usize,
            &|i| UiAction::SetPick(Pick::Renderer, i as u8),
        ),
        ("Island size", "Scales the whole island", 230.0, &["Compact", "Regular", "Large"], cfg.ui_size.min(2) as usize, &|i| UiAction::SetUiSize(i as u8)),
        ("Corner roundness", "How rounded the island's corners are", 230.0, &["Sharp", "Default", "Round"], cfg.roundness.min(2) as usize, &|i| UiAction::SetRoundness(i as u8)),
        ("Position", "Where the island sits along the top edge", 230.0, &["Centre", "Left", "Right"], cfg.h_position.min(2) as usize, &|i| UiAction::SetHPosition(i as u8)),
        (
            "Font",
            "Typeface used everywhere",
            300.0,
            &["System", "Bahnschrift", "Serif", "Mono"],
            cfg.pick(Pick::Font) as usize,
            &|i| UiAction::SetPick(Pick::Font, i as u8),
        ),
        ("Lyric text size", "Collapsed ticker and lyrics drawer", 230.0, &["Small", "Regular", "Large"], cfg.lyric_size.min(2) as usize, &|i| UiAction::SetLyricSize(i as u8)),
        ("Lyrics script", "Romanize Japanese kana and Korean (next song)", 230.0, &["Original", "Romanized"], cfg.romanize_lyrics as usize, &|i| UiAction::SetRomanize(i as u8)),
        ("Language", "Interface language", 330.0, &crate::i18n::LANG_CODES, cfg.language.min(7) as usize, &|i| UiAction::SetLanguage(i as u8)),
    ];
    if data.live.monitors > 1 {
        rows.insert(
            7,
            (
                "Display",
                "Numbered from the left. Pointer: the one you use",
                290.0,
                &monitor_labels,
                monitor,
                &set_monitor,
            ),
        );
    }
    let top = Rect::new(b.x, b.y, b.w, 56.0 * rows.len() as f32);
    glass(d2d, top, 18.0, 1.0);
    for (i, (title, desc, w, labels, active, action)) in rows.into_iter().enumerate() {
        let r = Rect::new(top.x, top.y + 56.0 * i as f32, top.w, 56.0);
        if i > 0 {
            row_divider(d2d, r);
        }
        choice_row(d2d, hits, r, title, desc, w, labels, active, action);
    }

    let mut y = top.y + top.h;
    let rows_h = toggle_card(
        d2d,
        hits,
        b.x,
        y + 10.0,
        b.w,
        &[
            (
                "Glow with the music",
                "A slow glow in the cover's colour while something plays",
                cfg.on(Flag::Glow),
                UiAction::ToggleFlag(Flag::Glow),
            ),
            (
                "Discord controls on Home",
                "Mute and deafen buttons on the Home tab",
                cfg.home_discord,
                UiAction::ToggleHomeDiscord,
            ),
        ],
    );
    y += 10.0 + rows_h + 16.0;

    section_label(d2d, b.x, y, b.w, "HEADER TABS  ·  HOME IS ALWAYS ON");
    y += 20.0;
    let tabs: Vec<(usize, ExpandedTab)> = ExpandedTab::ALL
        .iter()
        .copied()
        .enumerate()
        .skip(1)
        .collect();
    chip_card(
        d2d,
        hits,
        Rect::new(b.x, y, b.w, 52.0),
        &tabs.iter().map(|(_, t)| t.label()).collect::<Vec<_>>(),
        |k| cfg.hidden_tabs & (1 << tabs[k].0) == 0,
        |k| UiAction::ToggleTabVisible(tabs[k].0),
    );
    y += 52.0 + 14.0;

    section_label(d2d, b.x, y, b.w, "HOME SHOWS");
    y += 20.0;
    chip_card(
        d2d,
        hits,
        Rect::new(b.x, y, b.w, 86.0),
        &crate::config::HOME_ITEMS,
        |k| cfg.home_hidden & (1 << k) == 0,
        UiAction::ToggleHomeItem,
    );
    y += 86.0 + 14.0;

    section_label(d2d, b.x, y, b.w, "HOME CARD ORDER  ·  CLICK ONE TO MOVE IT UP");
    y += 20.0;
    let order: Vec<&str> = cfg.home_order.iter().map(|c| crate::config::HOME_CARDS[*c as usize]).collect();
    chip_card(
        d2d,
        hits,
        Rect::new(b.x, y, b.w, 52.0),
        &order,
        |k| k > 0,
        |k| UiAction::RaiseHomeCard(cfg.home_order[k]),
    );
    y += 52.0 + 14.0;

    let r = Rect::new(b.x, y, b.w, 56.0);
    glass(d2d, r, 18.0, 1.0);
    note_row("Weather city", "Home weather card and rain alerts", r.y);
    let city = if cfg.weather_city.is_empty() {
        "None. Set one to add weather to Home (Open-Meteo)".to_string()
    } else {
        cfg.weather_city.clone()
    };
    d2d.draw_text("Weather city", r.x + 18.0, r.y + 10.0, r.w - 150.0, 20.0, TEXT_PRIMARY, &d2d.font_small, 0);
    d2d.draw_text(&city, r.x + 18.0, r.y + 30.0, r.w - 150.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 0);
    button(d2d, hits, Rect::new(r.x + r.w - 116.0, r.cy() - 15.0, 100.0, 30.0), "Change", Btn::Secondary, UiAction::PromptCity);
}

/// A card holding one evenly spaced row of chips.
pub(super) fn chip_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    labels: &[&str],
    on: impl Fn(usize) -> bool,
    action: impl Fn(usize) -> UiAction,
) {
    glass(d2d, r, 18.0, 1.0);
    // More than eight chips wrap onto rows of five.
    let cols = if labels.len() > 8 { 5 } else { labels.len().max(1) };
    let gap = 6.0;
    let cw = (r.w - 28.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    for (k, label) in labels.iter().enumerate() {
        let cr = Rect::new(
            r.x + 14.0 + (k % cols) as f32 * (cw + gap),
            r.y + 12.0 + (k / cols) as f32 * 34.0,
            cw,
            28.0,
        );
        chip(d2d, hits, cr, label, on(k), action(k));
    }
}

/// A linked-service card: coloured badge, name, status line and buttons, with a longer note below.
#[allow(clippy::too_many_arguments)]
pub(super) fn integration_card(
    d2d: &D2dRenderer,
    hits: &mut UiHitMap,
    r: Rect,
    tint: D2D1_COLOR_F,
    name: &str,
    status: &str,
    status_col: D2D1_COLOR_F,
    note: &str,
    hint: Option<&str>,
    icon: impl Fn(&D2dRenderer, f32, f32, D2D1_COLOR_F),
    buttons: &[(&str, Btn, UiAction)],
) {
    note_row(name, note, r.y);
    card_tinted(d2d, r, tint, 0.16);
    let (bx, by) = (r.x + 18.0 + 20.0, r.y + 18.0 + 20.0);
    d2d.fill_glow(bx, by, 26.0, 26.0, with_alpha(tint, 0.25));
    d2d.fill_circle(bx, by, 20.0, with_alpha(tint, 0.28));
    icon(d2d, bx, by, lighten(tint, 0.35));
    d2d.draw_text(
        name,
        r.x + 70.0,
        r.y + 16.0,
        200.0,
        22.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.fill_circle(r.x + 76.0, r.y + 48.0, 3.5, status_col);
    d2d.draw_text(
        status,
        r.x + 86.0,
        r.y + 39.0,
        r.w - 86.0 - 210.0,
        18.0,
        status_col,
        &d2d.font_small,
        0,
    );
    let mut x = r.x + r.w - 18.0;
    for (label, kind, act) in buttons.iter().rev() {
        let bw = 96.0;
        x -= bw;
        button(
            d2d,
            hits,
            Rect::new(x, r.y + 20.0, bw, 32.0),
            label,
            *kind,
            *act,
        );
        x -= 8.0;
    }
    d2d.draw_text(
        note,
        r.x + 20.0,
        r.y + 70.0,
        r.w - 40.0,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );
    if let Some(h) = hint {
        d2d.draw_text(
            h,
            r.x + 20.0,
            r.y + 92.0,
            r.w - 40.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }
}

/// The calendar card. Returns where the next one starts.
fn settings_calendar(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) -> f32 {
    use crate::modules::agenda::LinkStatus;
    const NOTE: &str = "Today's events on Home, a countdown before meetings and a Join button on the alert.";
    const HOW: &str = "Copy your calendar's private iCal link, then press Paste link. It is stored encrypted on this PC.";
    let paste = ("Paste link", Btn::Tinted(AMBER), UiAction::CalendarPaste);
    let linked = vec![("Remove", Btn::Secondary, UiAction::CalendarRemove), ("Read now", Btn::Secondary, UiAction::CalendarRefresh)];
    let (status, col, hint, buttons) = match data.live.calendar {
        LinkStatus::Off if !data.live.calendar_note.is_empty() => (data.live.calendar_note.to_string(), ROSE, Some(HOW), vec![paste]),
        LinkStatus::Off if data.live.day.known => ("Read from calendar.ics".into(), EMERALD, Some(HOW), vec![paste]),
        LinkStatus::Off => ("Not connected".into(), TEXT_MUTED, Some(HOW), vec![paste]),
        LinkStatus::Loading => ("Reading…".into(), AMBER, None, linked),
        LinkStatus::Ok(at) => (format!("Connected, read at {}", crate::util::past_label(at)), EMERALD, Some("Read again every 15 minutes, straight from your calendar's own server."), linked),
        LinkStatus::Failed(why) => (why.to_string(), ROSE, None, linked),
    };
    integration_card(
        d2d,
        hits,
        Rect::new(b.x, b.y, b.w, 118.0),
        AMBER,
        "Calendar",
        &status,
        col,
        NOTE,
        hint,
        |d, x, y, c| draw_icon_today(d, x, y, 9.0, c),
        &buttons,
    );
    b.y + 118.0 + 14.0
}

pub(super) fn settings_integrations(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    if let Some(p) = &data.live.agents.preview {
        return settings_agent_preview(d2d, p, b, hits);
    }
    use crate::modules::discord::RpcStatus;
    use crate::modules::spotify::SpStatus;
    let card_h = 118.0;
    let b = Rect { y: settings_calendar(d2d, data, b, hits), ..b };

    // Spotify
    let short = |e: &str| -> String { e.chars().take(40).collect() };
    let sp_btn;
    let (sp_status, sp_col, sp_hint): (String, D2D1_COLOR_F, Option<&str>) = match &data
        .spotify
        .status
    {
        SpStatus::Connected => {
            sp_btn = vec![("Unlink", Btn::Secondary, UiAction::SpotifyDisconnect)];
            ("Linked".into(), EMERALD, None)
        }
        SpStatus::Waiting => {
            sp_btn = vec![];
            ("Approve in your browser…".into(), AMBER, None)
        }
        SpStatus::NeedsSetup => {
            sp_btn = vec![("Connect", Btn::Tinted(EMERALD), UiAction::SpotifyConnect)];
            ("Not linked".into(), TEXT_MUTED, Some("One-time setup: create a free app on Spotify's dashboard, copy its Client ID, then press Connect."))
        }
        SpStatus::Error(e) => {
            sp_btn = vec![("Retry", Btn::Tinted(EMERALD), UiAction::SpotifyConnect)];
            (short(e), ROSE, Some("One-time setup: create a free app on Spotify's dashboard, copy its Client ID, then press Connect."))
        }
    };
    integration_card(
        d2d,
        hits,
        Rect::new(b.x, b.y, b.w, card_h),
        EMERALD,
        "Spotify",
        &sp_status,
        sp_col,
        "Moves Spotify's own volume slider from the Music and Home tabs.",
        sp_hint,
        |d, x, y, c| draw_icon_music(d, x, y, 9.0, c),
        &sp_btn,
    );

    // Discord
    let dc_btn;
    let (dc_status, dc_col, dc_hint): (String, D2D1_COLOR_F, Option<&str>) = match &data.discord.rpc
    {
        RpcStatus::Ready => {
            dc_btn = vec![("Unlink", Btn::Secondary, UiAction::DiscordUnlink)];
            ("Linked".into(), EMERALD, None)
        }
        RpcStatus::NeedsSetup => {
            dc_btn = vec![(
                "Connect",
                Btn::Tinted(DISCORD_BLURPLE),
                UiAction::DiscordSetup,
            )];
            ("Not linked".into(), TEXT_MUTED, Some("One-time setup: paste your Discord app's Client ID and Secret (see the README guide)."))
        }
        RpcStatus::Authorizing => {
            dc_btn = vec![];
            ("Click Authorize in Discord…".into(), AMBER, None)
        }
        RpcStatus::Offline => {
            dc_btn = vec![("Unlink", Btn::Secondary, UiAction::DiscordUnlink)];
            (
                if data.discord.discord_running {
                    "Connecting…".into()
                } else {
                    "Open Discord to link".into()
                },
                TEXT_MUTED,
                None,
            )
        }
        RpcStatus::Error(e) => {
            dc_btn = vec![(
                "Reset",
                Btn::Tinted(DISCORD_BLURPLE),
                UiAction::DiscordUnlink,
            )];
            (short(e), ROSE, None)
        }
    };
    integration_card(
        d2d,
        hits,
        Rect::new(b.x, b.y + card_h + 14.0, b.w, card_h),
        DISCORD_BLURPLE,
        "Discord",
        &dc_status,
        dc_col,
        "Mute, deafen, leave calls and set each person's volume.",
        dc_hint,
        |d, x, y, c| draw_icon_mic(d, x, y, 9.0, c, false),
        &dc_btn,
    );
    d2d.draw_text(
        "Spotify and Discord stay linked on this PC only. Inkpill talks to Spotify's web API and to Discord's local app.",
        b.x + 4.0,
        b.y + card_h * 2.0 + 30.0,
        b.w - 8.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    settings_agents(d2d, cfg, data, Rect::new(b.x, b.y + card_h * 2.0 + 64.0, b.w, b.h), hits);
}

pub(super) fn settings_about(
    d2d: &D2dRenderer,
    cfg: &AppConfig,
    data: &ShellData<'_>,
    b: Rect,
    hits: &mut UiHitMap,
) {
    use crate::modules::updater::{UpStatus, CURRENT};
    let top = Rect::new(b.x, b.y, b.w, 74.0);
    card_tinted(d2d, top, rgba(132, 118, 255, 1.0), 0.14);
    d2d.draw_text(
        &format!("Inkpill v{CURRENT}"),
        top.x + 20.0,
        top.y + 12.0,
        top.w - 220.0,
        24.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    let (msg, col) = match &data.update.status {
        UpStatus::Idle => (
            "Press Check now to look for a newer version".to_string(),
            TEXT_MUTED,
        ),
        UpStatus::Checking => ("Checking…".to_string(), TEXT_SECONDARY),
        UpStatus::UpToDate => ("You're up to date".to_string(), EMERALD),
        UpStatus::Available(v) => (format!("v{v} is available"), AMBER),
        UpStatus::Downloading => ("Downloading and verifying…".to_string(), AMBER),
        UpStatus::Error(e) => (e.chars().take(48).collect(), ROSE),
    };
    d2d.draw_text(
        &msg,
        top.x + 20.0,
        top.y + 38.0,
        top.w - 220.0,
        20.0,
        col,
        &d2d.font_small,
        0,
    );
    let btn = Rect::new(top.x + top.w - 18.0 - 150.0, top.cy() - 16.0, 150.0, 32.0);
    match &data.update.status {
        UpStatus::Available(_) => button(
            d2d,
            hits,
            btn,
            "Install & restart",
            Btn::Tinted(EMERALD),
            UiAction::UpdateInstall,
        ),
        UpStatus::Checking | UpStatus::Downloading => button(
            d2d,
            hits,
            btn,
            "Please wait…",
            Btn::Secondary,
            UiAction::ToggleExpand,
        ),
        _ => button(
            d2d,
            hits,
            btn,
            "Check now",
            Btn::Secondary,
            UiAction::UpdateCheck,
        ),
    }
    let h = toggle_card(
        d2d,
        hits,
        b.x,
        top.y + top.h + 10.0,
        b.w,
        &[
            (
                "Check automatically",
                "Looks for a new version shortly after start, then every 12 hours",
                cfg.auto_update,
                UiAction::ToggleAutoUpdate,
            ),
            (
                "Try beta versions",
                "Also offers pre-releases, which may have rough edges",
                cfg.on(Flag::BetaUpdates),
                UiAction::ToggleFlag(Flag::BetaUpdates),
            ),
        ],
    );

    let y = top.y + top.h + 10.0 + h + 18.0;
    section_label(d2d, b.x, y, b.w, "ABOUT");
    let mut bx = b.x + b.w;
    for (w, label, act) in [
        (112.0, "Copy debug info", UiAction::CopyDebugInfo),
        (112.0, "Report a problem", UiAction::ReportProblem),
        (98.0, "Data folder", UiAction::OpenDataFolder),
        (66.0, "Logs", UiAction::OpenLogs),
    ] {
        bx -= w;
        button(
            d2d,
            hits,
            Rect::new(bx, y - 6.0, w, 26.0),
            label,
            Btn::Secondary,
            act,
        );
        bx -= 6.0;
    }
    let lines = [
        (
            "A lightweight Dynamic Island for Windows 10 and 11.",
            TEXT_PRIMARY,
        ),
        (
            "Pure Rust with Direct2D and DirectWrite. No Electron, no web views.",
            TEXT_SECONDARY,
        ),
        ("Made with AI assistance (Claude).", TEXT_SECONDARY),
        (
            "Settings and data live in %LOCALAPPDATA%\\Inkpill.",
            TEXT_MUTED,
        ),
    ];
    let r = Rect::new(b.x, y + 22.0, b.w, 26.0 * lines.len() as f32 + 20.0);
    glass(d2d, r, 18.0, 1.0);
    for (i, (t, c)) in lines.iter().enumerate() {
        d2d.draw_text(
            t,
            r.x + 20.0,
            r.y + 10.0 + i as f32 * 26.0,
            r.w - 40.0,
            26.0,
            *c,
            &d2d.font_small,
            0,
        );
    }
    button(
        d2d,
        hits,
        Rect::new(b.x, r.y + r.h + 12.0, 150.0, 28.0),
        "Reset settings",
        Btn::Secondary,
        UiAction::ResetSettings,
    );
    d2d.draw_text(
        "Restores every option to its default. Tasks, shelf and links are kept.",
        b.x + 162.0,
        r.y + r.h + 12.0,
        b.w - 162.0,
        28.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let y2 = r.y + r.h + 52.0;
    button(
        d2d,
        hits,
        Rect::new(b.x, y2, 150.0, 28.0),
        "Export settings",
        Btn::Secondary,
        UiAction::ExportSettings,
    );
    button(
        d2d,
        hits,
        Rect::new(b.x + 160.0, y2, 150.0, 28.0),
        "Import settings",
        Btn::Secondary,
        UiAction::ImportSettings,
    );
    d2d.draw_text(
        "Desktop\\inkpill-settings.json, no tokens",
        b.x + 322.0,
        y2,
        b.w - 322.0,
        28.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );

    button(d2d, hits, Rect::new(b.x, y2 + 38.0, 150.0, 28.0), "Run setup again", Btn::Secondary, UiAction::Setup(1));
    d2d.draw_text("Look, closed island and extras in three steps", b.x + 162.0, y2 + 38.0, b.w - 162.0, 28.0, TEXT_MUTED, &d2d.font_tiny, 0);

    let y3 = y2 + 86.0;
    section_label(d2d, b.x, y3, b.w, "WHAT'S NEW");
    button(d2d, hits, Rect::new(b.x + b.w - 112.0, y3 - 6.0, 112.0, 26.0), "All versions", Btn::Secondary, UiAction::OpenChangelog);
    let notes = crate::modules::updater::latest_notes();
    let nr = text_card(d2d, b.x, y3 + 26.0, b.w, &notes, TEXT_SECONDARY);
    let net: Vec<&str> = data.live.net.iter().map(String::as_str).collect();
    section_label(d2d, b.x, nr + 18.0, b.w, "NETWORK USE SINCE START");
    let nr = text_card(d2d, b.x, nr + 40.0, b.w, &net, TEXT_SECONDARY);
    if !data.live.log_tail.is_empty() {
        let y4 = nr + 18.0;
        section_label(d2d, b.x, y4, b.w, "RECENT LOG");
        let lines: Vec<&str> = data.live.log_tail.iter().map(String::as_str).collect();
        text_card(d2d, b.x, y4 + 22.0, b.w, &lines, TEXT_MUTED);
        // Text takes no clicks, but the page still has to scroll down to it.
        hits.push_slider(Rect::new(b.x, y4 + 22.0 + 20.0 * lines.len() as f32 + 16.0, 0.0, 0.0), u8::MAX, 0);
    } else {
        hits.push_slider(Rect::new(b.x, nr, 0.0, 0.0), u8::MAX, 0);
    }
}

/// Lines of small text on a card; returns its bottom edge.
fn text_card(d2d: &D2dRenderer, x: f32, y: f32, w: f32, lines: &[&str], col: D2D1_COLOR_F) -> f32 {
    let r = Rect::new(x, y, w, 20.0 * lines.len() as f32 + 16.0);
    glass(d2d, r, 14.0, 1.0);
    for (i, l) in lines.iter().enumerate() {
        d2d.draw_text(l, x + 16.0, y + 8.0 + i as f32 * 20.0, w - 32.0, 20.0, col, &d2d.font_tiny, 0);
    }
    y + r.h
}

#[cfg(test)]
mod tests {
    use super::row_matches;

    #[test]
    fn search_needs_every_word() {
        assert!(row_matches("rain", "Rain soon", "A heads-up"));
        assert!(row_matches("HEADS rain", "Rain soon", "A heads-up"));
        assert!(!row_matches("rain snow", "Rain soon", "A heads-up"));
    }
}
