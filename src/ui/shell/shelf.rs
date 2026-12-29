//! Shelf tab: files and clipboard history.

use super::*;

/// What can be done with one file, in place of the list.
fn draw_file_menu(d2d: &D2dRenderer, data: &ShellData<'_>, card: Rect, i: usize, phone: bool, hits: &mut UiHitMap) {
    let it = &data.shelf[i];
    let back = Rect::new(card.x + 8.0, card.y + 6.0, 26.0, 26.0);
    let col = if hits.hovered(back) { TEXT_PRIMARY } else { TEXT_SECONDARY };
    d2d.draw_line(back.cx() + 2.5, back.cy() - 5.0, back.cx() - 2.5, back.cy(), col, 1.8);
    d2d.draw_line(back.cx() - 2.5, back.cy(), back.cx() + 2.5, back.cy() + 5.0, col, 1.8);
    hits.push(back, UiAction::ShelfBack);
    let name = fit_text(d2d, &it.name, &d2d.font_semibold, card.w - 54.0);
    d2d.draw_as_is(&name, card.x + 38.0, card.y + 8.0, card.w - 50.0, 22.0, TEXT_PRIMARY, &d2d.font_semibold, 0);
    let (gap, h) = (6.0, 30.0);
    let w = (card.w - 24.0 - gap) * 0.5;
    let mut end = card.y + 40.0;
    for (n, (label, act)) in crate::modules::file_actions::offered(&it.path, it.size_label == "Folder").into_iter().enumerate() {
        let r = Rect::new(card.x + 12.0 + (n % 2) as f32 * (w + gap), card.y + 40.0 + (n / 2) as f32 * (h + gap), w, h);
        button(d2d, hits, r, label, Btn::Secondary, UiAction::ShelfDo(act));
        end = r.y + r.h;
    }
    if phone && it.size_label != "Folder" {
        let r = Rect::new(card.x + 12.0, end + gap, card.w - 24.0, h);
        button(d2d, hits, r, "Send to phone", Btn::Tinted(SKY), UiAction::PhoneStart);
        end = r.y + r.h;
    }
    let note = if data.live.shelf_busy { "Working…" } else { data.live.shelf_note };
    d2d.draw_text(note, card.x + 12.0, end + 6.0, card.w - 24.0, 18.0, TEXT_MUTED, &d2d.font_tiny, 1);
}

/// The code to scan, how long it lasts, and a way to end it.
fn draw_phone(d2d: &D2dRenderer, v: &crate::modules::phone::View, card: Rect, hits: &mut UiHitMap) {
    let secs = v.left.as_secs();
    d2d.draw_text("Scan with your phone", card.x + 14.0, card.y + 8.0, card.w - 90.0, 20.0, TEXT_PRIMARY, &d2d.font_bold, 0);
    button(d2d, hits, Rect::new(card.x + card.w - 66.0, card.y + 8.0, 54.0, 22.0), "Stop", Btn::Secondary, UiAction::PhoneStop);
    let side = (card.h - 38.0 - 44.0).min(card.w - 28.0);
    let (x, y) = (card.cx() - side * 0.5, card.y + 38.0);
    // A picture, so that the light theme does not turn dark and light around.
    if let Some(b) = small_picture(d2d, &v.url, || crate::modules::qr::picture(&v.url).map(std::sync::Arc::new)) {
        d2d.draw_bitmap_rounded(&b, x, y, side, side, 10.0, 1.0);
    }
    let what = match (v.opened, v.sent) {
        (_, n) if n > 0 => format!("{} {n} / {}", crate::i18n::tr("Sent"), v.files),
        (true, _) => crate::i18n::tr("Open on your phone").to_string(),
        _ => crate::i18n::tr("Same Wi-Fi only. The first phone to open it gets it").to_string(),
    };
    d2d.draw_as_is(&what, card.x + 10.0, y + side + 5.0, card.w - 20.0, 16.0, if v.opened { EMERALD } else { TEXT_SECONDARY }, &d2d.font_tiny, 1);
    let left = format!("{} {}:{:02}", crate::i18n::tr("Ends in"), secs / 60, secs % 60);
    d2d.draw_as_is(&left, card.x + 10.0, y + side + 20.0, card.w - 20.0, 16.0, TEXT_MUTED, &d2d.font_tiny, 1);
}

pub(super) fn draw_shelf_tab(d2d: &D2dRenderer, cfg: &AppConfig, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let gap = 10.0;
    let left = Rect::new(b.x, b.y, (b.w - gap) * 0.5, b.h);
    let right = Rect::new(left.x + left.w + gap, b.y, left.w, b.h);

    card(d2d, left);
    let menu = data.live.shelf_menu.as_ref().and_then(|p| data.shelf.iter().position(|i| i.path == *p));
    let phone = cfg.on(Flag::SendToPhone);
    if let (Some(v), false) = (&data.live.phone, data.drag_active) {
        draw_phone(d2d, v, left, hits);
    } else if let (Some(i), false) = (menu, data.drag_active) {
        draw_file_menu(d2d, data, left, i, phone, hits);
    } else {
        draw_files(d2d, data, left, phone, hits);
    }
    draw_clips(d2d, data, right, hits);
}

fn draw_files(d2d: &D2dRenderer, data: &ShellData<'_>, left: Rect, phone: bool, hits: &mut UiHitMap) {
    d2d.draw_text(
        "Files",
        left.x + 14.0,
        left.y + 8.0,
        100.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    if !data.shelf.is_empty() {
        button(
            d2d,
            hits,
            Rect::new(left.x + left.w - 66.0, left.y + 8.0, 54.0, 22.0),
            "Clear",
            Btn::Secondary,
            UiAction::ClearShelf,
        );
        if phone {
            let x = left.x + left.w - if data.shelf.len() > 1 { 214.0 } else { 140.0 };
            button(d2d, hits, Rect::new(x, left.y + 8.0, 68.0, 22.0), "To phone", Btn::Secondary, UiAction::PhoneStart);
        }
        if data.shelf.len() > 1 {
            let label = if data.live.shelf_busy { "Working…" } else { "Zip all" };
            button(d2d, hits, Rect::new(left.x + left.w - 140.0, left.y + 8.0, 68.0, 22.0), label, Btn::Secondary, UiAction::ShelfZipAll);
        }
    }
    let note = if data.shelf.is_empty() { "" } else { data.live.shelf_note };
    let note_h = if note.contains('\n') { 32.0 } else if note.is_empty() { 0.0 } else { 18.0 };
    d2d.draw_text(note, left.x + 12.0, left.y + left.h - note_h - 6.0, left.w - 24.0, note_h, TEXT_SECONDARY, &d2d.font_tiny, 1);
    let lr = Rect::new(left.x + 8.0, left.y + 38.0, left.w - 16.0, left.h - 46.0 - note_h);
    if data.shelf.is_empty() || data.drag_active {
        // Drop zone (lit up while files are being dragged over the island)
        let dz = Rect::new(lr.x + 4.0, lr.y, lr.w - 8.0, lr.h - 4.0);
        let (fill, edge, icon, line1) = if data.drag_active {
            let pulse = 0.5 + 0.5 * (data.anim_t * 4.0).sin();
            (
                with_alpha(SKY, 0.10 + 0.05 * pulse),
                with_alpha(SKY, 0.75),
                SKY,
                "Release to add",
            )
        } else {
            (
                rgba(255, 255, 255, 0.03),
                rgba(255, 255, 255, 0.14),
                TEXT_MUTED,
                "Drop files on the island",
            )
        };
        d2d.fill_round_rect(dz.x, dz.y, dz.w, dz.h, 14.0, fill);
        d2d.draw_round_rect(dz.x, dz.y, dz.w, dz.h, 14.0, edge, 1.4);
        draw_icon_shelf_folder(d2d, dz.cx(), dz.cy() - 16.0, 11.0, icon);
        d2d.draw_text(
            line1,
            dz.x,
            dz.cy() + 2.0,
            dz.w,
            18.0,
            TEXT_SECONDARY,
            &d2d.font_small,
            1,
        );
        d2d.draw_text(
            "Kept as links · drag out to share",
            dz.x,
            dz.cy() + 20.0,
            dz.w,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
    } else {
        let row_h = 32.0;
        let rows = (lr.h / row_h).floor().max(1.0) as usize;
        hits.scroll_area2 = Some(lr);
        hits.scroll_max2 = data.shelf.len().saturating_sub(rows);
        let start = data.scroll2.min(hits.scroll_max2);
        for (row, it) in data.shelf.iter().skip(start).take(rows).enumerate() {
            let i = start + row;
            let r = Rect::new(lr.x, lr.y + row as f32 * row_h, lr.w, row_h - 4.0);
            let hov = hits.hovered(r);
            if hov {
                d2d.fill_round_rect(r.x, r.y, r.w, r.h, 10.0, CARD_BG_HOVER);
            }
            let ext = it
                .name
                .rsplit('.')
                .next()
                .filter(|e| e.len() <= 4 && *e != it.name)
                .unwrap_or("")
                .to_ascii_uppercase();
            let info = crate::modules::thumbs::info(&it.path);
            let badge_col = if info.missing { TEXT_MUTED } else { name_color(&ext) };
            let thumb = info.thumb.as_ref().and_then(|t| small_picture(d2d, &it.path, || Some(t.clone())));
            d2d.fill_round_rect(
                r.x + 6.0,
                r.y + 4.0,
                30.0,
                r.h - 8.0,
                6.0,
                with_alpha(badge_col, 0.2),
            );
            if let Some(b) = &thumb {
                d2d.draw_bitmap_rounded(b, r.x + 6.0, r.y + 4.0, 30.0, r.h - 8.0, 6.0, 1.0);
            } else if ext.is_empty() {
                draw_icon_shelf_folder(d2d, r.x + 21.0, r.cy(), 5.5, badge_col);
            } else {
                d2d.draw_text(
                    &ext,
                    r.x + 6.0,
                    r.y + 4.0,
                    30.0,
                    r.h - 8.0,
                    badge_col,
                    &d2d.font_tiny,
                    1,
                );
            }
            d2d.draw_text(
                &it.name,
                r.x + 44.0,
                r.y,
                r.w - 44.0 - if hov { 82.0 } else { 60.0 },
                r.h,
                if info.missing { TEXT_MUTED } else { TEXT_PRIMARY },
                &d2d.font_small,
                0,
            );
            if hov {
                if !info.missing {
                    let more = Rect::new(r.x + r.w - 78.0, r.y + 2.0, 24.0, r.h - 4.0);
                    let col = if hits.hovered(more) { TEXT_PRIMARY } else { TEXT_MUTED };
                    for k in -1..=1 {
                        d2d.fill_circle(more.cx() + k as f32 * 5.0, more.cy(), 1.6, col);
                    }
                }
                let reveal = Rect::new(r.x + r.w - 52.0, r.y + 2.0, 24.0, r.h - 4.0);
                draw_icon_shelf_folder(
                    d2d,
                    reveal.cx(),
                    reveal.cy(),
                    5.0,
                    if hits.hovered(reveal) {
                        TEXT_PRIMARY
                    } else {
                        TEXT_MUTED
                    },
                );
                let rm = Rect::new(r.x + r.w - 26.0, r.y + 2.0, 24.0, r.h - 4.0);
                draw_icon_x(
                    d2d,
                    rm.cx(),
                    rm.cy(),
                    3.5,
                    if hits.hovered(rm) { ROSE } else { TEXT_MUTED },
                );
                hits.push(r, UiAction::OpenShelfItem(i));
                if !info.missing {
                    hits.push(Rect::new(r.x + r.w - 78.0, r.y + 2.0, 24.0, r.h - 4.0), UiAction::ShelfMenu(i));
                }
                hits.push(reveal, UiAction::RevealShelfItem(i));
                hits.push(rm, UiAction::RemoveShelfItem(i));
            } else {
                d2d.draw_text(
                    if info.missing { "Missing" } else { &it.size_label },
                    r.x + r.w - 64.0,
                    r.y,
                    56.0,
                    r.h,
                    TEXT_MUTED,
                    &d2d.font_tiny,
                    2,
                );
                hits.push(r, UiAction::OpenShelfItem(i));
            }
        }
        let below = data.shelf.len().saturating_sub(start + rows);
        if below > 0 {
            d2d.draw_text(
                &format!("+{below} more — scroll"),
                lr.x,
                lr.y + lr.h - 12.0,
                lr.w,
                12.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                1,
            );
        }
    }

}

fn draw_clips(d2d: &D2dRenderer, data: &ShellData<'_>, right: Rect, hits: &mut UiHitMap) {
    card(d2d, right);
    d2d.draw_text(
        "Clipboard",
        right.x + 14.0,
        right.y + 8.0,
        74.0,
        20.0,
        TEXT_PRIMARY,
        &d2d.font_bold,
        0,
    );
    if !data.clips.is_empty() {
        button(
            d2d,
            hits,
            Rect::new(right.x + right.w - 66.0, right.y + 8.0, 54.0, 22.0),
            "Clear",
            Btn::Secondary,
            UiAction::ClearClips,
        );
        let find = Rect::new(right.x + 90.0, right.y + 6.0, right.w - 90.0 - 74.0, 26.0);
        text_input(d2d, hits, find, data.clip_find, "Search", data.focused_input == Some(3), 3, 14.0);
    }
    let cr = Rect::new(
        right.x + 8.0,
        right.y + 38.0,
        right.w - 16.0,
        right.h - 46.0,
    );
    if data.clips.is_empty() {
        d2d.draw_text(
            "Copied text and pictures appear here",
            cr.x,
            cr.y + 30.0,
            cr.w,
            18.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        d2d.draw_text(
            "Click pastes one, Shift+click only copies it",
            cr.x,
            cr.y + 48.0,
            cr.w,
            16.0,
            TEXT_MUTED,
            &d2d.font_tiny,
            1,
        );
        return;
    }
    let row_h = 32.0;
    let rows = (cr.h / row_h).floor().max(1.0) as usize;
    hits.scroll_area = Some(cr);
    let found: Vec<_> = data.clips.iter().enumerate().filter(|(_, c)| c.matches(data.clip_find)).collect();
    if found.is_empty() {
        d2d.draw_text("Nothing copied matches", cr.x, cr.y + 30.0, cr.w, 18.0, TEXT_MUTED, &d2d.font_small, 1);
        return;
    }
    hits.scroll_max = found.len().saturating_sub(rows);
    let start = data.scroll.min(hits.scroll_max);
    for (row, (i, c)) in found.into_iter().skip(start).take(rows).enumerate() {
        let r = Rect::new(cr.x, cr.y + row as f32 * row_h, cr.w, row_h - 4.0);
        let hov = hits.hovered(r);
        d2d.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            10.0,
            if hov {
                CARD_BG_HOVER
            } else {
                rgba(255, 255, 255, 0.03)
            },
        );
        let mut tx = r.x + 10.0;
        if let Some(b) = c.image.as_ref().and_then(|p| small_picture(d2d, &p.path, || Some(p.thumb.clone()))) {
            d2d.draw_bitmap_rounded(&b, r.x + 6.0, r.y + 4.0, 30.0, r.h - 8.0, 6.0, 1.0);
            tx = r.x + 44.0;
        }
        d2d.draw_text(
            &c.preview,
            tx,
            r.y,
            r.x + r.w - 52.0 - tx,
            r.h,
            TEXT_PRIMARY,
            &d2d.font_small,
            0,
        );
        hits.push(r, UiAction::CopyClip(i));
        if hov {
            let rm = Rect::new(r.x + r.w - 26.0, r.y + 2.0, 24.0, r.h - 4.0);
            draw_icon_x(
                d2d,
                rm.cx(),
                rm.cy(),
                3.5,
                if hits.hovered(rm) { ROSE } else { TEXT_MUTED },
            );
            hits.push(rm, UiAction::RemoveClip(i));
        }
        if hov || c.pinned {
            let pin = Rect::new(r.x + r.w - 50.0, r.y + 2.0, 24.0, r.h - 4.0);
            let col = if c.pinned { SKY } else if hits.hovered(pin) { TEXT_PRIMARY } else { TEXT_MUTED };
            draw_icon_pin(d2d, pin.cx(), pin.cy(), 4.5, col, c.pinned);
            hits.push(pin, UiAction::PinClip(i));
        }
    }
}
