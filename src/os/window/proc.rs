//! The window procedure and the borrow-guard replay (see ARCHITECTURE.md).

use super::*;
use windows::Win32::UI::WindowsAndMessaging::{SPI_SETWORKAREA, WM_SETTINGCHANGE};

pub(super) unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_obj: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    ACTIVE_WINDOW.with(|slot| {
        if let Some(rc) = slot.borrow().as_ref() {
            if let Ok(mut w) = rc.try_borrow_mut() {
                w.check_fullscreen();
            }
        }
    });
}

pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Narrator and friends ask at any time, even while the state is borrowed.
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT {
        if let Some(r) = crate::os::accessibility::on_get_object(hwnd, wparam, lparam) {
            return r;
        }
    }
    let rc_opt = ACTIVE_WINDOW.with(|slot| slot.borrow().clone());
    let Some(rc) = rc_opt else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let Ok(mut w) = rc.try_borrow_mut() else {
        // Worker notifications are one-shot: remember them and retry once the borrow is free.
        let missed = match msg {
            WM_MEDIA_UPDATE => Some(&MISSED_MEDIA),
            WM_DOWNLOAD_DONE => Some(&MISSED_DOWNLOADS),
            WM_DEVICES_UPDATE => Some(&MISSED_DEVICES),
            WM_BRIGHT_UPDATE => Some(&MISSED_BRIGHT),
            WM_RATES_READY => Some(&MISSED_RATES),
            WM_UPDATE_STATE => Some(&MISSED_UPDATE),
            WM_LIVE_UPDATE => Some(&MISSED_LIVE),
            WM_TOASTS => Some(&MISSED_TOASTS),
            WM_JOB => Some(&MISSED_JOB),
            WM_AGENTS => Some(&MISSED_AGENTS),
            WM_DISPLAYCHANGE | WM_DPICHANGED => Some(&MISSED_LAYOUT),
            WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => Some(&MISSED_LAYOUT),
            WM_HOTKEY => {
                MISSED_HOTKEY.store(wparam.0 as u32, Ordering::Relaxed);
                SetTimer(Some(hwnd), TIMER_REPLAY_ID, 150, None);
                return LRESULT(0);
            }
            m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => Some(&MISSED_TASKBAR),
            WM_DEVICECHANGE => {
                if let Some(ev) = devices::usb_event(wparam.0, lparam.0) {
                    MISSED_USB.with(|q| q.borrow_mut().push(ev));
                    SetTimer(Some(hwnd), TIMER_REPLAY_ID, 150, None);
                }
                return LRESULT(1);
            }
            _ => None,
        };
        if let Some(flag) = missed {
            flag.store(true, Ordering::Relaxed);
            SetTimer(Some(hwnd), TIMER_REPLAY_ID, 150, None);
            return LRESULT(0);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    if msg == TASKBAR_CREATED.load(Ordering::Relaxed) && msg != 0 {
        // Explorer restarted: the tray icon is gone, add it back. The taskbar may sit elsewhere.
        w.add_tray_icon();
        w.on_display_change();
        return LRESULT(0);
    }

    match msg {
        WM_ANIM_TICK => {
            w.aside_pump();
            if wparam.0 == 1 {
                w.paint();
            } else if wparam.0 == 3 {
                w.ambient_frame();
            } else if wparam.0 == 2 {
                w.frame_pending = false;
                if w.anim_active {
                    w.tick();
                }
            } else if w.anim_active {
                w.tick();
            }
            LRESULT(0)
        }
        WM_MEDIA_UPDATE => {
            w.handle_media_update();
            LRESULT(0)
        }
        WM_DRAG_ENTER => {
            if w.sm.state != IslandState::Hidden {
                w.drag_active = true;
                w.select_tab(ExpandedTab::Shelf);
                let cfg = w.cfg.clone();
                w.sm.on_hover_change(true, &cfg);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_DRAG_LEAVE | WM_DRAG_DROP => {
            w.drag_active = false;
            let paths = crate::os::drop::DROPPED.with(|d| std::mem::take(&mut *d.borrow_mut()));
            if !paths.is_empty() {
                w.shelf.add_paths(&paths);
                w.select_tab(ExpandedTab::Shelf);
            }
            let cfg = w.cfg.clone();
            w.sm.on_hover_change(false, &cfg);
            if msg == WM_DRAG_DROP {
                // Let the user see what landed before tucking away.
                w.sm.arm_auto_collapse(Duration::from_millis(2500));
            }
            w.tick();
            w.paint();
            LRESULT(0)
        }
        WM_VOLUME => {
            w.poll_volume();
            LRESULT(0)
        }
        WM_DOWNLOAD_DONE => {
            w.on_downloads();
            LRESULT(0)
        }
        WM_DEVICES_UPDATE => {
            w.on_devices();
            LRESULT(0)
        }
        WM_LIVE_UPDATE => {
            w.on_live();
            LRESULT(0)
        }
        WM_TOASTS => {
            w.on_toasts();
            LRESULT(0)
        }
        WM_JOB => {
            w.on_jobs();
            LRESULT(0)
        }
        WM_AGENTS => {
            w.on_agents();
            LRESULT(0)
        }
        WM_UPDATE_STATE => {
            w.on_update_state();
            LRESULT(0)
        }
        WM_RATES_READY => {
            w.on_fetched();
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            // USB plug/unplug. Returning TRUE (1) tells Windows we accept the change.
            if let Some(ev) = devices::usb_event(wparam.0, lparam.0) {
                w.on_usb_event(ev);
            }
            LRESULT(1)
        }
        WM_BRIGHT_UPDATE => {
            w.on_brightness_update();
            LRESULT(0)
        }
        WM_NCHITTEST => {
            if w.sm.state == IslandState::Hidden {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                LRESULT(HTCLIENT as isize)
            }
        }
        WM_SETCURSOR => {
            let cur = if w.hits.over_interactive() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(c) = LoadCursorW(None, cur) {
                SetCursor(Some(c));
            }
            LRESULT(1)
        }
        WM_MOUSEACTIVATE => LRESULT(if w.focused_input.is_some() {
            MA_ACTIVATE
        } else {
            MA_NOACTIVATE
        } as isize),
        WM_ACTIVATE
            if (wparam.0 & 0xFFFF) == (WA_INACTIVE as usize) && w.focused_input.is_some() =>
        {
            w.set_smart_focus(None);
            LRESULT(0)
        }
        WM_KILLFOCUS if w.focused_input.is_some() => {
            w.set_smart_focus(None);
            LRESULT(0)
        }
        WM_CAPTURECHANGED if w.drag.is_some() || w.press.is_some() => {
            // Capture lost mid-drag (Win key, Alt+Tab, UAC): end the drag cleanly.
            w.drag = None;
            w.press = None;
            w.seek_preview = None;
            w.tick();
            w.paint();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !w.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                w.tracking_mouse = true;
            }
            if w.step_aside_if_covering() {
                return LRESULT(0);
            }
            let (px, py) = w.mouse_dip(lparam);
            let (cw, _) = w.canvas_dip();
            w.sm.update_cursor_look(px, cw * 0.5);
            let prev = w.hits.mouse;
            w.hits.mouse = Some((px, py));
            if w.drag_press(px, py) {
                return LRESULT(0);
            }
            if w.sm.state == IslandState::Expanded && prev != w.hits.mouse {
                w.hits.tip_on = false;
                SetTimer(Some(hwnd), TIMER_TIP_ID, TIP_DELAY_MS, None);
            }
            // Dwell, not drive-by: only a resting pointer opens the island.
            if let Some((ox, oy)) = prev {
                if (px - ox).abs() + (py - oy).abs() > 5.0 {
                    w.sm.restart_hover_dwell();
                }
            }
            // Hover means the pointer is on the island itself, not on the transparent margin of
            // the window around it (or on anything the island overlaps).
            let inside = w.pointer_on_island(px, py);
            if inside != w.sm.hover_active && w.drag.is_none() {
                let cfg = w.cfg.clone();
                w.sm.on_hover_change(inside, &cfg);
            }
            if let Some((kind, id)) = w.drag {
                if let Some(r) = w.slider_ratio(kind, id, px) {
                    w.apply_slider(kind, id, r, false);
                }
            }
            if let Some((t, sx, dragging)) = w.tab_press {
                const MK_LBUTTON_T: usize = 0x0001;
                if wparam.0 & MK_LBUTTON_T == 0 {
                    w.tab_press = None;
                    let _ = ReleaseCapture();
                } else if dragging || (px - sx).abs() > 8.0 {
                    w.tab_press = Some((t, sx, true));
                    w.drag_tab(t, px);
                }
            }
            if let Some((sx, sy, i)) = w.shelf_press {
                const MK_LBUTTON: usize = 0x0001;
                if wparam.0 & MK_LBUTTON == 0 {
                    w.shelf_press = None;
                } else if (px - sx).abs() + (py - sy).abs() > 8.0 {
                    w.shelf_press = None;
                    let file = match i {
                        UiAction::OpenShelfItem(i) => w.shelf.items.get(i).map(|it| (it.path.clone(), true)),
                        UiAction::CopyClip(i) => w.clipboard.entries.get(i).map(|e| match &e.image {
                            Some(p) => (p.path.clone(), true),
                            None => (e.text.clone(), false),
                        }),
                        _ => None,
                    };
                    if let Some((what, is_file)) = file {
                        // The drag runs a modal loop that dispatches messages to this
                        // window, so release the borrow first.
                        drop(w);
                        if is_file {
                            crate::os::drop::drag_out(hwnd, &[what]);
                        } else {
                            crate::os::drop::drag_text(hwnd, &what);
                        }
                        let _ = PostMessageW(Some(hwnd), WM_ANIM_TICK, WPARAM(1), LPARAM(0));
                        return LRESULT(0);
                    }
                }
            }
            w.tick();
            // Hover buttons on the resting island need the repaint too.
            let live_bar = w.cfg.open_click && w.sm.state == IslandState::Collapsed;
            if prev != w.hits.mouse
                && (matches!(w.sm.state, IslandState::Expanded | IslandState::Peek) || live_bar || w.drag.is_some())
            {
                w.paint();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            w.tracking_mouse = false;
            if w.aside.hold {
                // A leave queued while click-through; `aside_tick` watches the pointer instead.
                return LRESULT(0);
            }
            if w.drag.is_none() {
                w.sm.look_x = 0.0;
                w.hits.mouse = None;
                let cfg = w.cfg.clone();
                w.sm.on_hover_change(false, &cfg);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (px, py) = w.mouse_dip(lparam);
            w.agents.pressed = Some(Instant::now());
            if let Some((r, kind, id)) = w.hits.slider_at(px, py) {
                w.drag = Some((kind, id));
                SetCapture(hwnd);
                let ratio = ((px - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                w.apply_slider(kind, id, ratio, false);
                w.paint();
            } else if let Some(a @ (UiAction::OpenShelfItem(_) | UiAction::CopyClip(_))) = w.hits.hit_test(px, py) {
                w.shelf_press = Some((px, py, a));
            } else if let (Some(UiAction::SelectTab(t)), true) = (
                w.hits.hit_test(px, py),
                w.hits.header.map(|r| r.contains(px, py)).unwrap_or(false),
            ) {
                if t != ExpandedTab::Settings {
                    w.tab_press = Some((t, px, false));
                    SetCapture(hwnd);
                }
            } else {
                w.begin_press(px, py);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (px, py) = w.mouse_dip(lparam);
            w.shelf_press = None;
            if w.end_press() {
                return LRESULT(0);
            }
            if let Some((_, _, dragged)) = w.tab_press.take() {
                let _ = ReleaseCapture();
                if dragged {
                    w.cfg.save();
                    w.paint();
                    return LRESULT(0);
                }
            }
            if let Some((kind, id)) = w.drag.take() {
                let _ = ReleaseCapture();
                if let Some(r) = w.slider_ratio(kind, id, px) {
                    w.apply_slider(kind, id, r, true);
                }
                w.seek_preview = None;
                w.tick();
                w.paint();
            } else if let Some(act) = w.hits.hit_test(px, py) {
                w.handle_action(act);
            } else if w.focused_input.is_some() {
                w.set_smart_focus(None);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if w.sm.state == IslandState::Peek {
                w.dismiss_peek();
            } else {
                w.show_tray_menu();
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            // Middle-click anywhere on the island = play/pause, like a headset button.
            if w.media_snap.has_session {
                w.handle_action(UiAction::MediaTogglePlay);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL if w.sm.asking().is_some() => {
            w.scroll_ask(((wparam.0 >> 16) & 0xFFFF) as i16 > 0);
            LRESULT(0)
        }
        WM_MOUSEWHEEL if matches!(w.sm.state, IslandState::Collapsed | IslandState::Peek) => {
            // Scroll over the island = volume, like a hardware knob.
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let v = (w.master_vol + delta * 0.02).clamp(0.0, 1.0);
            w.audio.set_master_volume(v);
            w.master_vol = v;
            if v > 0.0 {
                w.master_muted = false;
            }
            w.vol_suppress_until = Instant::now() + Duration::from_millis(600);
            let cfg = w.cfg.clone();
            let muted = w.master_muted;
            w.sm.show_peek(PeekKind::Volume { level: v, muted }, "Volume", "", &cfg);
            w.tick();
            w.paint();
            LRESULT(0)
        }
        WM_MOUSEWHEEL if w.sm.state == IslandState::Expanded => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let s = w.scale();
            let (px, py) = (pt.x as f32 / s, pt.y as f32 / s);
            let step = if delta > 0 { 1i32 } else { -1 };
            if w.hits.header.map(|r| r.contains(px, py)).unwrap_or(false) {
                let tabs = ExpandedTab::visible_ordered(w.cfg.hidden_tabs, &w.cfg.tab_order);
                let cur = tabs.iter().position(|t| *t == w.sm.active_tab).unwrap_or(0) as i32;
                let next = (cur - step).rem_euclid(tabs.len() as i32) as usize;
                w.handle_action(UiAction::SelectTab(tabs[next]));
            } else if let Some((_, kind, id)) = w
                .hits
                .slider_at(px, py)
                .filter(|(_, k, _)| *k != SLIDER_SEEK)
            {
                let cur = w.slider_value(kind, id);
                w.apply_slider(kind, id, cur + step as f32 * 0.04, true);
                w.paint();
            } else if w
                .hits
                .scroll_area2
                .map(|r| r.contains(px, py))
                .unwrap_or(false)
            {
                let max = w.hits.scroll_max2;
                // Clamp first: a stale offset past the end would eat wheel notches.
                let cur = w.scroll2.min(max);
                w.scroll2 = if step > 0 {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(max)
                };
                w.paint();
            } else if w
                .hits
                .scroll_area
                .map(|r| r.contains(px, py))
                .unwrap_or(false)
            {
                let max = w.hits.scroll_max;
                let cur = w.scroll.min(max);
                w.scroll = if step > 0 {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(max)
                };
                w.paint();
            }
            LRESULT(0)
        }
        WM_KEYDOWN if w.focused_input.is_some() => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                if let Some(s) = w.active_input_mut() {
                    s.clear();
                }
                w.set_smart_focus(None);
            } else if wparam.0 == VK_RETURN.0 as usize {
                match w.focused_input {
                    Some(0) => w.submit_search(GetKeyState(VK_CONTROL.0 as i32) < 0),
                    Some(1) => w.handle_action(UiAction::AddTask),
                    Some(2) => w.handle_action(UiAction::AddShortcut),
                    Some(3) => {
                        if let Some(i) = w.clipboard.entries.iter().position(|e| e.matches(&w.clip_find)) {
                            w.handle_action(UiAction::CopyClip(i));
                        }
                    }
                    _ => w.on_nav_key(wparam.0 as u16),
                }
            } else if wparam.0 as u16 != VK_DOWN.0 && wparam.0 as u16 != VK_UP.0 || !w.step_search(wparam.0 as u16 == VK_UP.0) {
                w.on_nav_key(wparam.0 as u16);
            }
            LRESULT(0)
        }
        WM_CHAR if w.focused_input.is_some() => {
            w.on_char(wparam.0 as u16);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
            DragFinish(hdrop);
            if w.shelf.add_paths(&paths) > 0 {
                w.select_tab(ExpandedTab::Shelf);
                w.tick();
                w.paint();
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            w.clipboard.capture_if_safe(hwnd);
            w.clip_retries = 0;
            w.on_clipboard_image();
            if w.sm.state == IslandState::Expanded && w.sm.active_tab == ExpandedTab::Shelf {
                w.paint();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_CLIP_RETRY_ID => {
                    let _ = KillTimer(Some(hwnd), TIMER_CLIP_RETRY_ID);
                    w.on_clipboard_image();
                }
                TIMER_REPLAY_ID => {
                    let _ = KillTimer(Some(hwnd), TIMER_REPLAY_ID);
                    if MISSED_MEDIA.swap(false, Ordering::Relaxed) {
                        w.handle_media_update();
                    }
                    if MISSED_DOWNLOADS.swap(false, Ordering::Relaxed) {
                        w.on_downloads();
                    }
                    if MISSED_DEVICES.swap(false, Ordering::Relaxed) {
                        w.on_devices();
                    }
                    if MISSED_BRIGHT.swap(false, Ordering::Relaxed) {
                        w.on_brightness_update();
                    }
                    if MISSED_RATES.swap(false, Ordering::Relaxed) {
                        w.on_fetched();
                    }
                    if MISSED_TOASTS.swap(false, Ordering::Relaxed) {
                        w.on_toasts();
                    }
                    if MISSED_JOB.swap(false, Ordering::Relaxed) {
                        w.on_jobs();
                    }
                    if MISSED_AGENTS.swap(false, Ordering::Relaxed) {
                        w.on_agents();
                    }
                    if MISSED_TASKBAR.swap(false, Ordering::Relaxed) {
                        w.add_tray_icon();
                    }
                    if MISSED_LAYOUT.swap(false, Ordering::Relaxed) {
                        w.on_display_change();
                    }
                    let key = MISSED_HOTKEY.swap(0, Ordering::Relaxed);
                    if key != 0 {
                        w.on_hotkey(key as i32);
                    }
                    if MISSED_LIVE.swap(false, Ordering::Relaxed) {
                        w.on_live();
                    }
                    if MISSED_UPDATE.swap(false, Ordering::Relaxed) {
                        w.on_update_state();
                    }
                    for ev in MISSED_USB.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                        w.on_usb_event(ev);
                    }
                }
                // A queued frame can be lost (e.g. dropped by the borrow guard during a
                // modal menu loop); don't let a stale flag stall the animation.
                TIMER_ANIM_ID
                    if !w.frame_pending
                        || w.frame_posted_at.elapsed() > Duration::from_millis(100) =>
                {
                    w.frame_pending = false;
                    w.tick();
                }
                TIMER_ASIDE_ID => w.aside_tick(),
                TIMER_TIP_ID => {
                    let _ = KillTimer(Some(hwnd), TIMER_TIP_ID);
                    if w.sm.state == IslandState::Expanded && w.hits.mouse.is_some() {
                        w.hits.tip_on = true;
                        w.paint();
                    }
                }
                TIMER_SLOW_ID => w.on_slow_timer(),
                TIMER_FAST_ID => w.on_fast_timer(),
                TIMER_AMBIENT_ID
                    if w.visible
                        && !w.anim_active
                        && (!w.ambient_chain
                            || w.ambient_posted.elapsed() > Duration::from_millis(100)) =>
                {
                    w.ambient_frame()
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            w.on_hotkey(wparam.0 as i32);
            LRESULT(0)
        }
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_RBUTTONUP => w.show_tray_menu(),
                WM_LBUTTONUP => {
                    let cfg = w.cfg.clone();
                    if w.sm.manual_hidden {
                        w.sm.toggle_manual_hide(&cfg);
                    }
                    w.handle_action(UiAction::ToggleExpand);
                    if w.sm.state == IslandState::Expanded {
                        w.sm.arm_auto_collapse(Duration::from_secs(4));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                IDM_SETTINGS => {
                    w.handle_action(UiAction::SelectTab(ExpandedTab::Settings));
                }
                IDM_TOGGLE => {
                    w.handle_action(UiAction::ToggleExpand);
                    w.sm.arm_auto_collapse(Duration::from_secs(4));
                }
                IDM_HIDE => {
                    let cfg = w.cfg.clone();
                    w.sm.toggle_manual_hide(&cfg);
                    w.tick();
                    w.paint();
                }
                IDM_AUTOSTART => {
                    toggle_autostart();
                    w.autostart = is_autostart_enabled();
                }
                IDM_PRIVACY => w.toggle_privacy(),
                IDM_EXIT => {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            w.dpi = (wparam.0 & 0xFFFF).max(96) as f32;
            w.on_display_change();
            LRESULT(0)
        }
        // A taskbar was moved or changed how it hides.
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => {
            w.on_display_change();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            w.on_display_change();
            LRESULT(0)
        }
        WM_POWERBROADCAST if wparam.0 == 0xA => {
            // PBT_APMPOWERSTATUSCHANGE: AC plugged / unplugged, battery level step.
            w.poll_system_events();
            w.tick();
            if w.visible {
                w.paint();
            }
            LRESULT(1)
        }
        WM_POWERBROADCAST => {
            // Resume from sleep: a screen may have been unplugged meanwhile without a word.
            w.check_fullscreen();
            w.on_display_change();
            LRESULT(1)
        }
        WM_PAINT => {
            w.paint();
            let _ = ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        WM_CLOSE => {
            // Release the borrow first: DestroyWindow sends WM_DESTROY
            // synchronously, which would otherwise hit the borrow guard and be
            // skipped (no cleanup, no PostQuitMessage, process left running).
            drop(w);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            w.cleanup();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
