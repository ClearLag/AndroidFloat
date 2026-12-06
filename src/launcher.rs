use crate::adb::{AdbDevice, AdbService, AndroidAppItem};
use crate::config::{self, AppConfig};
use crate::dialogs;
use crate::icons::IconService;
use crate::session::SessionManager;
use crate::win32_util::to_wide;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, SetWindowRgn,
    StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowTextW, IsWindowVisible,
    LoadCursorW, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TrackPopupMenu, TranslateMessage, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, EN_CHANGE,
    ES_AUTOHSCROLL, GWLP_USERDATA, HICON, HWND_TOPMOST, IDC_ARROW, IMAGE_ICON, LR_LOADFROMFILE,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SPI_GETWORKAREA, SWP_NOSIZE, SW_HIDE,
    SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETFONT,
    WM_USER, WNDCLASSW, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const WM_TRAY: u32 = WM_USER + 1;
const WM_REFRESH_DONE: u32 = WM_APP + 10;
const WM_STATUS_UPDATE: u32 = WM_APP + 11;
const WM_ICON_LOADED: u32 = WM_APP + 12;

const HOTKEY_LAUNCHER: i32 = 9001;
const ID_SEARCH_EDIT: usize = 2001;

const MENU_OPEN: usize = 3001;
const MENU_MIRROR: usize = 3002;
const MENU_AUTOSTART: usize = 3003;
const MENU_CLOSE_ALL: usize = 3004;
const MENU_EXIT: usize = 3005;

const WIN_W: i32 = 436;
const WIN_H: i32 = 576;
const ROW_H: i32 = 48;

const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

struct CachedBitmap {
    w: i32,
    h: i32,
    bgra: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopBtn {
    Close,
    WifiToggle,
    PairWifi,
    MirrorMain,
    Quality,
    Refresh,
}

struct HitTopBtn {
    id: TopBtn,
    rect: RECT,
    label: String,
    accent: bool,
}

struct SharedRefresh {
    devices: Vec<AdbDevice>,
    apps: Vec<AndroidAppItem>,
    status: String,
}

struct LauncherState {
    config: Arc<Mutex<AppConfig>>,
    adb: AdbService,
    icons: Arc<IconService>,
    mgr: Arc<SessionManager>,
    app_ico: PathBuf,
    hwnd: HWND,
    search_hwnd: HWND,
    edit_bg_brush: HBRUSH,
    devices: Vec<AdbDevice>,
    active_serial: String,
    all_apps: Vec<AndroidAppItem>,
    filtered_indices: Vec<usize>,
    pinned_indices: Vec<usize>,
    search_query: String,
    scroll_y: i32,
    hover_row: Option<usize>,
    hover_top: Option<usize>,
    status_text: String,
    top_buttons: Vec<HitTopBtn>,
    pinned_rects: Vec<(usize, RECT)>,
    icon_cache: HashMap<String, CachedBitmap>,
    pending_refresh: Arc<Mutex<Option<SharedRefresh>>>,
    pending_status: Arc<Mutex<Option<String>>>,
    list_top: i32,
    list_bottom: i32,
}

impl LauncherState {
    fn active_device(&self) -> Option<&AdbDevice> {
        self.devices
            .iter()
            .find(|d| d.serial == self.active_serial)
            .or_else(|| self.devices.first())
    }

    fn rebuild_filter(&mut self) {
        let q = self.search_query.trim().to_lowercase();
        self.filtered_indices.clear();
        self.pinned_indices.clear();
        for (i, app) in self.all_apps.iter().enumerate() {
            if app.is_pinned {
                self.pinned_indices.push(i);
            }
            if q.is_empty()
                || app.name.to_lowercase().contains(&q)
                || app.package_name.to_lowercase().contains(&q)
            {
                self.filtered_indices.push(i);
            }
        }
        self.scroll_y = 0;
        self.rebuild_layout();
    }

    fn rebuild_layout(&mut self) {
        self.top_buttons.clear();
        self.top_buttons.push(HitTopBtn {
            id: TopBtn::Close,
            rect: RECT {
                left: WIN_W - 38,
                top: 10,
                right: WIN_W - 12,
                bottom: 34,
            },
            label: "✕".into(),
            accent: false,
        });

        let has_usb = self.devices.iter().any(|d| !d.is_wifi());
        let has_wifi = self.devices.iter().any(|d| d.is_wifi());
        let active_is_wifi = self.active_device().map(|d| d.is_wifi()).unwrap_or(false);

        let (wifi_label, wifi_accent) = if active_is_wifi && has_usb {
            ("🔌 Ke USB", false)
        } else if active_is_wifi {
            ("📶 Wi-Fi Aktif", true)
        } else if has_usb {
            ("📶 Ke Wi-Fi", true)
        } else if has_wifi {
            ("📶 Wi-Fi", true)
        } else {
            ("📶 Wi-Fi", false)
        };

        let mut x = 14;
        let y = 46;
        let h = 28;
        let mut add = |id: TopBtn, w: i32, label: &str, accent: bool| {
            self.top_buttons.push(HitTopBtn {
                id,
                rect: RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                label: label.to_string(),
                accent,
            });
            x += w + 6;
        };

        add(TopBtn::WifiToggle, 96, wifi_label, wifi_accent);
        add(TopBtn::PairWifi, 82, "🔗 Pair", false);
        add(TopBtn::MirrorMain, 88, "📱 Layar HP", false);
        let q_label = self.config.lock().unwrap().stream_quality.label();
        add(TopBtn::Quality, 90, q_label, false);
        add(TopBtn::Refresh, 28, "↻", false);

        // Pinned chips row (shown when search is empty and there are pinned apps)
        self.pinned_rects.clear();
        if self.search_query.trim().is_empty() && !self.pinned_indices.is_empty() {
            let mut px = 14;
            let py = 122;
            for &idx in self.pinned_indices.iter().take(4) {
                let name = &self.all_apps[idx].name;
                let short = if name.chars().count() > 11 {
                    format!("{}…", name.chars().take(10).collect::<String>())
                } else {
                    name.clone()
                };
                let chip_w = (short.len() as i32 * 7 + 24).clamp(68, 102);
                if px + chip_w > WIN_W - 14 {
                    break;
                }
                self.pinned_rects.push((
                    idx,
                    RECT {
                        left: px,
                        top: py,
                        right: px + chip_w,
                        bottom: py + 28,
                    },
                ));
                px += chip_w + 6;
            }
            self.list_top = 160;
        } else {
            self.list_top = 124;
        }
        self.list_bottom = WIN_H - 30;
    }

    fn load_icon_bitmap(&mut self, pkg: &str) {
        if self.icon_cache.contains_key(pkg) {
            return;
        }
        let (png_path, _) = self.icons.cached_paths(pkg);
        if png_path.exists() {
            if let Ok(img) = image::open(&png_path) {
                let rgba = img.resize_exact(32, 32, image::imageops::FilterType::Triangle).to_rgba8();
                let (w, h) = rgba.dimensions();
                let mut bgra = Vec::with_capacity((w * h * 4) as usize);
                for px in rgba.chunks_exact(4) {
                    // Premultiply over dark card background (26, 29, 36)
                    let a = px[3] as f32 / 255.0;
                    let r = (px[0] as f32 * a + 26.0 * (1.0 - a)) as u8;
                    let g = (px[1] as f32 * a + 29.0 * (1.0 - a)) as u8;
                    let b = (px[2] as f32 * a + 36.0 * (1.0 - a)) as u8;
                    bgra.push(b);
                    bgra.push(g);
                    bgra.push(r);
                    bgra.push(255);
                }
                self.icon_cache.insert(
                    pkg.to_string(),
                    CachedBitmap {
                        w: w as i32,
                        h: h as i32,
                        bgra,
                    },
                );
            }
        }
    }
}

pub fn run_app(
    config: Arc<Mutex<AppConfig>>,
    adb: AdbService,
    icons: Arc<IconService>,
    mgr: Arc<SessionManager>,
    app_ico: PathBuf,
    start_minimized: bool,
) {
    let class_name = to_wide("AndroidFloatLauncherClass");
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(launcher_wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let mut state = Box::new(LauncherState {
            config,
            adb,
            icons,
            mgr,
            app_ico,
            hwnd: HWND::default(),
            search_hwnd: HWND::default(),
            edit_bg_brush: CreateSolidBrush(rgb(26, 29, 36)),
            devices: Vec::new(),
            active_serial: String::new(),
            all_apps: Vec::new(),
            filtered_indices: Vec::new(),
            pinned_indices: Vec::new(),
            search_query: String::new(),
            scroll_y: 0,
            hover_row: None,
            hover_top: None,
            status_text: "Mengecek perangkat Android...".into(),
            top_buttons: Vec::new(),
            pinned_rects: Vec::new(),
            icon_cache: HashMap::new(),
            pending_refresh: Arc::new(Mutex::new(None)),
            pending_status: Arc::new(Mutex::new(None)),
            list_top: 124,
            list_bottom: WIN_H - 30,
        });
        state.rebuild_layout();

        let (px, py) = compute_popup_pos();
        let raw_ptr = Box::into_raw(state);
        let title = to_wide("AndroidFloat");
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            px,
            py,
            WIN_W,
            WIN_H,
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

        let rgn = CreateRoundRectRgn(0, 0, WIN_W + 1, WIN_H + 1, 24, 24);
        let _ = SetWindowRgn(hwnd, rgn, true);

        let st = &mut *raw_ptr;
        st.hwnd = hwnd;

        // Register global hotkey Ctrl + Alt + A
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_LAUNCHER,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            b'A' as u32,
        );

        // Add System Tray icon
        add_tray_icon(hwnd, &st.app_ico);

        if !start_minimized {
            show_launcher(hwnd, st);
        }

        // Initial device scan + Auto-Reconnect Wi-Fi
        trigger_refresh(st, true);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            // Handle Enter key in search box to launch top app
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x0D && msg.hwnd == st.search_hwnd {
                if let Some(&idx) = st.filtered_indices.first() {
                    let app = st.all_apps[idx].clone();
                    let ser = st.active_serial.clone();
                    if !ser.is_empty() {
                        st.mgr.launch_app(&ser, app, false);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x1B && IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        let _ = UnregisterHotKey(hwnd, HOTKEY_LAUNCHER);
    }
}

fn compute_popup_pos() -> (i32, i32) {
    unsafe {
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            Default::default(),
        );
        let x = (work.right - WIN_W - 14).max(work.left + 10);
        let y = (work.bottom - WIN_H - 12).max(work.top + 10);
        (x, y)
    }
}

unsafe fn show_launcher(hwnd: HWND, st: &mut LauncherState) {
    let (px, py) = compute_popup_pos();
    let _ = SetWindowPos(hwnd, HWND_TOPMOST, px, py, 0, 0, SWP_NOSIZE);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    if !st.search_hwnd.0.is_null() {
        let _ = SetFocus(st.search_hwnd);
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn add_tray_icon(hwnd: HWND, ico_path: &PathBuf) {
    let wide = to_wide(&ico_path.to_string_lossy());
    let icon = LoadImageW(
        None,
        PCWSTR(wide.as_ptr()),
        IMAGE_ICON,
        16,
        16,
        LR_LOADFROMFILE,
    )
    .map(|h| HICON(h.0))
    .unwrap_or_default();

    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    let tip = to_wide("AndroidFloat — Ctrl+Alt+A");
    let copy_len = tip.len().min(nid.szTip.len());
    nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

fn trigger_refresh(st: &LauncherState, allow_auto_reconnect: bool) {
    let adb = st.adb.clone();
    let cfg_arc = Arc::clone(&st.config);
    let pending = Arc::clone(&st.pending_refresh);
    let hwnd_raw = st.hwnd.0 as usize;
    let icons = Arc::clone(&st.icons);

    std::thread::spawn(move || {
        let mut devices = adb.get_devices();

        // Feature #1: Auto-Reconnect Wi-Fi if no device connected yet
        if devices.is_empty() && allow_auto_reconnect {
            let last_ep = cfg_arc.lock().unwrap().last_wifi_endpoint.clone();
            if !last_ep.is_empty() {
                if adb.connect_wifi(&last_ep).is_ok() {
                    devices = adb.get_devices();
                }
            }
        }

        let (apps, status) = if let Some(dev) = devices.first() {
            let pinned = cfg_arc.lock().unwrap().pinned_packages.clone();
            let list = adb.get_installed_apps(&dev.serial, &pinned);
            let st_txt = format!("{} • {} app", dev.display_name(), list.len());
            (list, st_txt)
        } else {
            (
                Vec::new(),
                "Belum ada HP kebaca. Colok USB atau klik 🔗 Pair Wi-Fi.".into(),
            )
        };

        // Pre-fetch icons for pinned & top 16 user apps in background
        let icon_pkgs: Vec<String> = apps.iter().take(20).map(|a| a.package_name.clone()).collect();

        {
            let mut guard = pending.lock().unwrap();
            *guard = Some(SharedRefresh {
                devices,
                apps,
                status,
            });
        }
        unsafe {
            let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_REFRESH_DONE, WPARAM(0), LPARAM(0));
        }

        // Background icon downloader
        for pkg in icon_pkgs {
            let (png, _) = icons.ensure_icon(&pkg);
            if png.is_some() {
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_ICON_LOADED, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

fn post_status(st: &LauncherState, msg: String) {
    {
        let mut g = st.pending_status.lock().unwrap();
        *g = Some(msg);
    }
    unsafe {
        let _ = PostMessageW(st.hwnd, WM_STATUS_UPDATE, WPARAM(0), LPARAM(0));
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    if let Ok(menu) = CreatePopupMenu() {
        let autostart = config::is_autostart_enabled();
        let m1 = to_wide("Buka Launcher (Ctrl + Alt + A)");
        let m2 = to_wide("Mirror Layar Utama HP");
        let m3 = to_wide("Mulai Otomatis bareng Windows");
        let m4 = to_wide("Tutup Semua App Melayang");
        let m5 = to_wide("Keluar");

        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, PCWSTR(m1.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, MENU_MIRROR, PCWSTR(m2.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING | if autostart { MF_CHECKED } else { MF_UNCHECKED },
            MENU_AUTOSTART,
            PCWSTR(m3.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, MENU_CLOSE_ALL, PCWSTR(m4.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, PCWSTR(m5.as_ptr()));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_BOTTOMALIGN | TPM_LEFTALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

unsafe extern "system" fn launcher_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let st = &mut *(cs.lpCreateParams as *mut LauncherState);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);

            // Create native dark search input box
            let cls = to_wide("EDIT");
            let edit = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                24,
                90,
                WIN_W - 48,
                22,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_SEARCH_EDIT as *mut _),
                None,
                None,
            )
            .unwrap_or_default();

            let face = to_wide("Segoe UI");
            let font = CreateFontW(
                16,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                0,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                PCWSTR(face.as_ptr()),
            );
            SendMessageW(edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            st.search_hwnd = edit;
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &*ptr;
                let hdc = HDC(wparam.0 as *mut _);
                SetTextColor(hdc, rgb(243, 244, 246));
                SetBkColor(hdc, rgb(26, 29, 36));
                return LRESULT(st.edit_bg_brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_LAUNCHER {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    if IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    } else {
                        show_launcher(hwnd, st);
                        trigger_refresh(st, true);
                    }
                }
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 == PBT_APMRESUMEAUTOMATIC {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
                if !ptr.is_null() {
                    let st = &*ptr;
                    trigger_refresh(st, true);
                }
            }
            LRESULT(1)
        }
        WM_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    if IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    } else {
                        show_launcher(hwnd, st);
                        trigger_refresh(st, true);
                    }
                }
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if ptr.is_null() {
                return LRESULT(0);
            }
            let st = &mut *ptr;
            let id = wparam.0 & 0xFFFF;
            let code = (wparam.0 >> 16) & 0xFFFF;

            if id == ID_SEARCH_EDIT && code == EN_CHANGE as usize {
                let mut buf = [0u16; 128];
                let len = GetWindowTextW(st.search_hwnd, &mut buf);
                st.search_query = String::from_utf16_lossy(&buf[..len as usize]);
                st.rebuild_filter();
                let _ = InvalidateRect(hwnd, None, false);
            } else if id == MENU_OPEN {
                show_launcher(hwnd, st);
                trigger_refresh(st, true);
            } else if id == MENU_MIRROR {
                if !st.active_serial.is_empty() {
                    st.mgr.launch_mirror_main(&st.active_serial);
                } else {
                    show_launcher(hwnd, st);
                    st.status_text = "Belum ada HP yang konek buat mirror layar.".into();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if id == MENU_AUTOSTART {
                let cur = config::is_autostart_enabled();
                let _ = config::set_autostart_enabled(!cur);
            } else if id == MENU_CLOSE_ALL {
                st.mgr.close_all();
            } else if id == MENU_EXIT {
                st.mgr.close_all();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_REFRESH_DONE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                let data = st.pending_refresh.lock().unwrap().take();
                if let Some(d) = data {
                    st.devices = d.devices;
                    if st.active_serial.is_empty()
                        || !st.devices.iter().any(|dev| dev.serial == st.active_serial)
                    {
                        let prefer_wifi = st.config.lock().unwrap().prefer_wifi;
                        st.active_serial = st
                            .devices
                            .iter()
                            .find(|dev| dev.is_wifi() == prefer_wifi)
                            .or_else(|| st.devices.first())
                            .map(|dev| dev.serial.clone())
                            .unwrap_or_default();
                    }
                    st.all_apps = d.apps;
                    st.status_text = d.status;
                    for i in 0..st.all_apps.len().min(30) {
                        let pkg = st.all_apps[i].package_name.clone();
                        st.load_icon_bitmap(&pkg);
                    }
                    st.rebuild_filter();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_ICON_LOADED => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                for i in 0..st.all_apps.len().min(30) {
                    let pkg = st.all_apps[i].package_name.clone();
                    st.load_icon_bitmap(&pkg);
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_STATUS_UPDATE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                if let Some(msg_txt) = st.pending_status.lock().unwrap().take() {
                    st.status_text = msg_txt;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                let delta = ((wparam.0 >> 16) as u16) as i16 as i32;
                let total_h = st.filtered_indices.len() as i32 * ROW_H;
                let view_h = st.list_bottom - st.list_top;
                let max_scroll = (total_h - view_h).max(0);
                st.scroll_y = (st.scroll_y - delta / 2).clamp(0, max_scroll);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let new_top = st.top_buttons.iter().position(|b| pt_in(b.rect, x, y));
                let new_row = if y >= st.list_top && y < st.list_bottom {
                    let idx = ((y - st.list_top + st.scroll_y) / ROW_H) as usize;
                    if idx < st.filtered_indices.len() {
                        Some(idx)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if new_top != st.hover_top || new_row != st.hover_row {
                    st.hover_top = new_top;
                    st.hover_row = new_row;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                handle_launcher_click(hwnd, st, x, y);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                paint_launcher(hwnd, st);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                let _ = DeleteObject(st.edit_bg_brush);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn pt_in(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe fn handle_launcher_click(hwnd: HWND, st: &mut LauncherState, x: i32, y: i32) {
    // 1. Top action buttons
    if let Some(idx) = st.top_buttons.iter().position(|b| pt_in(b.rect, x, y)) {
        let id = st.top_buttons[idx].id;
        match id {
            TopBtn::Close => {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            TopBtn::Refresh => {
                st.status_text = "Memindai ulang HP & daftar app...".into();
                let _ = InvalidateRect(hwnd, None, false);
                trigger_refresh(st, true);
            }
            TopBtn::Quality => {
                {
                    let mut cfg = st.config.lock().unwrap();
                    cfg.stream_quality = cfg.stream_quality.next();
                    st.status_text = format!("Kualitas stream diubah ke: {}", cfg.stream_quality.label());
                    cfg.save();
                }
                st.rebuild_layout();
                let _ = InvalidateRect(hwnd, None, false);
            }
            TopBtn::MirrorMain => {
                if !st.active_serial.is_empty() {
                    st.mgr.launch_mirror_main(&st.active_serial);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    st.status_text = "Belum ada HP yang konek.".into();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            TopBtn::PairWifi => {
                let res = dialogs::show_wifi_pair_dialog(hwnd, st.adb.clone());
                if let Some(ep) = res.connected_endpoint {
                    {
                        let mut cfg = st.config.lock().unwrap();
                        cfg.last_wifi_endpoint = ep.clone();
                        cfg.prefer_wifi = true;
                        cfg.save();
                    }
                    st.active_serial = ep;
                    trigger_refresh(st, false);
                } else {
                    trigger_refresh(st, true);
                }
            }
            TopBtn::WifiToggle => {
                let usb_dev = st.devices.iter().find(|d| !d.is_wifi()).cloned();
                let active_is_wifi = st.active_device().map(|d| d.is_wifi()).unwrap_or(false);

                if active_is_wifi {
                    if let Some(usb) = usb_dev {
                        st.active_serial = usb.serial;
                        {
                            let mut cfg = st.config.lock().unwrap();
                            cfg.prefer_wifi = false;
                            cfg.save();
                        }
                        st.status_text = "Pindah ke mode USB!".into();
                        st.rebuild_layout();
                        let _ = InvalidateRect(hwnd, None, false);
                    } else {
                        st.status_text = "Wi-Fi udah aktif & siap pakai!".into();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else if let Some(usb) = usb_dev {
                    st.status_text = "Mengaktifkan Wireless ADB lewat wlan0...".into();
                    let _ = InvalidateRect(hwnd, None, false);
                    let adb = st.adb.clone();
                    let cfg_arc = Arc::clone(&st.config);
                    let pending_st = Arc::clone(&st.pending_status);
                    let hwnd_raw = hwnd.0 as usize;
                    let pending_ref = Arc::clone(&st.pending_refresh);
                    let icons = Arc::clone(&st.icons);
                    std::thread::spawn(move || match adb.enable_wifi_from_usb(&usb.serial) {
                        Ok(ep) => {
                            {
                                let mut cfg = cfg_arc.lock().unwrap();
                                cfg.last_wifi_endpoint = ep.clone();
                                cfg.prefer_wifi = true;
                                cfg.save();
                            }
                            let devs = adb.get_devices();
                            let pinned = cfg_arc.lock().unwrap().pinned_packages.clone();
                            let apps = adb.get_installed_apps(&ep, &pinned);
                            *pending_ref.lock().unwrap() = Some(SharedRefresh {
                                devices: devs,
                                apps,
                                status: format!("Konek Wi-Fi {ep}! Kabel USB boleh dicabut."),
                            });
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_REFRESH_DONE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                            let _ = icons;
                        }
                        Err(e) => {
                            *pending_st.lock().unwrap() = Some(e);
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_STATUS_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    });
                } else {
                    // Try reconnecting last Wi-Fi endpoint
                    let ep = st.config.lock().unwrap().last_wifi_endpoint.clone();
                    if !ep.is_empty() {
                        st.status_text = format!("Menyambung ke {ep}...");
                        let _ = InvalidateRect(hwnd, None, false);
                        trigger_refresh(st, true);
                    } else {
                        st.status_text = "Colok USB dulu atau klik 🔗 Pair Wi-Fi.".into();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
        }
        return;
    }

    // 2. Pinned favorite chips
    for &(app_idx, rect) in &st.pinned_rects {
        if pt_in(rect, x, y) {
            if !st.active_serial.is_empty() {
                let app = st.all_apps[app_idx].clone();
                st.mgr.launch_app(&st.active_serial, app, false);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return;
        }
    }

    // 3. App list rows
    if y >= st.list_top && y < st.list_bottom {
        let vis_idx = ((y - st.list_top + st.scroll_y) / ROW_H) as usize;
        if vis_idx >= st.filtered_indices.len() {
            return;
        }
        let app_idx = st.filtered_indices[vis_idx];
        let app = st.all_apps[app_idx].clone();

        // Right-side action buttons on each row: [★] [⚙] [↗]
        let btn_shortcut_l = WIN_W - 42;
        let btn_settings_l = WIN_W - 72;
        let btn_pin_l = WIN_W - 102;

        if x >= btn_shortcut_l && x <= WIN_W - 14 {
            let (_, ico) = st.icons.ensure_icon(&app.package_name);
            match st
                .adb
                .create_desktop_shortcut(&app.name, &app.package_name, ico.as_deref())
            {
                Ok(_) => post_status(st, format!("Shortcut Desktop '{}' dibuat!", app.name)),
                Err(e) => post_status(st, format!("Gagal buat shortcut: {e}")),
            }
        } else if x >= btn_settings_l && x < btn_shortcut_l {
            let prof = {
                let mut cfg = st.config.lock().unwrap();
                cfg.get_or_create_profile(&app.package_name).clone()
            };
            if let Some(updated) = dialogs::show_app_settings_dialog(hwnd, &app.name, prof) {
                let mut cfg = st.config.lock().unwrap();
                cfg.profiles.insert(app.package_name.clone(), updated);
                cfg.save();
                st.status_text = format!("Setelan '{}' disimpan.", app.name);
                let _ = InvalidateRect(hwnd, None, false);
            }
        } else if x >= btn_pin_l && x < btn_settings_l {
            let now_pinned = !st.all_apps[app_idx].is_pinned;
            st.all_apps[app_idx].is_pinned = now_pinned;
            {
                let mut cfg = st.config.lock().unwrap();
                if now_pinned {
                    if !cfg.pinned_packages.contains(&app.package_name) {
                        cfg.pinned_packages.push(app.package_name.clone());
                    }
                } else {
                    cfg.pinned_packages.retain(|p| p != &app.package_name);
                }
                cfg.save();
            }
            st.rebuild_filter();
            let _ = InvalidateRect(hwnd, None, false);
        } else if !st.active_serial.is_empty() {
            st.mgr.launch_app(&st.active_serial, app, false);
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe fn paint_launcher(hwnd: HWND, st: &mut LauncherState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);

    // Double-buffered painting to eliminate flicker
    let mem_dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, WIN_W, WIN_H);
    let old_bmp = SelectObject(mem_dc, bmp);

    // Main dark background
    let bg = CreateSolidBrush(rgb(17, 19, 24));
    let full = RECT {
        left: 0,
        top: 0,
        right: WIN_W,
        bottom: WIN_H,
    };
    FillRect(mem_dc, &full, bg);

    // Outer border
    let border_pen = CreatePen(PS_SOLID, 1, rgb(48, 54, 68));
    let op = SelectObject(mem_dc, border_pen);
    let ob = SelectObject(mem_dc, bg);
    let _ = RoundRect(mem_dc, 0, 0, WIN_W, WIN_H, 24, 24);
    SelectObject(mem_dc, op);
    SelectObject(mem_dc, ob);
    let _ = DeleteObject(border_pen);
    let _ = DeleteObject(bg);

    let font_title = make_font("Segoe UI", 18, FW_BOLD.0 as i32);
    let font_sm = make_font("Segoe UI", 13, FW_SEMIBOLD.0 as i32);
    let font_row = make_font("Segoe UI", 15, FW_SEMIBOLD.0 as i32);
    let font_sub = make_font("Segoe UI", 12, FW_NORMAL.0 as i32);
    let font_sym = make_font("Segoe UI Symbol", 14, FW_NORMAL.0 as i32);

    SetBkMode(mem_dc, TRANSPARENT);

    // Header title
    let old_f = SelectObject(mem_dc, font_title);
    SetTextColor(mem_dc, rgb(243, 244, 246));
    let mut r_title = RECT {
        left: 16,
        top: 10,
        right: 170,
        bottom: 36,
    };
    let mut t_title: Vec<u16> = "AndroidFloat".encode_utf16().collect();
    DrawTextW(mem_dc, &mut t_title, &mut r_title, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

    // Device status badge next to title
    SelectObject(mem_dc, font_sub);
    let dev_badge = st
        .active_device()
        .map(|d| d.display_name())
        .unwrap_or_else(|| "Offline".into());
    SetTextColor(
        mem_dc,
        if st.active_device().is_some() {
            rgb(52, 211, 153)
        } else {
            rgb(156, 163, 175)
        },
    );
    let mut r_dev = RECT {
        left: 136,
        top: 12,
        right: WIN_W - 44,
        bottom: 34,
    };
    let mut t_dev: Vec<u16> = dev_badge.encode_utf16().collect();
    DrawTextW(mem_dc, &mut t_dev, &mut r_dev, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    // Top action buttons
    SelectObject(mem_dc, font_sm);
    for (i, b) in st.top_buttons.iter().enumerate() {
        let hovered = st.hover_top == Some(i);
        let fill_col = if b.accent {
            if hovered { rgb(22, 163, 120) } else { rgb(18, 125, 92) }
        } else if hovered {
            rgb(44, 50, 64)
        } else {
            rgb(28, 32, 42)
        };
        draw_round_box(mem_dc, b.rect, fill_col, rgb(52, 60, 76), 10);
        SetTextColor(mem_dc, rgb(243, 244, 246));
        let mut r = b.rect;
        let mut txt: Vec<u16> = b.label.encode_utf16().collect();
        DrawTextW(mem_dc, &mut txt, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }

    // Search box rounded container
    draw_round_box(
        mem_dc,
        RECT {
            left: 14,
            top: 84,
            right: WIN_W - 14,
            bottom: 116,
        },
        rgb(26, 29, 36),
        rgb(55, 63, 80),
        12,
    );

    // Pinned favorite chips
    if !st.pinned_rects.is_empty() {
        SelectObject(mem_dc, font_sm);
        for &(idx, rect) in &st.pinned_rects {
            draw_round_box(mem_dc, rect, rgb(26, 34, 46), rgb(45, 74, 92), 12);
            SetTextColor(mem_dc, rgb(226, 232, 240));
            let mut r = rect;
            let mut txt: Vec<u16> = format!("★ {}", st.all_apps[idx].name).encode_utf16().collect();
            DrawTextW(mem_dc, &mut txt, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
    }

    // App list rows (clipped inside [list_top..list_bottom])
    let start_idx = (st.scroll_y / ROW_H).max(0) as usize;
    let visible_count = ((st.list_bottom - st.list_top) / ROW_H + 2) as usize;
    let end_idx = (start_idx + visible_count).min(st.filtered_indices.len());

    for vis in start_idx..end_idx {
        let app_idx = st.filtered_indices[vis];
        let y = st.list_top + (vis as i32 * ROW_H) - st.scroll_y;
        if y + ROW_H < st.list_top || y > st.list_bottom {
            continue;
        }
        let row_rect = RECT {
            left: 14,
            top: y + 2,
            right: WIN_W - 14,
            bottom: y + ROW_H - 2,
        };
        let is_hover = st.hover_row == Some(vis);
        draw_round_box(
            mem_dc,
            row_rect,
            if is_hover { rgb(34, 40, 52) } else { rgb(23, 26, 33) },
            if is_hover { rgb(66, 78, 100) } else { rgb(34, 38, 48) },
            10,
        );

        let pkg = st.all_apps[app_idx].package_name.clone();
        st.load_icon_bitmap(&pkg);
        let ix = row_rect.left + 8;
        let iy = row_rect.top + 6;
        if let Some(bmp_data) = st.icon_cache.get(&pkg) {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: bmp_data.w,
                    biHeight: -bmp_data.h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let _ = StretchDIBits(
                mem_dc,
                ix,
                iy,
                32,
                32,
                0,
                0,
                bmp_data.w,
                bmp_data.h,
                Some(bmp_data.bgra.as_ptr() as *const _),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        } else {
            // Fallback letter badge
            draw_round_box(
                mem_dc,
                RECT {
                    left: ix,
                    top: iy,
                    right: ix + 32,
                    bottom: iy + 32,
                },
                rgb(38, 46, 62),
                rgb(60, 72, 94),
                8,
            );
            SelectObject(mem_dc, font_row);
            SetTextColor(mem_dc, rgb(148, 163, 184));
            let initial = st.all_apps[app_idx]
                .name
                .chars()
                .next()
                .unwrap_or('A')
                .to_uppercase()
                .to_string();
            let mut r_init = RECT {
                left: ix,
                top: iy,
                right: ix + 32,
                bottom: iy + 32,
            };
            let mut t_init: Vec<u16> = initial.encode_utf16().collect();
            DrawTextW(mem_dc, &mut t_init, &mut r_init, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }

        // App name + package name
        SelectObject(mem_dc, font_row);
        SetTextColor(mem_dc, rgb(243, 244, 246));
        let mut r_name = RECT {
            left: ix + 40,
            top: row_rect.top + 4,
            right: WIN_W - 108,
            bottom: row_rect.top + 24,
        };
        let mut t_name: Vec<u16> = st.all_apps[app_idx].name.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_name, &mut r_name, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        SelectObject(mem_dc, font_sub);
        SetTextColor(mem_dc, rgb(125, 135, 152));
        let mut r_pkg = RECT {
            left: ix + 40,
            top: row_rect.top + 23,
            right: WIN_W - 108,
            bottom: row_rect.bottom - 3,
        };
        let mut t_pkg: Vec<u16> = st.all_apps[app_idx].package_name.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_pkg, &mut r_pkg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        // Row action icons: ★, ⚙, ↗
        SelectObject(mem_dc, font_sym);
        SetTextColor(
            mem_dc,
            if st.all_apps[app_idx].is_pinned {
                rgb(250, 204, 21)
            } else {
                rgb(120, 130, 148)
            },
        );
        let mut r_pin = RECT {
            left: WIN_W - 102,
            top: row_rect.top,
            right: WIN_W - 74,
            bottom: row_rect.bottom,
        };
        let mut t_pin: Vec<u16> = "★".encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_pin, &mut r_pin, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        SetTextColor(mem_dc, rgb(160, 170, 188));
        let mut r_set = RECT {
            left: WIN_W - 72,
            top: row_rect.top,
            right: WIN_W - 44,
            bottom: row_rect.bottom,
        };
        let mut t_set: Vec<u16> = "⚙".encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_set, &mut r_set, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        let mut r_lnk = RECT {
            left: WIN_W - 42,
            top: row_rect.top,
            right: WIN_W - 14,
            bottom: row_rect.bottom,
        };
        let mut t_lnk: Vec<u16> = "↗".encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_lnk, &mut r_lnk, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }

    // Footer status bar (covers any scrolled-past list edge cleanly)
    let foot_br = CreateSolidBrush(rgb(17, 19, 24));
    let foot_rect = RECT {
        left: 2,
        top: st.list_bottom,
        right: WIN_W - 2,
        bottom: WIN_H - 2,
    };
    FillRect(mem_dc, &foot_rect, foot_br);
    let _ = DeleteObject(foot_br);

    SelectObject(mem_dc, font_sub);
    SetTextColor(mem_dc, rgb(156, 163, 175));
    let mut r_status = RECT {
        left: 16,
        top: st.list_bottom + 2,
        right: WIN_W - 16,
        bottom: WIN_H - 6,
    };
    let mut t_status: Vec<u16> = st.status_text.encode_utf16().collect();
    DrawTextW(mem_dc, &mut t_status, &mut r_status, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    SelectObject(mem_dc, old_f);
    let _ = DeleteObject(font_title);
    let _ = DeleteObject(font_sm);
    let _ = DeleteObject(font_row);
    let _ = DeleteObject(font_sub);
    let _ = DeleteObject(font_sym);

    let _ = BitBlt(hdc, 0, 0, WIN_W, WIN_H, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(mem_dc);
    let _ = EndPaint(hwnd, &mut ps);
}

unsafe fn make_font(face: &str, height: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    let f = to_wide(face);
    CreateFontW(
        height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        PCWSTR(f.as_ptr()),
    )
}

unsafe fn draw_round_box(hdc: HDC, r: RECT, fill: COLORREF, border: COLORREF, radius: i32) {
    let br = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, border);
    let op = SelectObject(hdc, pen);
    let ob = SelectObject(hdc, br);
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, op);
    SelectObject(hdc, ob);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(br);
}
