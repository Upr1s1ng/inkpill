//! Shelf tab: files and clipboard history.

use super::*;

pub(super) fn draw_shelf_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let gap = 10.0;
    let left = Rect::new(b.x, b.y, (b.w - gap) * 0.5, b.h);
    let right = Rect::new(left.x + left.w + gap, b.y, left.w, b.h);

    card(d2d, left);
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
    }
    let lr = Rect::new(left.x + 8.0, left.y + 38.0, left.w - 16.0, left.h - 46.0);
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
                r.w - 44.0 - 60.0,
                r.h,
                if info.missing { TEXT_MUTED } else { TEXT_PRIMARY },
                &d2d.font_small,
                0,
            );
            if hov {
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

    card(d2d, right);
    d2d.draw_text(
        "Clipboard",
        right.x + 14.0,
        right.y + 8.0,
        100.0,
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
            "Click an entry to copy it again",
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
    hits.scroll_max = data.clips.len().saturating_sub(rows);
    let start = data.scroll.min(hits.scroll_max);
    for (i, c) in data.clips.iter().enumerate().skip(start).take(rows) {
        let r = Rect::new(cr.x, cr.y + (i - start) as f32 * row_h, cr.w, row_h - 4.0);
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
