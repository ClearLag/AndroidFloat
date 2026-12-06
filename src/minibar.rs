use crate::audio;
use crate::session::{SessionManager, SessionState};
use crate::win32_util::{self, to_wide};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Once};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetMonitorInfoW, InvalidateRect, MonitorFromWindow, RoundRect,
    SelectObject, SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_SEMIBOLD,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
    VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CREATESTRUCTW,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_NOTOPMOST, HWND_TOPMOST, IDC_HAND, MSG,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_CREATE, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEACTIVATE, WM_PAINT, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const MA_NOACTIVATE: isize = 3;
const TIMER_TRACK: usize = 1;
const ESC_HOTKEY_ID: i32 = 9102;
const BAR_W: i32 = 368;
const BAR_H: i32 = 38;
const PILL_W: i32 = 64;
const PILL_H: i32 = 24;

static REGISTER_CLASS_ONCE: Once = Once::new();

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnId {
    Back,
    Home,
    Recents,
    Rotate,
    Screenshot,
    Fullscreen,
    Pin,
    Audio,
    ScreenOff,
    Minimize,
}

struct HitBtn {
    id: BtnId,
    rect: RECT,
    label: String,
    accent: bool,
}

struct MiniBarData {
    session: Arc<SessionState>,
    mgr: Arc<SessionManager>,
    minimized: bool,
    esc_armed: bool,
    visible: bool,
    dragging_slider: bool,
    hover_idx: Option<usize>,
    screenshot_flash_until: Option<Instant>,
    slider_rect: RECT,
    buttons: Vec<HitBtn>,
}

impl MiniBarData {
    fn rebuild_layout(&mut self) {
        self.buttons.clear();
        if self.minimized {
            self.slider_rect = RECT::default();
            return;
        }
        let prof = self.session.profile.lock().unwrap().clone();
        let mut x = 8;
        let y = 5;
        let h = 28;

        let mut push_btn = |x: &mut i32, id: BtnId, w: i32, label: &str, accent: bool| {
            self.buttons.push(HitBtn {
                id,
                rect: RECT {
                    left: *x,
                    top: y,
                    right: *x + w,
                    bottom: y + h,
                },
                label: label.to_string(),
                accent,
            });
            *x += w + 2;
        };

        push_btn(&mut x, BtnId::Back, 26, "◀", false);
        push_btn(&mut x, BtnId::Home, 24, "●", false);
        push_btn(&mut x, BtnId::Recents, 26, "▢", false);
        x += 6; // divider

        let rot_label = if prof.landscape { "↻ L" } else { "↻ P" };
        push_btn(&mut x, BtnId::Rotate, 38, rot_label, prof.landscape);

        let shot_flashing = self
            .screenshot_flash_until
            .map(|t| Instant::now() < t)
            .unwrap_or(false);
        push_btn(
            &mut x,
            BtnId::Screenshot,
            28,
            if shot_flashing { "✓" } else { "📷" },
            shot_flashing,
        );
        push_btn(&mut x, BtnId::Fullscreen, 28, "⛶", false);
        push_btn(&mut x, BtnId::Pin, 26, "📌", prof.always_on_top);
        push_btn(
            &mut x,
            BtnId::Audio,
            26,
            if prof.audio_enabled { "🔊" } else { "🔇" },
            false,
        );

        // Volume slider
        self.slider_rect = RECT {
            left: x + 2,
            top: y,
            right: x + 64,
            bottom: y + h,
        };
        x += 68;

        push_btn(&mut x, BtnId::ScreenOff, 26, "🌙", false);
        x += 4;
        push_btn(&mut x, BtnId::Minimize, 22, "−", false);
    }
}

pub fn spawn_minibar(session: Arc<SessionState>, mgr: Arc<SessionManager>) {
    std::thread::spawn(move || {
        let class_name = to_wide("AndroidFloatMiniBarClass");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            REGISTER_CLASS_ONCE.call_once(|| {
                let wc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(minibar_wndproc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
            });

            let minimized = session.profile.lock().unwrap().mini_bar_minimized;
            let mut data = Box::new(MiniBarData {
                session,
                mgr,
                minimized,
                esc_armed: false,
                visible: false,
                dragging_slider: false,
                hover_idx: None,
                screenshot_flash_until: None,
                slider_rect: RECT::default(),
                buttons: Vec::new(),
            });
            data.rebuild_layout();

            let (w, h) = if minimized {
                (PILL_W, PILL_H)
            } else {
                (BAR_W, BAR_H)
            };

            let raw_ptr = Box::into_raw(data);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                -2000,
                -2000,
                w,
                h,
                HWND::default(),
                None,
                hinst,
                Some(raw_ptr as *const _),
            );

            let hwnd = match hwnd {
                Ok(h) => h,
                Err(_) => {
                    let _ = Box::from_raw(raw_ptr);
                    return;
                }
            };

            apply_rounded_region(hwnd, w, h, if minimized { 10 } else { 12 });
            let _ = SetTimer(hwnd, TIMER_TRACK, 50, None);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

fn apply_rounded_region(hwnd: HWND, w: i32, h: i32, radius: i32) {
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
        let _ = SetWindowRgn(hwnd, rgn, true);
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe extern "system" fn minibar_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),
        WM_HOTKEY => {
            if wparam.0 as i32 == ESC_HOTKEY_ID {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    if data.esc_armed {
                        let _ = UnregisterHotKey(hwnd, ESC_HOTKEY_ID);
                        data.esc_armed = false;
                    }
                    let target_raw = data.session.get_hwnd().0 as usize;
                    std::thread::spawn(move || win32_util::send_alt_f(HWND(target_raw as *mut _)));
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TRACK {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    tick_track(hwnd, data);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                paint_minibar(hwnd, data);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if data.dragging_slider {
                    update_slider_from_x(hwnd, data, x);
                } else {
                    let new_hover = data.buttons.iter().position(|b| pt_in_rect(b.rect, x, y));
                    if new_hover != data.hover_idx {
                        data.hover_idx = new_hover;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if data.minimized {
                    toggle_minimized(hwnd, data);
                } else if pt_in_rect(data.slider_rect, x, y) {
                    data.dragging_slider = true;
                    SetCapture(hwnd);
                    update_slider_from_x(hwnd, data, x);
                } else if let Some(idx) = data.buttons.iter().position(|b| pt_in_rect(b.rect, x, y))
                {
                    let id = data.buttons[idx].id;
                    handle_btn_click(hwnd, data, id);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                if data.dragging_slider {
                    data.dragging_slider = false;
                    let _ = ReleaseCapture();
                    let vol = data.session.profile.lock().unwrap().volume;
                    let mut cfg = data.mgr.config.lock().unwrap();
                    cfg.get_or_create_profile(&data.session.app.package_name)
                        .volume = vol;
                    cfg.save();
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_TRACK);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
            if !ptr.is_null() {
                let data = Box::from_raw(ptr);
                if data.esc_armed {
                    let _ = UnregisterHotKey(hwnd, ESC_HOTKEY_ID);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe fn tick_track(hwnd: HWND, data: &mut MiniBarData) {
    let target = data.session.get_hwnd();
    if !data.session.alive.load(Ordering::SeqCst) || !win32_util::is_window_alive(target) {
        let _ = DestroyWindow(hwnd);
        return;
    }

    // Clear expired screenshot flash
    if let Some(until) = data.screenshot_flash_until {
        if Instant::now() >= until {
            data.screenshot_flash_until = None;
            data.rebuild_layout();
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    if win32_util::is_window_minimized_or_hidden(target) {
        set_esc_armed(hwnd, data, false);
        if data.visible {
            let _ = ShowWindow(hwnd, SW_HIDE);
            data.visible = false;
        }
        return;
    }

    let rect = match win32_util::get_visible_window_rect(target) {
        Some(r) => r,
        None => return,
    };

    // Check fullscreen against physical monitor bounds BEFORE showing (zero flicker!)
    let mon = MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(mon, &mut mi);
    let screen_w = mi.rcMonitor.right - mi.rcMonitor.left;
    let screen_h = mi.rcMonitor.bottom - mi.rcMonitor.top;
    let win_w = rect.right - rect.left;
    let win_h = rect.bottom - rect.top;

    let is_fullscreen = win_w >= screen_w - 6 && win_h >= screen_h - 6;
    if is_fullscreen {
        let is_focused = GetForegroundWindow() == target;
        set_esc_armed(hwnd, data, is_focused);
        if data.visible {
            let _ = ShowWindow(hwnd, SW_HIDE);
            data.visible = false;
        }
        return;
    }

    set_esc_armed(hwnd, data, false);

    let (bar_w, bar_h) = if data.minimized {
        (PILL_W, PILL_H)
    } else {
        (BAR_W, BAR_H)
    };

    let work_bottom = mi.rcWork.bottom;
    let (target_x, target_y) = if data.minimized {
        let x = rect.right - bar_w - 6;
        let y = if rect.bottom + bar_h + 4 <= work_bottom {
            rect.bottom + 4
        } else {
            rect.bottom - bar_h - 6
        };
        (x, y)
    } else {
        let x = rect.left + (win_w - bar_w) / 2;
        let y = if rect.bottom + bar_h + 6 <= work_bottom {
            rect.bottom + 6
        } else {
            (rect.top - bar_h - 6).max(mi.rcWork.top)
        };
        (x, y)
    };

    let topmost = data.session.profile.lock().unwrap().always_on_top;
    let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let flags = if data.visible {
        SWP_NOACTIVATE
    } else {
        data.visible = true;
        SWP_NOACTIVATE | SWP_SHOWWINDOW
    };
    let _ = SetWindowPos(hwnd, z, target_x, target_y, bar_w, bar_h, flags);
    if !data.visible {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

unsafe fn set_esc_armed(hwnd: HWND, data: &mut MiniBarData, armed: bool) {
    if armed && !data.esc_armed {
        if RegisterHotKey(
            hwnd,
            ESC_HOTKEY_ID,
            HOT_KEY_MODIFIERS(MOD_NOREPEAT.0),
            VK_ESCAPE.0 as u32,
        )
        .is_ok()
        {
            data.esc_armed = true;
        }
    } else if !armed && data.esc_armed {
        let _ = UnregisterHotKey(hwnd, ESC_HOTKEY_ID);
        data.esc_armed = false;
    }
}

unsafe fn toggle_minimized(hwnd: HWND, data: &mut MiniBarData) {
    data.minimized = !data.minimized;
    {
        data.session.profile.lock().unwrap().mini_bar_minimized = data.minimized;
        let mut cfg = data.mgr.config.lock().unwrap();
        cfg.get_or_create_profile(&data.session.app.package_name)
            .mini_bar_minimized = data.minimized;
        cfg.save();
    }
    data.rebuild_layout();
    let (w, h) = if data.minimized {
        (PILL_W, PILL_H)
    } else {
        (BAR_W, BAR_H)
    };
    apply_rounded_region(hwnd, w, h, if data.minimized { 10 } else { 12 });
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn update_slider_from_x(hwnd: HWND, data: &mut MiniBarData, x: i32) {
    let r = data.slider_rect;
    let span = (r.right - r.left).max(1) as f32;
    let pct = ((x - r.left) as f32 / span).clamp(0.0, 1.0);
    {
        let mut p = data.session.profile.lock().unwrap();
        p.volume = pct;
        p.audio_enabled = pct > 0.01;
    }
    audio::set_process_volume(data.session.pid, pct);
    audio::set_process_mute(data.session.pid, pct <= 0.01);
    data.rebuild_layout();
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn handle_btn_click(hwnd: HWND, data: &mut MiniBarData, id: BtnId) {
    let serial = data.session.serial.clone();
    let display_id = data.session.display_id.load(Ordering::SeqCst);
    let adb = data.mgr.adb.clone();

    match id {
        BtnId::Back => {
            std::thread::spawn(move || adb.send_keyevent(&serial, display_id, 4));
        }
        BtnId::Home => {
            std::thread::spawn(move || adb.send_keyevent(&serial, display_id, 3));
        }
        BtnId::Recents => {
            std::thread::spawn(move || adb.send_keyevent(&serial, display_id, 187));
        }
        BtnId::Rotate => {
            let mgr = Arc::clone(&data.mgr);
            let sess = Arc::clone(&data.session);
            mgr.relaunch_rotate(&sess);
        }
        BtnId::Screenshot => {
            let app_name = data.session.app.name.clone();
            data.screenshot_flash_until = Some(Instant::now() + std::time::Duration::from_millis(1200));
            data.rebuild_layout();
            let _ = InvalidateRect(hwnd, None, false);
            std::thread::spawn(move || {
                let _ = adb.capture_screenshot(&serial, display_id, &app_name);
            });
        }
        BtnId::Fullscreen => {
            let target_raw = data.session.get_hwnd().0 as usize;
            std::thread::spawn(move || win32_util::send_alt_f(HWND(target_raw as *mut _)));
        }
        BtnId::Pin => {
            let new_pin = {
                let mut p = data.session.profile.lock().unwrap();
                p.always_on_top = !p.always_on_top;
                p.always_on_top
            };
            {
                let mut cfg = data.mgr.config.lock().unwrap();
                cfg.get_or_create_profile(&data.session.app.package_name)
                    .always_on_top = new_pin;
                cfg.save();
            }
            win32_util::set_topmost(data.session.get_hwnd(), new_pin);
            data.rebuild_layout();
            let _ = InvalidateRect(hwnd, None, false);
        }
        BtnId::Audio => {
            let new_audio = {
                let mut p = data.session.profile.lock().unwrap();
                p.audio_enabled = !p.audio_enabled;
                p.audio_enabled
            };
            {
                let mut cfg = data.mgr.config.lock().unwrap();
                cfg.get_or_create_profile(&data.session.app.package_name)
                    .audio_enabled = new_audio;
                cfg.save();
            }
            audio::set_process_mute(data.session.pid, !new_audio);
            data.rebuild_layout();
            let _ = InvalidateRect(hwnd, None, false);
        }
        BtnId::ScreenOff => {
            std::thread::spawn(move || adb.turn_main_screen_off(&serial));
        }
        BtnId::Minimize => {
            toggle_minimized(hwnd, data);
        }
    }
}

unsafe fn paint_minibar(hwnd: HWND, data: &MiniBarData) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);

    let (w, h) = if data.minimized {
        (PILL_W, PILL_H)
    } else {
        (BAR_W, BAR_H)
    };

    let bg = CreateSolidBrush(rgb(22, 25, 32));
    let full = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    FillRect(hdc, &full, bg);

    // Subtle border
    let pen = CreatePen(PS_SOLID, 1, rgb(58, 65, 80));
    let old_pen = SelectObject(hdc, pen);
    let old_brush = SelectObject(hdc, bg);
    let radius = if data.minimized { 20 } else { 24 };
    let _ = RoundRect(hdc, 0, 0, w, h, radius, radius);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(bg);

    let font_face = to_wide("Segoe UI Symbol");
    let font = CreateFontW(
        if data.minimized { 13 } else { 15 },
        0,
        0,
        0,
        FW_SEMIBOLD.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        PCWSTR(font_face.as_ptr()),
    );
    let old_font = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT);

    if data.minimized {
        SetTextColor(hdc, rgb(209, 213, 219));
        let mut r = full;
        let mut txt: Vec<u16> = "▲ Nav".encode_utf16().collect();
        DrawTextW(hdc, &mut txt, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    } else {
        for (i, b) in data.buttons.iter().enumerate() {
            if data.hover_idx == Some(i) {
                let hbr = CreateSolidBrush(rgb(42, 48, 62));
                let hpen = CreatePen(PS_SOLID, 1, rgb(42, 48, 62));
                let op = SelectObject(hdc, hpen);
                let ob = SelectObject(hdc, hbr);
                let _ = RoundRect(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom, 10, 10);
                SelectObject(hdc, op);
                SelectObject(hdc, ob);
                let _ = DeleteObject(hpen);
                let _ = DeleteObject(hbr);
            }
            SetTextColor(
                hdc,
                if b.accent {
                    rgb(52, 211, 153)
                } else {
                    rgb(229, 231, 235)
                },
            );
            let mut r = b.rect;
            let mut txt: Vec<u16> = b.label.encode_utf16().collect();
            DrawTextW(
                hdc,
                &mut txt,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Draw volume slider
        let sr = data.slider_rect;
        let cy = (sr.top + sr.bottom) / 2;
        let track = RECT {
            left: sr.left + 2,
            top: cy - 2,
            right: sr.right - 2,
            bottom: cy + 2,
        };
        let track_br = CreateSolidBrush(rgb(60, 68, 84));
        FillRect(hdc, &track, track_br);
        let _ = DeleteObject(track_br);

        let prof = data.session.profile.lock().unwrap();
        let vol = if prof.audio_enabled { prof.volume } else { 0.0 };
        let fill_w = ((track.right - track.left) as f32 * vol.clamp(0.0, 1.0)) as i32;
        let filled = RECT {
            left: track.left,
            top: track.top,
            right: track.left + fill_w,
            bottom: track.bottom,
        };
        let fill_br = CreateSolidBrush(rgb(52, 211, 153));
        FillRect(hdc, &filled, fill_br);
        let _ = DeleteObject(fill_br);

        // Slider knob
        let kx = track.left + fill_w;
        let knob_br = CreateSolidBrush(rgb(243, 244, 246));
        let knob_pen = CreatePen(PS_SOLID, 1, rgb(243, 244, 246));
        let op = SelectObject(hdc, knob_pen);
        let ob = SelectObject(hdc, knob_br);
        let _ = RoundRect(hdc, kx - 5, cy - 5, kx + 5, cy + 5, 10, 10);
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
        let _ = DeleteObject(knob_pen);
        let _ = DeleteObject(knob_br);
    }

    SelectObject(hdc, old_font);
    let _ = DeleteObject(font);
    let _ = EndPaint(hwnd, &ps);
}
