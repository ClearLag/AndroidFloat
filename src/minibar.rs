use crate::adb::PhoneStats;
use crate::audio;
use crate::session::{SessionManager, SessionState};
use crate::win32_util::{self, to_wide};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Once};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect,
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, RoundRect, SelectObject, SetBkMode,
    SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_NORMAL, FW_SEMIBOLD,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey,
    HOT_KEY_MODIFIERS, MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CREATESTRUCTW,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_NOTOPMOST, HWND_TOPMOST, IDC_HAND, MSG,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_CREATE, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT,
    WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

const MA_NOACTIVATE: isize = 3;
const TIMER_TRACK: usize = 1;
const ESC_HOTKEY_ID: i32 = 9102;
const BAR_H_SINGLE: i32 = 34;
const BAR_H_DOUBLE: i32 = 58;
const PILL_W: i32 = 64;
const PILL_H: i32 = 24;

// Segoe Fluent Icons / Segoe MDL2 Assets codepoints (native Windows 10/11 vector glyphs)
const GLYPH_BACK: &str = "\u{E72B}";
const GLYPH_HOME: &str = "\u{E80F}";
const GLYPH_RECENTS: &str = "\u{E7C4}";
const GLYPH_ROTATE: &str = "\u{E7AD}";
const GLYPH_CAMERA: &str = "\u{E722}";
const GLYPH_CHECK: &str = "\u{E73E}";
const GLYPH_FULLSCREEN: &str = "\u{E740}";
const GLYPH_PIN_FILLED: &str = "\u{E718}";
const GLYPH_PIN_OUTLINE: &str = "\u{E840}";
const GLYPH_VOLUME: &str = "\u{E767}";
const GLYPH_MUTE: &str = "\u{E74F}";
const GLYPH_MOON: &str = "\u{E708}";
const GLYPH_BATTERY: &str = "\u{E83F}";
const GLYPH_BATTERY_CHG: &str = "\u{E85A}";
const GLYPH_CPU: &str = "\u{E950}";
const GLYPH_CHEVRON_DOWN: &str = "\u{E70D}";
const GLYPH_CHEVRON_UP: &str = "\u{E70E}";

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
    glyph: &'static str,
    badge: Option<&'static str>,
    accent: bool,
    muted: bool,
}

struct MiniBarData {
    session: Arc<SessionState>,
    mgr: Arc<SessionManager>,
    minimized: bool,
    esc_armed: bool,
    visible: bool,
    dragging_slider: bool,
    tracking_leave: bool,
    hover_idx: Option<usize>,
    hover_pill: bool,
    screenshot_flash_until: Option<Instant>,
    bar_w: i32,
    bar_h: i32,
    applied_w: i32,
    applied_h: i32,
    slider_rect: RECT,
    bat_rect: Option<RECT>,
    cpu_rect: Option<RECT>,
    last_stats: Option<PhoneStats>,
    dividers_x: Vec<i32>,
    buttons: Vec<HitBtn>,
}

impl MiniBarData {
    fn rebuild_layout(&mut self) {
        self.buttons.clear();
        self.dividers_x.clear();
        if self.minimized {
            self.slider_rect = RECT::default();
            self.bat_rect = None;
            self.cpu_rect = None;
            return;
        }

        let prof = self.session.profile.lock().unwrap().clone();
        let is_mirror_main = self.session.is_mirror_main;
        let mut x = 8;
        let y = 4;
        let h = 26;

        let mut push_btn = |x: &mut i32,
                            id: BtnId,
                            w: i32,
                            glyph: &'static str,
                            badge: Option<&'static str>,
                            accent: bool,
                            muted: bool| {
            self.buttons.push(HitBtn {
                id,
                rect: RECT {
                    left: *x,
                    top: y,
                    right: *x + w,
                    bottom: y + h,
                },
                glyph,
                badge,
                accent,
                muted,
            });
            *x += w + 2;
        };

        let mut push_divider = |x: &mut i32| {
            *x += 2;
            self.dividers_x.push(*x);
            *x += 5;
        };

        // Row 1: Compact control dock
        // Group 1: Navigation (Home & Recents only shown in Mirror Main Screen mode)
        push_btn(&mut x, BtnId::Back, 26, GLYPH_BACK, None, false, false);
        if is_mirror_main {
            push_btn(&mut x, BtnId::Home, 26, GLYPH_HOME, None, false, false);
            push_btn(&mut x, BtnId::Recents, 26, GLYPH_RECENTS, None, false, false);
        }
        push_divider(&mut x);

        // Group 2: Display & Capture
        push_btn(
            &mut x,
            BtnId::Rotate,
            36,
            GLYPH_ROTATE,
            Some(if prof.landscape { "L" } else { "P" }),
            prof.landscape,
            false,
        );
        let shot_flashing = self
            .screenshot_flash_until
            .map(|t| Instant::now() < t)
            .unwrap_or(false);
        push_btn(
            &mut x,
            BtnId::Screenshot,
            26,
            if shot_flashing {
                GLYPH_CHECK
            } else {
                GLYPH_CAMERA
            },
            None,
            shot_flashing,
            false,
        );
        push_btn(
            &mut x,
            BtnId::Fullscreen,
            26,
            GLYPH_FULLSCREEN,
            None,
            false,
            false,
        );
        push_divider(&mut x);

        // Group 3: Audio (Mute toggle + sleek rounded volume slider)
        push_btn(
            &mut x,
            BtnId::Audio,
            26,
            if prof.audio_enabled {
                GLYPH_VOLUME
            } else {
                GLYPH_MUTE
            },
            None,
            false,
            !prof.audio_enabled,
        );
        self.slider_rect = RECT {
            left: x + 1,
            top: y,
            right: x + 55,
            bottom: y + h,
        };
        x += 58;
        push_divider(&mut x);

        // Group 4: Window utilities
        push_btn(
            &mut x,
            BtnId::Pin,
            26,
            if prof.always_on_top {
                GLYPH_PIN_FILLED
            } else {
                GLYPH_PIN_OUTLINE
            },
            None,
            prof.always_on_top,
            false,
        );
        push_btn(&mut x, BtnId::ScreenOff, 26, GLYPH_MOON, None, false, false);
        push_divider(&mut x);

        push_btn(
            &mut x,
            BtnId::Minimize,
            24,
            GLYPH_CHEVRON_DOWN,
            None,
            false,
            true,
        );

        self.bar_w = x + 6; // symmetrical right padding (~330px in app mode)

        // Row 2: Compact battery + CPU telemetry pills tucked cleanly underneath Row 1
        if let Some(ref s) = self.last_stats {
            let y2 = 34;
            let h2 = 20;
            let inner_l = 8;
            let inner_r = self.bar_w - 8;
            let inner_w = (inner_r - inner_l).max(120);
            let has_cpu = s.cpu_pct.is_some() || s.cpu_temp_c.is_some();

            if has_cpu {
                let gap = 6;
                let half_w = (inner_w - gap) / 2;
                self.bat_rect = Some(RECT {
                    left: inner_l,
                    top: y2,
                    right: inner_l + half_w,
                    bottom: y2 + h2,
                });
                self.cpu_rect = Some(RECT {
                    left: inner_l + half_w + gap,
                    top: y2,
                    right: inner_r,
                    bottom: y2 + h2,
                });
            } else {
                self.bat_rect = Some(RECT {
                    left: inner_l,
                    top: y2,
                    right: inner_r,
                    bottom: y2 + h2,
                });
                self.cpu_rect = None;
            }
            self.bar_h = BAR_H_DOUBLE;
        } else {
            self.bat_rect = None;
            self.cpu_rect = None;
            self.bar_h = BAR_H_SINGLE;
        }
    }

    fn current_size(&self) -> (i32, i32) {
        if self.minimized {
            (PILL_W, PILL_H)
        } else {
            (self.bar_w.max(260), self.bar_h)
        }
    }

    fn current_radius(&self) -> i32 {
        if self.minimized {
            12
        } else if self.bar_h > BAR_H_SINGLE {
            14
        } else {
            17
        }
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
            let initial_stats = mgr.phone_stats.lock().unwrap().clone();
            let mut data = Box::new(MiniBarData {
                session,
                mgr,
                minimized,
                esc_armed: false,
                visible: false,
                dragging_slider: false,
                tracking_leave: false,
                hover_idx: None,
                hover_pill: false,
                screenshot_flash_until: None,
                bar_w: 330,
                bar_h: BAR_H_SINGLE,
                applied_w: 0,
                applied_h: 0,
                slider_rect: RECT::default(),
                bat_rect: None,
                cpu_rect: None,
                last_stats: initial_stats,
                dividers_x: Vec::new(),
                buttons: Vec::new(),
            });
            data.rebuild_layout();

            let (w, h) = data.current_size();
            let radius = data.current_radius();
            data.applied_w = w;
            data.applied_h = h;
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

            apply_rounded_region(hwnd, w, h, radius);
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
                if !data.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    data.tracking_leave = true;
                }
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if data.minimized {
                    if !data.hover_pill {
                        data.hover_pill = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else if data.dragging_slider {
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
        WM_MOUSELEAVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MiniBarData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                data.tracking_leave = false;
                if data.hover_idx.is_some() || data.hover_pill {
                    data.hover_idx = None;
                    data.hover_pill = false;
                    let _ = InvalidateRect(hwnd, None, false);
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

    if let Some(until) = data.screenshot_flash_until {
        if Instant::now() >= until {
            data.screenshot_flash_until = None;
            data.rebuild_layout();
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    // Sync shared phone telemetry (battery % & temp) without extra ADB calls
    let current_stats = data.mgr.phone_stats.lock().unwrap().clone();
    if current_stats != data.last_stats {
        data.last_stats = current_stats;
        data.rebuild_layout();
        let (w, h) = data.current_size();
        if w != data.applied_w || h != data.applied_h {
            data.applied_w = w;
            data.applied_h = h;
            apply_rounded_region(hwnd, w, h, data.current_radius());
        }
        let _ = InvalidateRect(hwnd, None, false);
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

    let (bar_w, bar_h) = data.current_size();
    let work_bottom = mi.rcWork.bottom;
    let (target_x, target_y) = if data.minimized {
        let x = rect.right - bar_w - 6;
        let y = if rect.bottom + bar_h + 6 <= work_bottom {
            rect.bottom + 6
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
    data.hover_idx = None;
    data.hover_pill = false;
    {
        data.session.profile.lock().unwrap().mini_bar_minimized = data.minimized;
        let mut cfg = data.mgr.config.lock().unwrap();
        cfg.get_or_create_profile(&data.session.app.package_name)
            .mini_bar_minimized = data.minimized;
        cfg.save();
    }
    data.rebuild_layout();
    let (w, h) = data.current_size();
    data.applied_w = w;
    data.applied_h = h;
    apply_rounded_region(hwnd, w, h, data.current_radius());
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn update_slider_from_x(hwnd: HWND, data: &mut MiniBarData, x: i32) {
    let r = data.slider_rect;
    let span = (r.right - r.left - 8).max(1) as f32;
    let pct = ((x - (r.left + 4)) as f32 / span).clamp(0.0, 1.0);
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
            let target_raw = data.session.get_hwnd().0 as usize;
            let is_mirror_main = data.session.is_mirror_main;
            data.screenshot_flash_until =
                Some(Instant::now() + std::time::Duration::from_millis(1200));
            data.rebuild_layout();
            let _ = InvalidateRect(hwnd, None, false);
            std::thread::spawn(move || {
                let target = HWND(target_raw as *mut _);
                if let Some((w, h, rgba)) = win32_util::capture_window_client_rgba(target) {
                    let _ = adb.save_screenshot_rgba(w, h, &rgba, &app_name);
                } else if is_mirror_main {
                    let _ = adb.capture_screenshot(&serial, -1, &app_name);
                }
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

unsafe fn create_ui_font(face: &str, height: i32, bold: bool) -> windows::Win32::Graphics::Gdi::HFONT {
    let wface = to_wide(face);
    CreateFontW(
        height,
        0,
        0,
        0,
        if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        PCWSTR(wface.as_ptr()),
    )
}

unsafe fn draw_pill(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    r: RECT,
    radius: i32,
    fill: COLORREF,
    border: COLORREF,
) {
    let br = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, border);
    let ob = SelectObject(hdc, br);
    let op = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, op);
    SelectObject(hdc, ob);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(br);
}

unsafe fn paint_minibar(hwnd: HWND, data: &MiniBarData) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_win = BeginPaint(hwnd, &mut ps);
    let (w, h) = data.current_size();

    // Double-buffered offscreen DC to eliminate flicker
    let hdc = CreateCompatibleDC(hdc_win);
    let bmp = CreateCompatibleBitmap(hdc_win, w, h);
    let old_bmp = SelectObject(hdc, bmp);

    let full = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    let bg_color = if data.minimized && data.hover_pill {
        rgb(34, 32, 48)
    } else {
        rgb(20, 19, 28)
    };
    let border_color = rgb(48, 46, 68);

    let bg = CreateSolidBrush(bg_color);
    FillRect(hdc, &full, bg);
    let _ = DeleteObject(bg);
    draw_pill(
        hdc,
        full,
        data.current_radius() * 2,
        bg_color,
        border_color,
    );

    // Windows 11 Segoe Fluent Icons (auto-falls back to Segoe MDL2 Assets on Win10)
    let icon_font = create_ui_font("Segoe Fluent Icons", if data.minimized { 11 } else { 13 }, false);
    let text_font = create_ui_font("Segoe UI", 12, true);
    let old_font = SelectObject(hdc, icon_font);
    SetBkMode(hdc, TRANSPARENT);

    if data.minimized {
        SetTextColor(hdc, rgb(214, 219, 228));
        let mut ir = RECT {
            left: 8,
            top: 0,
            right: 24,
            bottom: h,
        };
        let mut g: Vec<u16> = GLYPH_CHEVRON_UP.encode_utf16().collect();
        DrawTextW(hdc, &mut g, &mut ir, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        SelectObject(hdc, text_font);
        let mut tr = RECT {
            left: 24,
            top: 0,
            right: w - 6,
            bottom: h,
        };
        let mut lbl: Vec<u16> = "Nav".encode_utf16().collect();
        DrawTextW(hdc, &mut lbl, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    } else {
        // Subtle vertical group dividers (Row 1 only)
        let div_br = CreateSolidBrush(rgb(46, 44, 66));
        for &dx in &data.dividers_x {
            let dr = RECT {
                left: dx,
                top: 9,
                right: dx + 1,
                bottom: 25,
            };
            FillRect(hdc, &dr, div_br);
        }
        // Subtle horizontal hairline between Row 1 and Row 2 telemetry strip
        if data.bat_rect.is_some() {
            let hr = RECT {
                left: 12,
                top: 32,
                right: w - 12,
                bottom: 33,
            };
            FillRect(hdc, &hr, div_br);
        }
        let _ = DeleteObject(div_br);

        for (i, b) in data.buttons.iter().enumerate() {
            let hovered = data.hover_idx == Some(i);
            if b.accent {
                let fill = if hovered {
                    rgb(68, 46, 118)
                } else {
                    rgb(52, 36, 94)
                };
                draw_pill(hdc, b.rect, 12, fill, rgb(124, 92, 214));
            } else if hovered {
                draw_pill(hdc, b.rect, 12, rgb(36, 34, 52), rgb(58, 54, 84));
            }

            let fg = if b.accent {
                rgb(196, 181, 253)
            } else if b.muted {
                rgb(142, 138, 168)
            } else if hovered {
                rgb(255, 255, 255)
            } else {
                rgb(224, 222, 238)
            };
            SetTextColor(hdc, fg);

            if let Some(badge) = b.badge {
                // Split glyph + compact P/L label
                SelectObject(hdc, icon_font);
                let mut gr = RECT {
                    left: b.rect.left + 2,
                    top: b.rect.top,
                    right: b.rect.left + 20,
                    bottom: b.rect.bottom,
                };
                let mut g: Vec<u16> = b.glyph.encode_utf16().collect();
                DrawTextW(hdc, &mut g, &mut gr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

                SelectObject(hdc, text_font);
                let mut tr = RECT {
                    left: b.rect.left + 19,
                    top: b.rect.top,
                    right: b.rect.right - 2,
                    bottom: b.rect.bottom,
                };
                let mut t: Vec<u16> = badge.encode_utf16().collect();
                DrawTextW(hdc, &mut t, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            } else {
                SelectObject(hdc, icon_font);
                let mut r = b.rect;
                let mut g: Vec<u16> = b.glyph.encode_utf16().collect();
                DrawTextW(hdc, &mut g, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }

        // Sleek rounded volume slider
        let sr = data.slider_rect;
        let cy = (sr.top + sr.bottom) / 2;
        let track = RECT {
            left: sr.left + 4,
            top: cy - 2,
            right: sr.right - 4,
            bottom: cy + 3,
        };
        draw_pill(hdc, track, 4, rgb(48, 46, 68), rgb(48, 46, 68));

        let prof = data.session.profile.lock().unwrap();
        let vol = if prof.audio_enabled { prof.volume } else { 0.0 };
        let track_w = (track.right - track.left).max(1);
        let fill_w = (track_w as f32 * vol.clamp(0.0, 1.0)) as i32;
        if fill_w > 2 {
            let filled = RECT {
                left: track.left,
                top: track.top,
                right: track.left + fill_w,
                bottom: track.bottom,
            };
            draw_pill(hdc, filled, 4, rgb(139, 92, 246), rgb(139, 92, 246));
        }

        // Smooth circular thumb with crisp dark ring
        let kx = track.left + fill_w;
        let knob = RECT {
            left: kx - 5,
            top: cy - 5,
            right: kx + 5,
            bottom: cy + 5,
        };
        draw_pill(hdc, knob, 10, rgb(245, 243, 255), rgb(20, 19, 28));

        let sm_icon_font = create_ui_font("Segoe Fluent Icons", 12, false);
        let sm_text_font = create_ui_font("Segoe UI", 12, true);

        // Compact battery + temperature status pill (Row 2 left)
        if let (Some(br), Some(ref s)) = (data.bat_rect, &data.last_stats) {
            let (bg_c, bd_c, fg_c) = if s.battery_temp_c >= 44.0 || s.battery_pct <= 15 {
                (rgb(64, 24, 30), rgb(138, 46, 56), rgb(252, 165, 165))
            } else if s.battery_temp_c >= 40.0 || s.battery_pct <= 20 {
                (rgb(60, 44, 20), rgb(132, 94, 34), rgb(253, 224, 71))
            } else if s.charging {
                (rgb(20, 52, 44), rgb(40, 102, 82), rgb(52, 211, 153))
            } else {
                (rgb(28, 27, 42), rgb(48, 46, 70), rgb(224, 222, 242))
            };
            draw_pill(hdc, br, 10, bg_c, bd_c);
            SetTextColor(hdc, fg_c);

            SelectObject(hdc, sm_icon_font);
            let mut ir = RECT {
                left: br.left + 8,
                top: br.top,
                right: br.left + 26,
                bottom: br.bottom,
            };
            let mut g: Vec<u16> = (if s.charging { GLYPH_BATTERY_CHG } else { GLYPH_BATTERY })
                .encode_utf16()
                .collect();
            DrawTextW(hdc, &mut g, &mut ir, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

            SelectObject(hdc, sm_text_font);
            let mut tr = RECT {
                left: br.left + 24,
                top: br.top,
                right: br.right - 6,
                bottom: br.bottom,
            };
            let mut t: Vec<u16> = format!("{}% · {:.0}°C", s.battery_pct, s.battery_temp_c)
                .encode_utf16()
                .collect();
            DrawTextW(hdc, &mut t, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }

        // Compact CPU usage + temperature pill (Row 2 right)
        if let (Some(cr), Some(ref s)) = (data.cpu_rect, &data.last_stats) {
            let cpu_t = s.cpu_temp_c.unwrap_or(0.0);
            let (bg_c, bd_c, fg_c) = if cpu_t >= 80.0 {
                (rgb(64, 24, 30), rgb(138, 46, 56), rgb(252, 165, 165))
            } else if cpu_t >= 70.0 {
                (rgb(60, 44, 20), rgb(132, 94, 34), rgb(253, 224, 71))
            } else {
                (rgb(28, 27, 42), rgb(48, 46, 70), rgb(210, 196, 255))
            };
            draw_pill(hdc, cr, 10, bg_c, bd_c);
            SetTextColor(hdc, fg_c);

            SelectObject(hdc, sm_icon_font);
            let mut ir = RECT {
                left: cr.left + 8,
                top: cr.top,
                right: cr.left + 26,
                bottom: cr.bottom,
            };
            let mut g: Vec<u16> = GLYPH_CPU.encode_utf16().collect();
            DrawTextW(hdc, &mut g, &mut ir, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

            SelectObject(hdc, sm_text_font);
            let mut tr = RECT {
                left: cr.left + 24,
                top: cr.top,
                right: cr.right - 6,
                bottom: cr.bottom,
            };
            let label = match (s.cpu_pct, s.cpu_temp_c) {
                (Some(p), Some(t)) => format!("CPU {}% · {:.0}°C", p, t),
                (Some(p), None) => format!("CPU {}%", p),
                (None, Some(t)) => format!("CPU {:.0}°C", t),
                (None, None) => "CPU —".into(),
            };
            let mut t: Vec<u16> = label.encode_utf16().collect();
            DrawTextW(hdc, &mut t, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }

        let _ = DeleteObject(sm_icon_font);
        let _ = DeleteObject(sm_text_font);
    }

    SelectObject(hdc, old_font);
    let _ = DeleteObject(icon_font);
    let _ = DeleteObject(text_font);

    let _ = BitBlt(hdc_win, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_bmp);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(hdc);

    let _ = EndPaint(hwnd, &ps);
}
