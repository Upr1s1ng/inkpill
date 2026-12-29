//! Controls tab: volume, brightness, app mixer and system stats.

use super::*;
use crate::modules::bluetooth::BtDevice;

pub(super) fn draw_controls_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let half = (b.w - 12.0) * 0.5;
    // Volume
    let vr = Rect::new(b.x, b.y, half, 44.0);
    slider_thick(
        d2d,
        hits,
        vr,
        if data.master_muted {
            0.0
        } else {
            data.master_vol
        },
        if data.master_muted {
            rgba(120, 120, 130, 1.0)
        } else {
            PILL_WHITE
        },
        SLIDER_VOLUME,
        0,
    );
    let mute = Rect::new(vr.x + 4.0, vr.y + 4.0, 36.0, 36.0);
    let filled_past_icon = !data.master_muted && data.master_vol * vr.w > 40.0;
    draw_icon_speaker(
        d2d,
        mute.cx(),
        mute.cy(),
        8.0,
        if filled_past_icon {
            ICON_ON_WHITE
        } else {
            TEXT_PRIMARY
        },
        data.master_muted,
    );
    hits.push(mute, UiAction::ToggleMasterMute);
    let vtxt = if data.master_muted {
        "Muted".to_string()
    } else {
        format!("{}%", (data.master_vol * 100.0).round() as i32)
    };
    let past_text = !data.master_muted && data.master_vol > 0.86;
    d2d.draw_text(
        &vtxt,
        vr.x + vr.w - 64.0,
        vr.y,
        52.0,
        vr.h,
        if past_text {
            ICON_ON_WHITE
        } else {
            TEXT_PRIMARY
        },
        &d2d.font_semibold,
        2,
    );

    // Brightness
    let br = Rect::new(b.x + half + 12.0, b.y, half, 44.0);
    if data.brightness.supported {
        slider_thick(
            d2d,
            hits,
            br,
            data.brightness.level,
            AMBER,
            SLIDER_BRIGHTNESS,
            0,
        );
        draw_icon_sun(
            d2d,
            br.x + 22.0,
            br.cy(),
            8.0,
            if data.brightness.level * br.w > 40.0 {
                ICON_ON_WHITE
            } else {
                TEXT_PRIMARY
            },
        );
        d2d.draw_text(
            &format!("{}%", (data.brightness.level * 100.0).round() as i32),
            br.x + br.w - 64.0,
            br.y,
            52.0,
            br.h,
            if data.brightness.level > 0.86 {
                ICON_ON_WHITE
            } else {
                TEXT_PRIMARY
            },
            &d2d.font_semibold,
            2,
        );
    } else {
        d2d.fill_round_rect(br.x, br.y, br.w, br.h, 22.0, TRACK_BG);
        draw_icon_sun(d2d, br.x + 22.0, br.cy(), 8.0, TEXT_MUTED);
        d2d.draw_text(
            "Brightness not adjustable on this display",
            br.x + 42.0,
            br.y,
            br.w - 54.0,
            br.h,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }

    // App mixer
    let mut top = b.y + 56.0;
    if !data.bt_devices.is_empty() {
        draw_devices(d2d, data.bt_devices, Rect::new(b.x, top, b.w, 36.0));
        top += 46.0;
    }
    let mr = Rect::new(b.x, top, b.w, b.y + b.h - top);
    card(d2d, mr);
    d2d.draw_text(
        "App volume",
        mr.x + 14.0,
        mr.y + 6.0,
        200.0,
        20.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    let st = format!(
        "CPU {}%   GPU {}%   RAM {}%   C: {}%",
        (data.sys.cpu * 100.0).round() as i32,
        (data.sys.gpu * 100.0).round() as i32,
        (data.sys.ram * 100.0).round() as i32,
        (data.sys.disk * 100.0).round() as i32
    );
    d2d.draw_text(
        &st,
        mr.x + mr.w - 314.0,
        mr.y + 6.0,
        300.0,
        20.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        2,
    );
    let net = format!(
        "\u{2193} {}   \u{2191} {}",
        crate::modules::sysstats::fmt_rate(data.sys.net_down),
        crate::modules::sysstats::fmt_rate(data.sys.net_up)
    );
    d2d.draw_text(
        &net,
        mr.x + 14.0 + 80.0,
        mr.y + 6.0,
        220.0,
        20.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    if let Some((name, f)) = &data.top_proc {
        let t = format!(
            "Busiest: {} {}%",
            name.trim_end_matches(".exe"),
            (f * 100.0).round() as i32
        );
        d2d.draw_text(
            &t,
            mr.x + mr.w - 200.0,
            mr.y + mr.h - 20.0,
            186.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    }
    draw_sparkline(
        d2d,
        data.sys_hist,
        mr.x + 14.0,
        mr.y + mr.h - 22.0,
        120.0,
        16.0,
    );
    let row_h = 32.0;
    let rows = ((mr.h - 30.0) / row_h).floor().max(1.0) as usize;
    hits.scroll_area = Some(mr);
    hits.scroll_max = data.app_sessions.len().saturating_sub(rows);
    if data.app_sessions.is_empty() {
        d2d.draw_text(
            "No apps are playing audio",
            mr.x,
            mr.y + 30.0,
            mr.w,
            20.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
    }
    let start = data.scroll.min(hits.scroll_max);
    for (i, s) in data.app_sessions.iter().skip(start).take(rows).enumerate() {
        let ry = mr.y + 28.0 + i as f32 * row_h;
        let mono = name_color(&s.name);
        let mb = Rect::new(mr.x + 12.0, ry + 3.0, 24.0, 24.0);
        d2d.fill_circle(
            mb.cx(),
            mb.cy(),
            12.0,
            with_alpha(mono, if hits.hovered(mb) { 0.4 } else { 0.22 }),
        );
        if s.muted {
            draw_icon_speaker(d2d, mb.cx(), mb.cy(), 6.0, ROSE, true);
        } else {
            let initial: String = s
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            d2d.draw_text(
                &initial,
                mb.x,
                mb.y,
                mb.w,
                mb.h,
                mono,
                &d2d.font_semibold,
                1,
            );
        }
        hits.push(mb, UiAction::ToggleAppMute(s.pid));
        d2d.draw_text(
            &s.name,
            mr.x + 44.0,
            ry,
            130.0,
            30.0,
            if s.muted { TEXT_MUTED } else { TEXT_PRIMARY },
            &d2d.font_small,
            0,
        );
        slider_thin(
            d2d,
            hits,
            Rect::new(mr.x + 180.0, ry + 10.0, mr.w - 180.0 - 60.0, 10.0),
            s.volume,
            if s.muted { TEXT_MUTED } else { mono },
            SLIDER_APP,
            s.pid,
        );
        d2d.draw_text(
            &format!("{}%", (s.volume * 100.0).round() as i32),
            mr.x + mr.w - 54.0,
            ry,
            42.0,
            30.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
    }
}

/// Connected Bluetooth devices, side by side: a ring and a percentage, or just the name when the
/// device doesn't say.
fn draw_devices(d2d: &D2dRenderer, devices: &[BtDevice], r: Rect) {
    const MAX: usize = 3;
    let shown = devices.len().min(MAX);
    let more = devices.len() - shown;
    let more_w = if more > 0 { 44.0 } else { 0.0 };
    let gap = 10.0;
    let w = (r.w - more_w - gap * (shown as f32 - 1.0)) / shown as f32;
    for (i, dev) in devices.iter().take(shown).enumerate() {
        let c = Rect::new(r.x + i as f32 * (w + gap), r.y, w, r.h);
        card(d2d, c);
        let ix = c.x + 20.0;
        if let Some(pct) = dev.level {
            level_ring(d2d, ix, c.cy(), 11.0, 2.0, pct);
            d2d.draw_text(&format!("{pct}%"), c.x + c.w - 56.0, c.y, 44.0, c.h, level_color(pct), &d2d.font_semibold, 2);
        }
        draw_icon_bluetooth(d2d, ix, c.cy(), 5.5, TEXT_SECONDARY);
        let name_w = c.w - 40.0 - if dev.level.is_some() { 60.0 } else { 12.0 };
        d2d.draw_text(&fit_text(d2d, &dev.name, &d2d.font_small, name_w), c.x + 40.0, c.y, name_w, c.h, TEXT_PRIMARY, &d2d.font_small, 0);
    }
    if more > 0 {
        d2d.draw_text(&format!("+{more}"), r.x + r.w - more_w, r.y, more_w, r.h, TEXT_MUTED, &d2d.font_small, 2);
    }
}

/// Mute / deafen card on the Home tab (the Discord tab has the full controls).
pub(super) fn draw_discord_card(d2d: &D2dRenderer, hits: &mut UiHitMap, data: &ShellData<'_>, dr: Rect) {
    card_tinted(d2d, dr, DISCORD_BLURPLE, 0.18);
    let dot = if data.discord.in_voice() {
        EMERALD
    } else {
        DISCORD_BLURPLE
    };
    d2d.fill_glow(dr.x + 24.0, dr.cy(), 14.0, 14.0, with_alpha(dot, 0.35));
    d2d.fill_circle(dr.x + 24.0, dr.cy(), 5.0, dot);
    let status = if data.discord.in_voice() {
        "In voice"
    } else if data.discord.discord_running {
        "Not in a call"
    } else {
        "Not running"
    };
    d2d.draw_text(
        "Discord",
        dr.x + 44.0,
        dr.y + 5.0,
        220.0,
        18.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        status,
        dr.x + 44.0,
        dr.y + 21.0,
        220.0,
        16.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    use crate::modules::discord::RpcStatus;
    let right_btn = Rect::new(dr.x + dr.w - 196.0, dr.y + 7.0, 188.0, 30.0);
    if !data.discord.discord_running {
        d2d.draw_text(
            "Open Discord to use controls",
            right_btn.x - 40.0,
            dr.y,
            right_btn.w + 40.0,
            dr.h,
            TEXT_MUTED,
            &d2d.font_small,
            2,
        );
        return;
    }
    match &data.discord.rpc {
        RpcStatus::Ready => {
            let mute = Rect::new(dr.x + dr.w - 196.0, dr.y + 7.0, 92.0, 30.0);
            let deaf = Rect::new(dr.x + dr.w - 98.0, dr.y + 7.0, 90.0, 30.0);
            button(
                d2d,
                hits,
                mute,
                if data.discord.muted { "Unmute" } else { "Mute" },
                if data.discord.muted {
                    Btn::Tinted(ROSE)
                } else {
                    Btn::Secondary
                },
                UiAction::DiscordMute,
            );
            button(
                d2d,
                hits,
                deaf,
                if data.discord.deafened {
                    "Undeafen"
                } else {
                    "Deafen"
                },
                if data.discord.deafened {
                    Btn::Tinted(ROSE)
                } else {
                    Btn::Secondary
                },
                UiAction::DiscordDeafen,
            );
        }
        RpcStatus::NeedsSetup => button(
            d2d,
            hits,
            right_btn,
            "Link in Settings",
            Btn::Tinted(DISCORD_BLURPLE),
            UiAction::SelectTab(ExpandedTab::Settings),
        ),
        RpcStatus::Authorizing => {
            d2d.draw_text(
                "Click Authorize in Discord…",
                right_btn.x - 40.0,
                dr.y,
                right_btn.w + 40.0,
                dr.h,
                AMBER,
                &d2d.font_small,
                2,
            );
        }
        RpcStatus::Offline => {
            d2d.draw_text(
                "Connecting to Discord…",
                right_btn.x - 40.0,
                dr.y,
                right_btn.w + 40.0,
                dr.h,
                TEXT_MUTED,
                &d2d.font_small,
                2,
            );
        }
        RpcStatus::Error(e) => {
            let short: String = e.chars().take(34).collect();
            d2d.draw_text(
                &short,
                right_btn.x - 60.0,
                dr.y,
                right_btn.w + 60.0,
                dr.h,
                ROSE,
                &d2d.font_tiny,
                2,
            );
        }
    }
}
