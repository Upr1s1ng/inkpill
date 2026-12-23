//! Discord tab and avatars.

use super::*;

pub(super) fn draw_discord_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    use crate::modules::discord::RpcStatus;
    let dc = data.discord;
    let live = dc.in_voice();
    let ready = dc.rpc == RpcStatus::Ready;

    // Header: where you are, and the call controls.
    let top = Rect::new(b.x, b.y, b.w, 52.0);
    card_tinted(d2d, top, DISCORD_BLURPLE, 0.22);
    let dot = if live { EMERALD } else { DISCORD_BLURPLE };
    d2d.fill_glow(top.x + 28.0, top.cy(), 16.0, 16.0, with_alpha(dot, 0.4));
    d2d.fill_circle(top.x + 28.0, top.cy(), 5.5, dot);
    let (title, sub): (String, String) = if !dc.discord_running {
        ("Discord".into(), "Not running".into())
    } else if !ready {
        ("Discord".into(), "Not linked yet".into())
    } else if let Some(ch) = &dc.channel {
        (
            ch.clone(),
            format!(
                "In voice  ·  {} {}",
                dc.users.len(),
                if dc.users.len() == 1 {
                    "person"
                } else {
                    "people"
                }
            ),
        )
    } else {
        ("Discord".into(), "Not in a call".into())
    };
    let btn_zone = if ready {
        100.0 + 96.0 + 88.0 + if live { 82.0 } else { 0.0 }
    } else {
        0.0
    };
    d2d.draw_text(
        &title,
        top.x + 46.0,
        top.y + 8.0,
        top.w - 56.0 - btn_zone,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_semibold,
        0,
    );
    d2d.draw_text(
        &sub,
        top.x + 46.0,
        top.y + 28.0,
        top.w - 56.0 - btn_zone,
        16.0,
        if live { EMERALD } else { TEXT_MUTED },
        &d2d.font_tiny,
        0,
    );
    if ready {
        let by = top.y + 11.0;
        let mut x = top.x + top.w - 10.0;
        if live {
            x -= 76.0;
            button(
                d2d,
                hits,
                Rect::new(x, by, 76.0, 30.0),
                "Leave",
                Btn::Tinted(ROSE),
                UiAction::DiscordLeave,
            );
            x -= 6.0;
        }
        x -= 90.0;
        button(
            d2d,
            hits,
            Rect::new(x, by, 90.0, 30.0),
            if dc.deafened { "Undeafen" } else { "Deafen" },
            if dc.deafened {
                Btn::Tinted(ROSE)
            } else {
                Btn::Secondary
            },
            UiAction::DiscordDeafen,
        );
        x -= 6.0;
        x -= 84.0;
        button(
            d2d,
            hits,
            Rect::new(x, by, 84.0, 30.0),
            if dc.muted { "Unmute" } else { "Mute" },
            if dc.muted {
                Btn::Tinted(ROSE)
            } else {
                Btn::Secondary
            },
            UiAction::DiscordMute,
        );
    }

    let body = Rect::new(b.x, top.y + top.h + 8.0, b.w, b.h - top.h - 8.0);
    if !ready {
        card(d2d, body);
        let (msg, col, action): (&str, D2D1_COLOR_F, Option<(&str, UiAction)>) = if !dc
            .discord_running
        {
            ("Open Discord to use these controls", TEXT_SECONDARY, None)
        } else {
            match &dc.rpc {
                RpcStatus::NeedsSetup => (
                    "Link Discord once to get mute, deafen and per-person volume",
                    TEXT_SECONDARY,
                    Some(("Open Settings", UiAction::SelectTab(ExpandedTab::Settings))),
                ),
                RpcStatus::Authorizing => ("Click Authorize in the Discord window", AMBER, None),
                RpcStatus::Error(_) => (
                    "Discord refused the link",
                    ROSE,
                    Some(("Open Settings", UiAction::SelectTab(ExpandedTab::Settings))),
                ),
                _ => ("Connecting to Discord…", TEXT_SECONDARY, None),
            }
        };
        let cy = body.cy() - if action.is_some() { 22.0 } else { 6.0 };
        d2d.draw_text(
            msg,
            body.x,
            cy - 10.0,
            body.w,
            22.0,
            col,
            &d2d.font_small,
            1,
        );
        if let RpcStatus::Error(e) = &dc.rpc {
            let short: String = e.chars().take(70).collect();
            d2d.draw_text(
                &short,
                body.x + 10.0,
                cy + 12.0,
                body.w - 20.0,
                16.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                1,
            );
        }
        if let Some((label, act)) = action {
            button(
                d2d,
                hits,
                Rect::new(body.cx() - 62.0, cy + 36.0, 124.0, 30.0),
                label,
                Btn::Tinted(DISCORD_BLURPLE),
                act,
            );
        }
        return;
    }

    // Your own Discord mic / speaker sliders.
    let vc = Rect::new(body.x, body.y, body.w, 40.0);
    card(d2d, vc);
    let colw = (vc.w - 14.0 * 3.0) * 0.5;
    for (k, (label, ratio, kind, txt)) in [
        (
            "Mic",
            dc.input_vol / 100.0,
            SLIDER_DC_IN,
            format!("{}%", dc.input_vol.round() as i32),
        ),
        (
            "Speakers",
            dc.output_vol / 200.0,
            SLIDER_DC_OUT,
            format!("{}%", dc.output_vol.round() as i32),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let cx = vc.x + 14.0 + k as f32 * (colw + 14.0);
        d2d.draw_text(
            label,
            cx,
            vc.y,
            64.0,
            vc.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            0,
        );
        let sl = Rect::new(cx + 66.0, vc.cy() - 5.0, colw - 66.0 - 46.0, 10.0);
        slider_thin(
            d2d,
            hits,
            sl,
            ratio,
            if k == 0 { SKY } else { DISCORD_BLURPLE },
            kind,
            0,
        );
        d2d.draw_text(
            &txt,
            cx + colw - 42.0,
            vc.y,
            42.0,
            vc.h,
            TEXT_SECONDARY,
            &d2d.font_small,
            2,
        );
    }

    // Everyone in the call, each with their own volume.
    let pr = Rect::new(
        body.x,
        vc.y + vc.h + 8.0,
        body.w,
        (body.h - vc.h - 8.0).max(60.0),
    );
    card(d2d, pr);
    if !live {
        d2d.draw_text(
            "Join a voice channel and everyone in it shows up here",
            pr.x,
            pr.cy() - 10.0,
            pr.w,
            20.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        return;
    }
    d2d.draw_text(
        "In the call",
        pr.x + 14.0,
        pr.y + 6.0,
        150.0,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        0,
    );
    d2d.draw_text(
        "Sliders change how loud someone is for you only",
        pr.x + 14.0,
        pr.y + 6.0,
        pr.w - 28.0,
        18.0,
        TEXT_MUTED,
        &d2d.font_tiny,
        2,
    );
    // Grid of tiles: avatar + name on top, that person's volume underneath.
    let list = Rect::new(pr.x + 10.0, pr.y + 26.0, pr.w - 20.0, pr.h - 32.0);
    let (cols, gap, tile_h) = (
        if dc.users.len() <= 4 { 2usize } else { 3usize },
        8.0_f32,
        66.0_f32,
    );
    let tile_w = (list.w - gap * (cols as f32 - 1.0)) / cols as f32;
    let total_rows = dc.users.len().div_ceil(cols);
    let vis_rows = (((list.h + gap) / (tile_h + gap)).floor() as usize).max(1);
    hits.scroll_area = Some(list);
    hits.scroll_max = total_rows.saturating_sub(vis_rows);
    let first_row = data.scroll.min(hits.scroll_max);
    for (i, u) in dc.users.iter().enumerate() {
        let (row, col) = (i / cols, i % cols);
        if row < first_row || row >= first_row + vis_rows {
            continue;
        }
        let t = Rect::new(
            list.x + col as f32 * (tile_w + gap),
            list.y + (row - first_row) as f32 * (tile_h + gap),
            tile_w,
            tile_h,
        );
        let mono = name_color(&u.name);
        card_tinted(
            d2d,
            t,
            if u.speaking { EMERALD } else { mono },
            if u.speaking { 0.16 } else { 0.10 },
        );
        if u.speaking {
            d2d.draw_round_rect(
                t.x + 0.5,
                t.y + 0.5,
                t.w - 1.0,
                t.h - 1.0,
                12.0,
                with_alpha(EMERALD, 0.55),
                1.2,
            );
        }
        let av = Rect::new(t.x + 10.0, t.y + 8.0, 32.0, 32.0);
        d2d.fill_circle(
            av.cx(),
            av.cy(),
            16.0,
            with_alpha(
                mono,
                if !u.is_me && hits.hovered(av) {
                    0.45
                } else {
                    0.26
                },
            ),
        );
        let pic = avatar_bitmap(d2d, u);
        if let Some(b) = &pic {
            d2d.draw_bitmap_rounded(
                b,
                av.x,
                av.y,
                av.w,
                av.h,
                16.0,
                if u.muted && !u.is_me { 0.35 } else { 1.0 },
            );
        }
        // Discord-style speaking ring: a green circle around the avatar while they talk.
        if u.speaking {
            d2d.fill_glow(av.cx(), av.cy(), 24.0, 24.0, with_alpha(EMERALD, 0.30));
            d2d.draw_circle(av.cx(), av.cy(), 18.5, EMERALD, 2.4);
        }
        if u.muted && !u.is_me {
            draw_icon_speaker(d2d, av.cx(), av.cy(), 6.0, ROSE, true);
        } else if pic.is_none() {
            let initial: String = u
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            d2d.draw_text(
                &initial,
                av.x,
                av.y,
                av.w,
                av.h,
                mono,
                &d2d.font_semibold,
                1,
            );
        }
        if !u.is_me {
            hits.push(av, UiAction::DiscordMuteUser(i as u32));
        }
        // Their own mic / headset state, top-right of the tile.
        let icon_w = if u.self_deaf || u.self_mute {
            20.0
        } else {
            0.0
        };
        if u.self_deaf {
            draw_icon_headphones(d2d, t.x + t.w - 16.0, av.cy(), 6.0, ROSE, true);
        } else if u.self_mute {
            draw_icon_mic(d2d, t.x + t.w - 16.0, av.cy(), 6.0, ROSE, true);
        }
        let shown = if u.is_me {
            format!("{} (you)", u.name)
        } else {
            u.name.clone()
        };
        let shown = fit_text(d2d, &shown, &d2d.font_small, t.w - 60.0 - icon_w);
        d2d.draw_text(
            &shown,
            t.x + 50.0,
            av.y,
            t.w - 54.0 - icon_w,
            av.h,
            if u.muted { TEXT_MUTED } else { TEXT_PRIMARY },
            &d2d.font_small,
            0,
        );
        if u.is_me {
            d2d.draw_text(
                if u.speaking {
                    "Speaking"
                } else {
                    "Use Mic / Speakers above"
                },
                t.x + 12.0,
                t.y + 44.0,
                t.w - 24.0,
                16.0,
                if u.speaking { EMERALD } else { TEXT_MUTED },
                &d2d.font_tiny,
                0,
            );
            continue;
        }
        let sl = Rect::new(t.x + 12.0, t.y + 50.0, t.w - 24.0 - 38.0, 10.0);
        slider_thin(
            d2d,
            hits,
            sl,
            u.volume / 200.0,
            if u.muted { TEXT_MUTED } else { mono },
            SLIDER_DC_USER,
            i as u32,
        );
        // Tick at 100 %: Discord's normal level.
        d2d.fill_rect(
            sl.x + sl.w * 0.5 - 0.5,
            sl.cy() - 4.0,
            1.0,
            8.0,
            rgba(255, 255, 255, 0.28),
        );
        let txt = if u.muted {
            "Muted".to_string()
        } else {
            format!("{}%", u.volume.round() as i32)
        };
        d2d.draw_text(
            &txt,
            t.x + t.w - 46.0,
            t.y + 44.0,
            38.0,
            22.0,
            TEXT_SECONDARY,
            &d2d.font_tiny,
            2,
        );
    }
}

thread_local! {
    pub(super) static AVATAR_BMPS: std::cell::RefCell<std::collections::HashMap<String, (u32, ID2D1Bitmap)>> = Default::default();
}

/// Device bitmap of a voice user's avatar (None while it is still downloading).
pub(super) fn avatar_bitmap(d2d: &D2dRenderer, u: &crate::modules::discord::VoiceUser) -> Option<ID2D1Bitmap> {
    let key = crate::modules::discord::avatar_key(u);
    let gen = d2d.generation.get();
    if let Some(b) = AVATAR_BMPS.with(|m| {
        m.borrow()
            .get(&key)
            .filter(|(g, _)| *g == gen)
            .map(|(_, b)| b.clone())
    }) {
        return Some(b);
    }
    let img = crate::modules::discord::avatar_for(u)?;
    let bmp = d2d.create_bitmap(img.w, img.h, &img.bgra)?;
    AVATAR_BMPS.with(|m| m.borrow_mut().insert(key, (gen, bmp.clone())));
    Some(bmp)
}
