//! Music tab: player, lyrics drawer and Spotify playlists.

use super::*;
use crate::modules::spotify::SpView;

thread_local! {
    static COVER_BMPS: std::cell::RefCell<std::collections::HashMap<String, (u32, ID2D1Bitmap)>> = Default::default();
}

/// Lets go of the cached pictures while Direct2D is still loaded (a thread-local outlives it).
pub fn drop_pictures() {
    COVER_BMPS.with(|m| m.borrow_mut().clear());
    AVATAR_BMPS.with(|m| m.borrow_mut().clear());
}

/// Drawable copy of a small picture, kept until the renderer changes.
pub(super) fn small_picture(
    d2d: &D2dRenderer,
    key: &str,
    load: impl FnOnce() -> Option<std::sync::Arc<crate::modules::spotify::CoverImg>>,
) -> Option<ID2D1Bitmap> {
    let gen = d2d.generation.get();
    if let Some(b) = COVER_BMPS.with(|m| {
        m.borrow()
            .get(key)
            .filter(|(g, _)| *g == gen)
            .map(|(_, b)| b.clone())
    }) {
        return Some(b);
    }
    let img = load()?;
    let bmp = d2d.create_bitmap(img.w, img.h, &img.bgra)?;
    COVER_BMPS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= 96 {
            m.clear();
        }
        m.insert(key.to_string(), (gen, bmp.clone()));
    });
    Some(bmp)
}

fn reconnect_button(d2d: &D2dRenderer, lr: Rect, accent: D2D1_COLOR_F, hits: &mut UiHitMap) {
    let r = Rect::new(lr.cx() - 50.0, lr.y + 56.0, 100.0, 26.0);
    d2d.fill_round_rect(r.x, r.y, r.w, r.h, 13.0, with_alpha(accent, if hits.hovered(r) { 0.34 } else { 0.2 }));
    d2d.draw_text("Reconnect", r.x, r.y, r.w, r.h, accent, &d2d.font_bold, 1);
    hits.push(r, UiAction::SpotifyConnect);
}

/// Up next, recently played (click to play) and devices (click to play there).
fn draw_spotify_rows(d2d: &D2dRenderer, data: &ShellData<'_>, lr: Rect, accent: D2D1_COLOR_F, hits: &mut UiHitMap) {
    let sp = data.spotify;
    // (left text, right text, highlighted, click)
    type Row = (String, String, bool, Option<UiAction>);
    let tracks = |v: &[crate::modules::spotify::QueueItem], act: Option<fn(usize) -> UiAction>| -> Vec<Row> {
        v.iter().enumerate().map(|(i, q)| (q.title.clone(), q.artist.clone(), false, act.filter(|_| !q.uri.is_empty()).map(|a| a(i)))).collect()
    };
    let (rows, loaded, empty) = match sp.view {
        SpView::Queue => (tracks(&sp.queue, None), sp.queue_loaded, "Nothing queued"),
        SpView::Recent => (tracks(&sp.recent, Some(UiAction::SpTrack)), sp.recent_loaded, "Nothing played recently"),
        _ => {
            let v = sp.devices.iter().enumerate().map(|(i, d)| (d.name.clone(), if d.active { "Playing here".into() } else { d.kind.clone() }, d.active, Some(UiAction::SpDevice(i))));
            (v.collect(), sp.devices_loaded, "Open Spotify on a device to see it here")
        }
    };
    if sp.view == SpView::Recent && sp.recent_denied {
        d2d.draw_text("Spotify needs one more permission for this list", lr.x, lr.y + 22.0, lr.w, 24.0, TEXT_MUTED, &d2d.font_small, 1);
        reconnect_button(d2d, lr, accent, hits);
        return;
    }
    if rows.is_empty() {
        d2d.draw_text(if loaded { empty } else { "Loading…" }, lr.x, lr.y, lr.w, lr.h, TEXT_MUTED, &d2d.font_small, 1);
        return;
    }
    let rh = 26.0;
    let vis = ((lr.h - 6.0) / rh).floor().max(1.0) as usize;
    hits.scroll_area = Some(lr);
    hits.scroll_max = rows.len().saturating_sub(vis);
    let first = data.scroll.min(hits.scroll_max);
    for (n, (left, right, on, act)) in rows.iter().enumerate().skip(first).take(vis) {
        let r = Rect::new(lr.x + 6.0, lr.y + 3.0 + (n - first) as f32 * rh, lr.w - 12.0, rh);
        if act.is_some() && hits.hovered(r) {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 9.0, rgba(255, 255, 255, 0.08));
        }
        d2d.draw_text(&format!("{}", n + 1), r.x + 2.0, r.y, 18.0, rh, TEXT_MUTED, &d2d.font_small, 1);
        let tw = (lr.w - 40.0) * 0.6;
        let t = fit_text(d2d, left, &d2d.font_small, tw);
        d2d.draw_text(&t, r.x + 24.0, r.y, tw, rh, if *on { accent } else { TEXT_PRIMARY }, &d2d.font_small, 0);
        let aw = lr.w - 40.0 - tw - 8.0;
        let a = fit_text(d2d, right, &d2d.font_small, aw);
        d2d.draw_text(&a, r.x + 24.0 + tw + 8.0, r.y, aw, rh, TEXT_MUTED, &d2d.font_small, 0);
        if let Some(a) = act {
            hits.push(r, *a);
        }
    }
}

/// Spotify playlists: pinned ones first; click a row to play it, the pin keeps it on top.
pub(super) fn draw_playlist_drawer(
    d2d: &D2dRenderer,
    data: &ShellData<'_>,
    lr: Rect,
    accent: D2D1_COLOR_F,
    hits: &mut UiHitMap,
) {
    card(d2d, lr);
    let sp = data.spotify;
    for (k, (label, view)) in
        [("Playlists", SpView::Playlists), ("Up next", SpView::Queue), ("Recent", SpView::Recent), ("Devices", SpView::Devices)]
            .into_iter()
            .enumerate()
    {
        let r = Rect::new(lr.x + 10.0 + k as f32 * 86.0, lr.y + 6.0, 80.0, 20.0);
        let on = sp.view == view;
        if on {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, with_alpha(accent, 0.22));
        } else if hits.hovered(r) {
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, rgba(255, 255, 255, 0.08));
        }
        d2d.draw_text(label, r.x, r.y, r.w, r.h, if on { accent } else { TEXT_SECONDARY }, &d2d.font_small, 1);
        hits.push(r, UiAction::SpView(view));
    }
    let lr = Rect::new(lr.x, lr.y + 30.0, lr.w, lr.h - 30.0);
    if sp.view != SpView::Playlists {
        draw_spotify_rows(d2d, data, lr, accent, hits);
        return;
    }
    let rows = crate::modules::spotify::playlist_rows(sp);
    if rows.is_empty() {
        let (msg, reconnect) = if sp.scope_missing {
            ("Spotify needs new permissions to list your playlists", true)
        } else if sp.playlists_loaded {
            ("No playlists found", false)
        } else {
            ("Loading playlists…", false)
        };
        d2d.draw_text(
            msg,
            lr.x,
            lr.y + if reconnect { 22.0 } else { 0.0 },
            lr.w,
            if reconnect { 24.0 } else { lr.h },
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        if reconnect {
            reconnect_button(d2d, lr, accent, hits);
        }
        return;
    }
    // Grid of covers with the name underneath; scrolls by whole rows.
    let (cols, vis_rows) = (4usize, 2usize);
    let (pad, gap) = (10.0, 6.0);
    let tile_w = (lr.w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let tile_h = (lr.h - pad * 2.0 - gap) / vis_rows as f32;
    let total_rows = rows.len().div_ceil(cols);
    let max = total_rows.saturating_sub(vis_rows);
    let first = data.scroll.min(max);
    hits.scroll_area = Some(lr);
    hits.scroll_max = max;
    for (n, (p, pinned)) in rows.iter().enumerate() {
        let (row, col) = (n / cols, n % cols);
        if row < first || row >= first + vis_rows {
            continue;
        }
        let t = Rect::new(
            lr.x + pad + col as f32 * (tile_w + gap),
            lr.y + pad + (row - first) as f32 * (tile_h + gap),
            tile_w,
            tile_h,
        );
        let hov = hits.hovered(t);
        if hov {
            d2d.fill_round_rect(t.x, t.y, t.w, t.h, 12.0, rgba(255, 255, 255, 0.08));
        }
        let cs = (t.h - 24.0).min(t.w - 12.0);
        let cov = Rect::new(t.cx() - cs / 2.0, t.y + 5.0, cs, cs);
        d2d.fill_round_rect(
            cov.x,
            cov.y,
            cov.w,
            cov.h,
            9.0,
            with_alpha(if *pinned { accent } else { TEXT_MUTED }, 0.22),
        );
        match small_picture(d2d, &p.image, || crate::modules::spotify::cover_for(p)) {
            Some(b) => d2d.draw_bitmap_rounded(&b, cov.x, cov.y, cov.w, cov.h, 9.0, 1.0),
            None => draw_icon_music(
                d2d,
                cov.cx(),
                cov.cy(),
                cs * 0.2,
                with_alpha(TEXT_SECONDARY, 0.8),
            ),
        }
        let now = !sp.context_playlist.is_empty() && p.id == sp.context_playlist;
        if now {
            d2d.draw_round_rect(cov.x, cov.y, cov.w, cov.h, 9.0, accent, 2.0);
            // Playing badge: bottom-left of the cover, animated bars while audio runs.
            d2d.fill_circle(
                cov.x + 14.0,
                cov.y + cov.h - 14.0,
                10.5,
                rgba(0, 0, 0, 0.68),
            );
            draw_spectrum(
                d2d,
                cov.x + 9.0,
                cov.y + cov.h - 14.0,
                3,
                2.4,
                1.8,
                8.0,
                data.anim_t,
                data.media.is_playing,
                accent,
            );
        }
        let name = fit_text(d2d, &p.name, &d2d.font_small, t.w - 8.0);
        d2d.draw_text(
            &name,
            t.x + 4.0,
            cov.y + cov.h + 2.0,
            t.w - 8.0,
            18.0,
            if now {
                accent
            } else if hov {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            },
            &d2d.font_small,
            1,
        );
        hits.push(t, UiAction::SpPlay(n));
        // Pin badge in the cover's top-right corner (always shown when pinned, else on hover).
        let pin = Rect::new(cov.x + cov.w - 22.0, cov.y + 3.0, 19.0, 19.0);
        if *pinned || hov {
            d2d.fill_circle(pin.cx(), pin.cy(), 9.5, rgba(0, 0, 0, 0.62));
            draw_icon_pin(
                d2d,
                pin.cx(),
                pin.cy(),
                5.0,
                if *pinned {
                    accent
                } else if hits.hovered(pin) {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
                *pinned,
            );
        }
        hits.push_priority(pin, UiAction::SpPin(n));
        // "+" badge bottom-right of the cover: add the playing song to this playlist.
        if hov && !sp.track_id.is_empty() {
            let add = Rect::new(cov.x + cov.w - 22.0, cov.y + cov.h - 22.0, 19.0, 19.0);
            let ah = hits.hovered(add);
            d2d.fill_circle(add.cx(), add.cy(), 9.5, if ah { with_alpha(accent, 0.9) } else { rgba(0, 0, 0, 0.62) });
            let c = if ah { TEXT_PRIMARY } else { TEXT_SECONDARY };
            d2d.draw_line(add.cx() - 4.0, add.cy(), add.cx() + 4.0, add.cy(), c, 1.8);
            d2d.draw_line(add.cx(), add.cy() - 4.0, add.cx(), add.cy() + 4.0, c, 1.8);
            hits.push_priority(add, UiAction::SpAdd(n));
        }
    }
}

pub(super) fn draw_music_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let m = data.media;
    if !m.has_session {
        let art = Rect::new(b.cx() - 34.0, b.y + 18.0, 68.0, 68.0);
        draw_art(d2d, data, art, 20.0);
        d2d.draw_text(
            "Nothing playing",
            b.x,
            art.y + art.h + 12.0,
            b.w,
            24.0,
            TEXT_PRIMARY,
            &d2d.font_title,
            1,
        );
        d2d.draw_text(
            "Spotify, browsers, Media Player and most players show up here automatically",
            b.x,
            art.y + art.h + 38.0,
            b.w,
            18.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        return;
    }
    let accent = data.accent();
    // Cover + transport block: a fixed 136 DIP tall row; the lyrics drawer hangs below it.
    let art = Rect::new(b.x, b.y, 136.0, 136.0);
    // Fades out before the panel's rounded corner, which does not clip it.
    d2d.fill_glow(
        art.cx(),
        art.cy() + 10.0,
        118.0,
        98.0,
        with_alpha(accent, 0.38),
    );
    draw_art(d2d, data, art, 22.0);

    let rx = art.x + art.w + 20.0;
    let rw = b.x + b.w - rx;
    // Source chip (click to switch players)
    let mut src_label = if m.session_count > 1 {
        format!("{}  ·  {} players", m.source_name, m.session_count)
    } else {
        m.source_name.clone()
    };
    if let Some(n) = data
        .sp_ctl
        .then(|| crate::modules::spotify::playing_from(data.spotify))
        .flatten()
    {
        src_label = format!("{}  ·  from {}", src_label, n);
    }
    let chip_cap = if data.sp_ctl { rw - 130.0 } else { rw };
    let src_label = fit_text(d2d, &src_label, &d2d.font_tiny, chip_cap - 34.0);
    let chip_w = d2d.measure_text(&src_label, &d2d.font_tiny) + 34.0;
    let chip = Rect::new(rx, b.y, chip_w.min(chip_cap), 20.0);
    d2d.fill_round_rect(
        chip.x,
        chip.y,
        chip.w,
        chip.h,
        10.0,
        with_alpha(accent, if hits.hovered(chip) { 0.28 } else { 0.16 }),
    );
    d2d.fill_circle(chip.x + 11.0, chip.cy(), 3.0, accent);
    d2d.draw_text(
        &src_label,
        chip.x + 20.0,
        chip.y,
        chip.w - 24.0,
        chip.h,
        accent,
        &d2d.font_tiny,
        0,
    );
    if m.session_count > 1 {
        hits.push(chip, UiAction::MediaCycleSource);
    }

    draw_spectrum(
        d2d,
        rx + rw - 34.0,
        b.y + 10.0,
        6,
        3.0,
        2.6,
        14.0,
        data.anim_t,
        m.is_playing,
        accent,
    );
    if data.sp_ctl {
        let sp = data.spotify;
        let ry = b.y + 10.0;
        let x0 = rx + rw - 34.0 - 8.0 - 11.0;
        icon_button(
            d2d,
            hits,
            x0 - 54.0,
            ry,
            11.0,
            sp.shuffle,
            UiAction::SpShuffle,
            |d, x, y, c| draw_icon_shuffle(d, x, y, 6.0, if sp.shuffle { accent } else { c }),
        );
        icon_button(
            d2d,
            hits,
            x0 - 27.0,
            ry,
            11.0,
            sp.repeat > 0,
            UiAction::SpRepeat,
            |d, x, y, c| {
                draw_icon_repeat(
                    d,
                    x,
                    y,
                    6.0,
                    if sp.repeat > 0 { accent } else { c },
                    sp.repeat == 2,
                )
            },
        );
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
    let title = if m.title.is_empty() {
        "Unknown title"
    } else {
        &m.title
    };
    draw_swap_text(
        d2d,
        data,
        title,
        data.prev_title,
        rx,
        b.y + 24.0,
        rw,
        26.0,
        TEXT_PRIMARY,
        &d2d.font_title,
        0,
    );
    let join = |artist: &str, album: &str| match (artist.is_empty(), album.is_empty()) {
        (false, false) => format!("{artist}  —  {album}"),
        (false, true) => artist.to_string(),
        (true, false) => album.to_string(),
        _ => String::new(),
    };
    let sub = join(&m.artist, &m.album);
    draw_swap_text(
        d2d,
        data,
        &sub,
        data.prev_artist,
        rx,
        b.y + 50.0,
        rw,
        18.0,
        TEXT_SECONDARY,
        &d2d.font_small,
        0,
    );

    // Scrubber
    let pos = m.live_position_secs();
    let dur = m.duration_secs;
    let sy = b.y + 74.0;
    if dur > 0.0 {
        let ratio = data.seek_preview.unwrap_or((pos / dur) as f32);
        slider_thin(
            d2d,
            hits,
            Rect::new(rx, sy, rw, 10.0),
            ratio,
            accent,
            SLIDER_SEEK,
            0,
        );
        let shown = ratio as f64 * dur;
        d2d.draw_text(
            &fmt_duration(shown),
            rx,
            sy + 9.0,
            60.0,
            14.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
        d2d.draw_text(
            &format!("-{}", fmt_duration(dur - shown)),
            rx + rw - 60.0,
            sy + 9.0,
            60.0,
            14.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            2,
        );
    } else {
        d2d.draw_text(
            "Live",
            rx,
            sy - 3.0,
            60.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            0,
        );
    }

    // Transport
    let cy = b.y + 118.0;
    let mid = rx + rw * 0.5;
    // Podcasts and long mixes: jump within the episode instead of leaving it.
    let long = crate::modules::lyrics::is_long_form(m.duration_secs);
    let skip = |d: &D2dRenderer, t: &str, x: f32, y: f32, c: D2D1_COLOR_F| {
        d.draw_text(t, x - 15.0, y - 9.0, 30.0, 18.0, c, &d.font_tiny, 1);
    };
    icon_button(
        d2d,
        hits,
        mid - 50.0,
        cy,
        15.0,
        false,
        if long { UiAction::MediaSkip(-15) } else { UiAction::MediaPrev },
        |d, x, y, c| if long { skip(d, "−15", x, y, c) } else { draw_icon_prev(d, x, y, 6.0, c) },
    );
    let play = Rect::new(mid - 18.0, cy - 18.0, 36.0, 36.0);
    d2d.fill_circle(
        play.cx(),
        play.cy(),
        18.0,
        if hits.hovered(play) {
            rgba(255, 255, 255, 1.0)
        } else {
            PILL_WHITE
        },
    );
    if m.is_playing {
        draw_icon_pause(d2d, play.cx(), play.cy(), 7.0, ICON_ON_WHITE);
    } else {
        draw_icon_play(d2d, play.cx() + 1.5, play.cy(), 7.0, ICON_ON_WHITE);
    }
    hits.push(play, UiAction::MediaTogglePlay);
    icon_button(
        d2d,
        hits,
        mid + 50.0,
        cy,
        15.0,
        false,
        if long { UiAction::MediaSkip(30) } else { UiAction::MediaNext },
        |d, x, y, c| if long { skip(d, "+30", x, y, c) } else { draw_icon_next(d, x, y, 6.0, c) },
    );
    // The playing app's own volume (Spotify's slider), separate from the PC volume.
    match data.src_vol {
        Some((v, muted)) => {
            let shown = if muted { 0.0 } else { v };
            let ir = Rect::new(rx, cy - 13.0, 26.0, 26.0);
            let hov = hits.hovered(ir);
            glass(d2d, ir, 13.0, if hov { 2.0 } else { 1.1 });
            draw_icon_speaker(
                d2d,
                ir.cx(),
                ir.cy(),
                6.2,
                if muted {
                    ROSE
                } else if hov {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
                muted,
            );
            hits.push(ir, UiAction::ToggleSourceMute);
            slider_thin(
                d2d,
                hits,
                Rect::new(rx + 36.0, cy - 5.0, 74.0, 10.0),
                shown,
                accent,
                SLIDER_SRC,
                0,
            );
            d2d.draw_text(
                &format!("{}", (shown * 100.0).round() as i32),
                rx + 116.0,
                cy - 8.0,
                28.0,
                16.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                0,
            );
        }
        None => {
            let ir = Rect::new(rx, cy - 13.0, 26.0, 26.0);
            glass(d2d, ir, 13.0, 0.6);
            draw_icon_speaker(d2d, ir.cx(), ir.cy(), 6.2, TEXT_MUTED, false);
        }
    }
    if data.sp_ctl {
        icon_button(
            d2d,
            hits,
            rx + rw - 15.0 - 34.0,
            cy,
            15.0,
            data.show_lists,
            UiAction::SpLists,
            |d, x, y, c| draw_icon_playlist(d, x, y, 6.0, c),
        );
    }
    // Lyrics toggle: lyrics stay hidden until asked for.
    icon_button(
        d2d,
        hits,
        rx + rw - 15.0,
        cy,
        15.0,
        data.show_lyrics && !data.show_lists,
        UiAction::MediaToggleLyrics,
        |d, x, y, c| draw_icon_lyrics(d, x, y, 6.0, c),
    );

    if data.sp_ctl && data.show_lists {
        draw_playlist_drawer(
            d2d,
            data,
            Rect::new(b.x, art.y + art.h + 10.0, b.w, LISTS_DRAWER_H),
            accent,
            hits,
        );
        return;
    }
    if !data.show_lyrics {
        return;
    }

    // Lyrics drawer: three lines, the sung one centred and sliding up as the song moves on.
    let lr = Rect::new(b.x, art.y + art.h + 10.0, b.w, LYRICS_DRAWER_H);
    card(d2d, lr);
    const ROW: f32 = 31.0;
    // Timing nudge: if the words show up late/early, shift them in 0.1 s steps.
    {
        let lead = crate::modules::lyrics::lyric_lead();
        let y = lr.y + lr.h - 20.0;
        let minus = Rect::new(lr.x + lr.w - 118.0, y, 20.0, 16.0);
        let plus = Rect::new(lr.x + lr.w - 26.0, y, 20.0, 16.0);
        for (r, lbl, a) in [
            (minus, "−", UiAction::LyricSync(-100)),
            (plus, "+", UiAction::LyricSync(100)),
        ] {
            d2d.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                8.0,
                rgba(255, 255, 255, if hits.hovered(r) { 0.16 } else { 0.07 }),
            );
            d2d.draw_text(lbl, r.x, r.y, r.w, r.h, TEXT_SECONDARY, &d2d.font_tiny, 1);
            hits.push_priority(r, a);
        }
        d2d.draw_text(
            &format!("Sync {:+.1}s", lead),
            minus.x + 22.0,
            y,
            68.0,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
        for (dx, w, label, act) in [(8.0, 74.0, "Other version", UiAction::LyricNext), (86.0, 62.0, "Full screen", UiAction::LyricsBig)] {
            let r = Rect::new(lr.x + dx, y, w, 16.0);
            d2d.fill_round_rect(r.x, r.y, r.w, r.h, 8.0, rgba(255, 255, 255, if hits.hovered(r) { 0.16 } else { 0.07 }));
            d2d.draw_text(label, r.x, r.y, r.w, r.h, TEXT_SECONDARY, &d2d.font_tiny, 1);
            hits.push_priority(r, act);
        }
    }
    if !data.lyrics.synced.is_empty() {
        let lines = &data.lyrics.synced;
        let Some(active) = active_line_index(lines, pos) else {
            // Song intro: nothing is sung yet, so don't reveal the first line early.
            let beat = ((data.anim_t * 1.6).sin() * 0.5 + 0.5) * 0.4 + 0.35;
            d2d.draw_text(
                "♪",
                lr.x,
                lr.y,
                lr.w,
                lr.h,
                with_alpha(data.accent_text(0.55), beat),
                &d2d.font_title,
                1,
            );
            return;
        };
        // 0 right after the line changes, 1 once it has slid into place.
        let slide = ease_out(
            ((pos + crate::modules::lyrics::lyric_lead() - lines[active].time_secs) / 0.38) as f32,
        );
        let centre = active as f32 - (1.0 - slide);
        let lo = active.saturating_sub(2);
        d2d.push_clip(lr.x, lr.y + 4.0, lr.w, lr.h - 8.0);
        for i in lo..(active + 3).min(lines.len()) {
            let dist = (i as f32 - centre).abs();
            if dist > 1.6 {
                continue;
            }
            let ry = lr.y + (lr.h - ROW) * 0.5 + (i as f32 - centre) * ROW;
            let mut rr = Rect::new(lr.x + 16.0, ry, lr.w - 32.0, ROW);
            let focus = (1.0 - dist).clamp(0.0, 1.0);
            let fade = (1.6 - dist).clamp(0.0, 1.0).min(1.0);
            // The translation shares the sung line's row, underneath it.
            if let Some(t) = data.lyrics.translated.get(i).filter(|t| !t.is_empty() && focus > 0.0) {
                rr.y -= 6.0 * focus;
                let t = fit_text(d2d, t, &d2d.font_tiny, rr.w - 4.0);
                d2d.draw_text(&t, rr.x, ry + 17.0, rr.w, 14.0, with_alpha(TEXT_SECONDARY, focus), &d2d.font_tiny, 1);
            }
            let hov = hits.hovered(rr) && dist > 0.5;
            let lit_col = data.accent_text(0.55);
            let raw = if lines[i].text.is_empty() {
                "♪"
            } else {
                lines[i].text.as_str()
            };
            let row_font = if i == active && focus > 0.5 && !lines[i].text.is_empty() {
                d2d.lyric_font()
            } else if focus > 0.5 {
                &d2d.font_bold
            } else {
                &d2d.font_small
            };
            let fitted = fit_text(d2d, raw, row_font, rr.w - 4.0);
            let text = fitted.as_str();
            if i == active && focus > 0.5 && !lines[i].text.is_empty() {
                // Karaoke on the sung line.
                let span = lines
                    .get(i + 1)
                    .map(|l| l.time_secs - lines[i].time_secs)
                    .unwrap_or(5.0);
                let px = sung_px(
                    d2d,
                    &lines[i],
                    text,
                    d2d.lyric_font(),
                    pos + crate::modules::lyrics::lyric_lead() - lines[i].time_secs,
                    span,
                );
                d2d.draw_text(
                    text,
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    with_alpha(mix(TEXT_MUTED, lit_col, 0.35), fade),
                    d2d.lyric_font(),
                    1,
                );
                let tw0 = d2d.measure_text(text, d2d.lyric_font());
                let left = rr.x + (rr.w - tw0) * 0.5;
                d2d.push_clip(left - 2.0, rr.y, px + 2.0, rr.h);
                d2d.draw_text(
                    text,
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    with_alpha(lit_col, fade),
                    d2d.lyric_font(),
                    1,
                );
                d2d.pop_clip();
            } else {
                let col = mix(
                    if hov { TEXT_SECONDARY } else { TEXT_MUTED },
                    lit_col,
                    focus,
                );
                d2d.draw_text(
                    text,
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    with_alpha(col, col.a * fade),
                    if focus > 0.5 {
                        &d2d.font_bold
                    } else {
                        &d2d.font_small
                    },
                    1,
                );
            }
            hits.push(
                rr,
                UiAction::SeekLyric((lines[i].time_secs * 1000.0) as u32),
            );
        }
        d2d.pop_clip();
    } else if !data.lyrics.plain.is_empty() {
        let rows = 3usize;
        for (row, line) in data
            .lyrics
            .plain
            .iter()
            .skip(data.scroll)
            .take(rows)
            .enumerate()
        {
            d2d.draw_text(
                line,
                lr.x + 16.0,
                lr.y + 7.0 + row as f32 * ROW,
                lr.w - 32.0,
                ROW,
                TEXT_SECONDARY,
                &d2d.font_small,
                1,
            );
        }
        hits.scroll_area = Some(lr);
        hits.scroll_max = data.lyrics.plain.len().saturating_sub(rows);
    } else {
        let msg = if data.lyrics.loading {
            "Looking for lyrics…"
        } else {
            "No lyrics for this track"
        };
        d2d.draw_text(msg, lr.x, lr.y, lr.w, lr.h, TEXT_MUTED, &d2d.font_small, 1);
    }
}
