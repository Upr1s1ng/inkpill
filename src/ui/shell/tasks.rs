//! Tasks tab.

use super::*;

pub(super) fn draw_tasks_tab(d2d: &D2dRenderer, data: &ShellData<'_>, b: Rect, hits: &mut UiHitMap) {
    let filters = [
        TaskFilter::Today,
        TaskFilter::Upcoming,
        TaskFilter::Completed,
    ];
    let active = filters
        .iter()
        .position(|f| *f == data.task_filter)
        .unwrap_or(0);
    segmented(
        d2d,
        hits,
        Rect::new(b.x, b.y, 260.0, 28.0),
        &["All open", "Upcoming", "Done"],
        active,
        |i| UiAction::SetTaskFilter(filters[i]),
    );
    if data.task_filter == TaskFilter::Completed && !data.tasks.is_empty() {
        button(
            d2d,
            hits,
            Rect::new(b.x + b.w - 100.0, b.y, 100.0, 28.0),
            "Clear done",
            Btn::Tinted(ROSE),
            UiAction::ClearCompletedTasks,
        );
    } else {
        let total = data.open_tasks + data.done_tasks;
        let txt = if total == 0 {
            String::new()
        } else {
            format!("{} of {} done", data.done_tasks, total)
        };
        d2d.draw_text(
            &txt,
            b.x + b.w - 160.0,
            b.y,
            160.0,
            28.0,
            TEXT_MUTED,
            &d2d.font_small,
            2,
        );
    }

    let ir = Rect::new(b.x, b.y + 38.0, b.w - 40.0, 32.0);
    text_input(
        d2d,
        hits,
        ir,
        data.task_input,
        "Add a task — try “Call Alex 15:30” or “Stretch in 20m”",
        data.focused_input == Some(1),
        1,
        14.0,
    );
    let add = Rect::new(b.x + b.w - 32.0, ir.y, 32.0, 32.0);
    d2d.fill_circle(
        add.cx(),
        add.cy(),
        16.0,
        if hits.hovered(add) {
            rgba(255, 255, 255, 1.0)
        } else {
            PILL_WHITE
        },
    );
    draw_icon_plus(d2d, add.cx(), add.cy(), 5.5, ICON_ON_WHITE);
    hits.push(add, UiAction::AddTask);

    let list = Rect::new(b.x, ir.y + 42.0, b.w, b.y + b.h - (ir.y + 42.0));
    let row_h = 34.0;
    let rows = (list.h / row_h).floor().max(1.0) as usize;
    hits.scroll_area = Some(list);
    hits.scroll_max = data.tasks.len().saturating_sub(rows);
    if data.tasks.is_empty() {
        let msg = match data.task_filter {
            TaskFilter::Today => "All clear. Add something above.",
            TaskFilter::Upcoming => "Nothing has a time yet. Try “Call Alex 15:30”",
            TaskFilter::Completed => "Ticked tasks wait here until you clear them",
        };
        d2d.draw_text(
            msg,
            list.x,
            list.y + 20.0,
            list.w,
            22.0,
            TEXT_MUTED,
            &d2d.font_small,
            1,
        );
        return;
    }
    let start = data.scroll.min(hits.scroll_max);
    for (i, t) in data.tasks.iter().skip(start).take(rows).enumerate() {
        let row = Rect::new(list.x, list.y + i as f32 * row_h, list.w, row_h - 4.0);
        let hov = hits.hovered(row);
        d2d.fill_round_rect(
            row.x,
            row.y,
            row.w,
            row.h,
            12.0,
            if hov { CARD_BG_HOVER } else { CARD_BG },
        );
        let cbx = row.x + 18.0;
        let pop = data.task_pop.filter(|(id, _)| *id == t.id).map(|(_, p)| p);
        if let Some(p) = pop {
            // Expanding ring that fades out around the checkbox.
            let e = 1.0 - (1.0 - p) * (1.0 - p);
            let mut c = EMERALD;
            c.a = 0.7 * (1.0 - p);
            d2d.draw_circle(cbx, row.cy(), 8.0 + 10.0 * e, c, 1.6);
        }
        if t.done || pop.is_some() {
            // Overshoot scale: 0.6 -> 1.25 -> 1.
            let s = pop
                .map(|p| {
                    if p < 0.5 {
                        0.6 + 1.3 * p
                    } else {
                        1.25 - 0.5 * (p - 0.5)
                    }
                })
                .unwrap_or(1.0);
            d2d.fill_circle(cbx, row.cy(), 8.0 * s, EMERALD);
            draw_icon_check(d2d, cbx, row.cy(), 4.5 * s, ICON_ON_WHITE);
        } else {
            d2d.draw_circle(
                cbx,
                row.cy(),
                7.5,
                if hov { TEXT_SECONDARY } else { TEXT_MUTED },
                1.4,
            );
        }
        let label_w = row.w - 34.0 - 120.0;
        d2d.draw_text(
            &t.title,
            row.x + 34.0,
            row.y,
            label_w,
            row.h,
            if t.done { TEXT_MUTED } else { TEXT_PRIMARY },
            &d2d.font_small,
            0,
        );
        if t.done {
            let tw = d2d.measure_text(&t.title, &d2d.font_small).min(label_w);
            d2d.fill_rect(row.x + 34.0, row.cy(), tw, 1.0, TEXT_MUTED);
        }
        if !t.due_label.is_empty() {
            let overdue = !t.done && t.reminder_fired;
            d2d.draw_text(
                &t.due_text(),
                row.x + row.w - 120.0,
                row.y,
                80.0,
                row.h,
                if overdue { ROSE } else { SKY },
                &d2d.font_small,
                2,
            );
        }
        hits.push(
            Rect::new(row.x, row.y, row.w - 36.0, row.h),
            UiAction::ToggleTask(t.id),
        );
        let del = Rect::new(row.x + row.w - 32.0, row.y + 3.0, 24.0, row.h - 6.0);
        if hov {
            draw_icon_trash(
                d2d,
                del.cx(),
                del.cy(),
                5.5,
                if hits.hovered(del) { ROSE } else { TEXT_MUTED },
            );
        }
        hits.push(del, UiAction::DeleteTask(t.id));
    }
    if hits.scroll_max > 0 {
        let more = data.tasks.len() - start - rows.min(data.tasks.len() - start);
        if more > 0 {
            d2d.draw_text(
                &format!("+{more} more — scroll"),
                list.x,
                list.y + list.h - 12.0,
                list.w,
                12.0,
                TEXT_MUTED,
                &d2d.font_tiny,
                1,
            );
        }
    }
}
