use crate::adb::{AdbDevice, AdbService, AndroidAppItem};
use crate::config::{self, AppConfig};
use crate::dialogs;
use crate::icons::IconService;
use crate::session::SessionManager;
use crate::win32_util::to_wide;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect,
    IntersectClipRect, InvalidateRect, RestoreDC, RoundRect, SaveDC, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, SetWindowRgn, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HBRUSH, HDC, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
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
const WM_STATS_UPDATED: u32 = WM_APP + 13;

const HOTKEY_LAUNCHER: i32 = 9001;
const ID_SEARCH_EDIT: usize = 2001;

const MENU_OPEN: usize = 3001;
const MENU_MIRROR: usize = 3002;
const MENU_AUTOSTART: usize = 3003;
const MENU_CLOSE_ALL: usize = 3004;
const MENU_EXIT: usize = 3005;

const WIN_W: i32 = 436;
const WIN_H: i32 = 630;
const ROW_H: i32 = 50;

const BRAND_PNG: &[u8] = include_bytes!("../assets/brand.png");

// Native Windows 11 Segoe Fluent Icons
const GLYPH_CLOSE: &str = "\u{E8BB}";
const GLYPH_WIFI: &str = "\u{E701}";
const GLYPH_USB: &str = "\u{E88E}";
const GLYPH_LINK: &str = "\u{E71B}";
const GLYPH_PHONE: &str = "\u{E8EA}";
const GLYPH_REFRESH: &str = "\u{E72C}";
const GLYPH_STAR_FILL: &str = "\u{E735}";
const GLYPH_STAR_OUT: &str = "\u{E734}";
const GLYPH_SETTINGS: &str = "\u{E713}";
const GLYPH_SHORTCUT: &str = "\u{E8A7}";
const GLYPH_BATTERY: &str = "\u{E83F}";
const GLYPH_BATTERY_CHG: &str = "\u{E85A}";
const GLYPH_CPU: &str = "\u{E950}";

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
    glyph: &'static str,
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
    hover_pin: Option<usize>,
    status_text: String,
    top_buttons: Vec<HitTopBtn>,
    pinned_rects: Vec<(usize, RECT)>,
    icon_cache: HashMap<String, CachedBitmap>,
    brand_bmp: Option<CachedBitmap>,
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
                top: 12,
                right: WIN_W - 12,
                bottom: 36,
            },
            glyph: GLYPH_CLOSE,
            label: String::new(),
            accent: false,
        });

        let has_usb = self.devices.iter().any(|d| !d.is_wifi());
        let has_wifi = self.devices.iter().any(|d| d.is_wifi());
        let active_is_wifi = self.active_device().map(|d| d.is_wifi()).unwrap_or(false);

        let (wifi_glyph, wifi_label, wifi_accent) = if active_is_wifi && has_usb {
            (GLYPH_USB, "Ke USB", false)
        } else if active_is_wifi {
            (GLYPH_WIFI, "Wi-Fi Aktif", true)
        } else if has_usb {
            (GLYPH_WIFI, "Ke Wi-Fi", true)
        } else if has_wifi {
            (GLYPH_WIFI, "Wi-Fi", true)
        } else {
            (GLYPH_WIFI, "Wi-Fi", false)
        };

        let mut x = 14;
        let y = 48;
        let h = 28;
        let mut add = |id: TopBtn, w: i32, glyph: &'static str, label: &str, accent: bool| {
            self.top_buttons.push(HitTopBtn {
                id,
                rect: RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                glyph,
                label: label.to_string(),
                accent,
            });
            x += w + 6;
        };

        add(TopBtn::WifiToggle, 96, wifi_glyph, wifi_label, wifi_accent);
        add(TopBtn::PairWifi, 72, GLYPH_LINK, "Pair", false);
        add(TopBtn::MirrorMain, 96, GLYPH_PHONE, "Layar HP", false);
        let q_label = self.config.lock().unwrap().stream_quality.label();
        add(TopBtn::Quality, 92, "", q_label, false);
        add(TopBtn::Refresh, 28, GLYPH_REFRESH, "", false);

        // Pinned favorite app icon tiles (clean 42x42 logo rail, up to 8 apps!)
        self.pinned_rects.clear();
        if self.search_query.trim().is_empty() && !self.pinned_indices.is_empty() {
            let mut px = 14;
            let py = 164;
            let tile = 42;
            for &idx in self.pinned_indices.iter().take(8) {
                if px + tile > WIN_W - 14 {
                    break;
                }
                self.pinned_rects.push((
                    idx,
                    RECT {
                        left: px,
                        top: py,
                        right: px + tile,
                        bottom: py + tile,
                    },
                ));
                px += tile + 8;
            }
            self.list_top = 216;
        } else {
            self.list_top = 164;
        }
        self.list_bottom = WIN_H - 32;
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
            edit_bg_brush: CreateSolidBrush(rgb(28, 27, 40)),
            devices: Vec::new(),
            active_serial: String::new(),
            all_apps: Vec::new(),
            filtered_indices: Vec::new(),
            pinned_indices: Vec::new(),
            search_query: String::new(),
            scroll_y: 0,
            hover_row: None,
            hover_top: None,
            hover_pin: None,
            status_text: "Mengecek perangkat Android...".into(),
            top_buttons: Vec::new(),
            pinned_rects: Vec::new(),
            icon_cache: HashMap::new(),
            brand_bmp: decode_brand_bitmap(),
            pending_refresh: Arc::new(Mutex::new(None)),
            pending_status: Arc::new(Mutex::new(None)),
            list_top: 164,
            list_bottom: WIN_H - 32,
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

        // Start shared phone telemetry poller (1 lightweight ADB call every 8s when active)
        st.mgr.start_stats_poller(hwnd, WM_STATS_UPDATED);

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
                        hide_launcher(hwnd, st);
                    }
                }
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x1B && IsWindowVisible(hwnd).as_bool() {
                hide_launcher(hwnd, st);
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
    st.mgr.launcher_visible.store(true, Ordering::SeqCst);
    let _ = SetForegroundWindow(hwnd);
    if !st.search_hwnd.0.is_null() {
        let _ = SetFocus(st.search_hwnd);
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn hide_launcher(hwnd: HWND, st: &LauncherState) {
    let _ = ShowWindow(hwnd, SW_HIDE);
    st.mgr.launcher_visible.store(false, Ordering::SeqCst);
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
                130,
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
                SetTextColor(hdc, rgb(243, 244, 250));
                SetBkColor(hdc, rgb(28, 27, 40));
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
                    st.mgr.set_active_serial(&st.active_serial);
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
        WM_STATS_UPDATED => {
            let _ = InvalidateRect(hwnd, None, false);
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
                let new_pin = st.pinned_rects.iter().position(|&(_, r)| pt_in(r, x, y));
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
                if new_top != st.hover_top || new_pin != st.hover_pin || new_row != st.hover_row {
                    st.hover_top = new_top;
                    st.hover_pin = new_pin;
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

    // Main dark obsidian-violet background (Navio dark theme)
    let bg = CreateSolidBrush(rgb(20, 19, 28));
    let full = RECT {
        left: 0,
        top: 0,
        right: WIN_W,
        bottom: WIN_H,
    };
    FillRect(mem_dc, &full, bg);

    // Outer subtle border
    let border_pen = CreatePen(PS_SOLID, 1, rgb(48, 46, 68));
    let op = SelectObject(mem_dc, border_pen);
    let ob = SelectObject(mem_dc, bg);
    let _ = RoundRect(mem_dc, 0, 0, WIN_W, WIN_H, 24, 24);
    SelectObject(mem_dc, op);
    SelectObject(mem_dc, ob);
    let _ = DeleteObject(border_pen);
    let _ = DeleteObject(bg);

    let font_title = make_font("Segoe UI", 19, FW_BOLD.0 as i32);
    let font_sm = make_font("Segoe UI", 13, FW_SEMIBOLD.0 as i32);
    let font_row = make_font("Segoe UI", 15, FW_SEMIBOLD.0 as i32);
    let font_sub = make_font("Segoe UI", 13, FW_NORMAL.0 as i32);
    let font_ico = make_font("Segoe Fluent Icons", 14, FW_NORMAL.0 as i32);
    let font_ico_sm = make_font("Segoe Fluent Icons", 13, FW_NORMAL.0 as i32);

    SetBkMode(mem_dc, TRANSPARENT);

    // Pixel-cat brand avatar in header (26x26)
    if let Some(ref bmp_data) = st.brand_bmp {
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
            14,
            11,
            26,
            26,
            0,
            0,
            bmp_data.w,
            bmp_data.h,
            Some(bmp_data.bgra.as_ptr() as *const _),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }

    let old_f = SelectObject(mem_dc, font_title);
    SetTextColor(mem_dc, rgb(245, 243, 255));
    let mut r_title = RECT {
        left: 46,
        top: 11,
        right: 174,
        bottom: 37,
    };
    let mut t_title: Vec<u16> = "AndroidFloat".encode_utf16().collect();
    DrawTextW(mem_dc, &mut t_title, &mut r_title, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

    // Device status pill next to title
    SelectObject(mem_dc, font_sub);
    let dev_badge = st
        .active_device()
        .map(|d| d.display_name())
        .unwrap_or_else(|| "Offline".into());
    let online = st.active_device().is_some();
    draw_round_box(
        mem_dc,
        RECT {
            left: 166,
            top: 13,
            right: WIN_W - 46,
            bottom: 35,
        },
        if online { rgb(28, 27, 44) } else { rgb(26, 25, 36) },
        if online { rgb(66, 54, 112) } else { rgb(46, 44, 62) },
        10,
    );
    SetTextColor(
        mem_dc,
        if online {
            rgb(206, 192, 255)
        } else {
            rgb(152, 148, 178)
        },
    );
    let mut r_dev = RECT {
        left: 174,
        top: 13,
        right: WIN_W - 52,
        bottom: 35,
    };
    let mut t_dev: Vec<u16> = dev_badge.encode_utf16().collect();
    DrawTextW(mem_dc, &mut t_dev, &mut r_dev, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    // Top action buttons with native Fluent Icons
    for (i, b) in st.top_buttons.iter().enumerate() {
        let hovered = st.hover_top == Some(i);
        let (fill_col, border_col) = if b.accent {
            if hovered {
                (rgb(139, 92, 246), rgb(167, 139, 250))
            } else {
                (rgb(124, 58, 237), rgb(139, 92, 246))
            }
        } else if hovered {
            (rgb(40, 38, 58), rgb(68, 64, 98))
        } else {
            (rgb(28, 27, 40), rgb(46, 44, 66))
        };
        draw_round_box(mem_dc, b.rect, fill_col, border_col, 10);
        SetTextColor(mem_dc, rgb(245, 243, 255));

        if !b.glyph.is_empty() && !b.label.is_empty() {
            SelectObject(mem_dc, font_ico_sm);
            let mut gr = RECT {
                left: b.rect.left + 6,
                top: b.rect.top,
                right: b.rect.left + 22,
                bottom: b.rect.bottom,
            };
            let mut g: Vec<u16> = b.glyph.encode_utf16().collect();
            DrawTextW(mem_dc, &mut g, &mut gr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

            SelectObject(mem_dc, font_sm);
            let mut tr = RECT {
                left: b.rect.left + 21,
                top: b.rect.top,
                right: b.rect.right - 5,
                bottom: b.rect.bottom,
            };
            let mut txt: Vec<u16> = b.label.encode_utf16().collect();
            DrawTextW(mem_dc, &mut txt, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else if !b.glyph.is_empty() {
            SelectObject(mem_dc, font_ico_sm);
            let mut r = b.rect;
            let mut g: Vec<u16> = b.glyph.encode_utf16().collect();
            DrawTextW(mem_dc, &mut g, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else {
            SelectObject(mem_dc, font_sm);
            let mut r = b.rect;
            let mut txt: Vec<u16> = b.label.encode_utf16().collect();
            DrawTextW(mem_dc, &mut txt, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
    }

    // Modern Violet-Tinted Telemetry Card (Battery, CPU, RAM + RAM bar)
    let stats_box = RECT {
        left: 14,
        top: 83,
        right: WIN_W - 14,
        bottom: 119,
    };
    draw_round_box(mem_dc, stats_box, rgb(28, 25, 46), rgb(64, 52, 108), 12);
    let stats_opt = st.mgr.phone_stats.lock().unwrap().clone();
    if let Some(s) = stats_opt {
        let content_bottom = stats_box.bottom - 5;

        // 1. Battery + temp
        let bat_col = if s.battery_temp_c >= 44.0 || s.battery_pct <= 15 {
            rgb(252, 165, 165)
        } else if s.battery_temp_c >= 40.0 || s.battery_pct <= 20 {
            rgb(253, 224, 71)
        } else if s.charging {
            rgb(52, 211, 153)
        } else {
            rgb(240, 238, 252)
        };
        SetTextColor(mem_dc, bat_col);
        SelectObject(mem_dc, font_ico_sm);
        let mut r_bi = RECT {
            left: stats_box.left + 8,
            top: stats_box.top + 1,
            right: stats_box.left + 26,
            bottom: content_bottom,
        };
        let mut t_bi: Vec<u16> = (if s.charging { GLYPH_BATTERY_CHG } else { GLYPH_BATTERY })
            .encode_utf16()
            .collect();
        DrawTextW(mem_dc, &mut t_bi, &mut r_bi, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        SelectObject(mem_dc, font_sm);
        let mut r_bat = RECT {
            left: stats_box.left + 26,
            top: stats_box.top + 1,
            right: stats_box.left + 132,
            bottom: content_bottom,
        };
        let mut t_bat: Vec<u16> = format!("{}% · {:.1}°C", s.battery_pct, s.battery_temp_c)
            .encode_utf16()
            .collect();
        DrawTextW(mem_dc, &mut t_bat, &mut r_bat, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

        // 2. Processor icon + CPU % + temp
        let cpu_hot = s.cpu_temp_c.unwrap_or(0.0);
        let cpu_col = if cpu_hot >= 80.0 {
            rgb(252, 165, 165)
        } else if cpu_hot >= 70.0 {
            rgb(253, 224, 71)
        } else {
            rgb(206, 192, 255)
        };
        SetTextColor(mem_dc, cpu_col);
        SelectObject(mem_dc, font_ico_sm);
        let mut r_ci = RECT {
            left: stats_box.left + 136,
            top: stats_box.top + 1,
            right: stats_box.left + 154,
            bottom: content_bottom,
        };
        let mut t_ci: Vec<u16> = GLYPH_CPU.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_ci, &mut r_ci, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        SelectObject(mem_dc, font_sm);
        let cpu_txt = match (s.cpu_pct, s.cpu_temp_c) {
            (Some(p), Some(t)) => format!("{}% · {:.0}°C", p, t),
            (Some(p), None) => format!("{}%", p),
            (None, Some(t)) => format!("{:.0}°C", t),
            (None, None) => "—".into(),
        };
        let mut r_cpu = RECT {
            left: stats_box.left + 154,
            top: stats_box.top + 1,
            right: stats_box.left + 250,
            bottom: content_bottom,
        };
        let mut t_cpu: Vec<u16> = cpu_txt.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_cpu, &mut r_cpu, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

        // 3. RAM
        let ram_txt = if s.ram_total_gb > 0.1 {
            format!("RAM {:.1}/{:.0}G ({}%)", s.ram_used_gb, s.ram_total_gb, s.ram_pct)
        } else {
            "RAM —".into()
        };
        let mut r_ram = RECT {
            left: stats_box.left + 250,
            top: stats_box.top + 1,
            right: stats_box.right - 8,
            bottom: content_bottom,
        };
        SetTextColor(mem_dc, rgb(192, 188, 222));
        let mut t_ram: Vec<u16> = ram_txt.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_ram, &mut r_ram, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        // Mini violet RAM progress bar along bottom edge (Navio card touch)
        let bar_l = stats_box.left + 10;
        let bar_r = stats_box.right - 10;
        let bar_y = stats_box.bottom - 5;
        let track = RECT { left: bar_l, top: bar_y, right: bar_r, bottom: bar_y + 2 };
        let tr_br = CreateSolidBrush(rgb(48, 42, 78));
        FillRect(mem_dc, &track, tr_br);
        let _ = DeleteObject(tr_br);
        let fw = (((bar_r - bar_l) as f32) * (s.ram_pct as f32 / 100.0).clamp(0.0, 1.0)) as i32;
        if fw > 0 {
            let fill = RECT { left: bar_l, top: bar_y, right: bar_l + fw, bottom: bar_y + 2 };
            let fl_br = CreateSolidBrush(rgb(139, 92, 246));
            FillRect(mem_dc, &fill, fl_br);
            let _ = DeleteObject(fl_br);
        }
    } else {
        SelectObject(mem_dc, font_sub);
        let msg = if online {
            "Membaca sensor baterai, suhu, CPU & RAM HP..."
        } else {
            "HP offline — sambungkan USB atau Wi-Fi untuk pantau baterai & suhu"
        };
        SetTextColor(mem_dc, rgb(134, 130, 162));
        let mut r_msg = stats_box;
        let mut t_msg: Vec<u16> = msg.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_msg, &mut r_msg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }

    // Search box rounded container
    draw_round_box(
        mem_dc,
        RECT {
            left: 14,
            top: 125,
            right: WIN_W - 14,
            bottom: 157,
        },
        rgb(28, 27, 40),
        rgb(52, 49, 74),
        12,
    );

    // Pinned favorite app icon tiles (app logos instead of text chips!)
    if !st.pinned_rects.is_empty() {
        for pi in 0..st.pinned_rects.len() {
            let (idx, rect) = st.pinned_rects[pi];
            let is_hov = st.hover_pin == Some(pi);
            draw_round_box(
                mem_dc,
                rect,
                if is_hov { rgb(44, 40, 68) } else { rgb(28, 27, 40) },
                if is_hov { rgb(139, 92, 246) } else { rgb(48, 46, 68) },
                12,
            );
            let pkg = st.all_apps[idx].package_name.clone();
            st.load_icon_bitmap(&pkg);
            let ix = rect.left + 6;
            let iy = rect.top + 6;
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
                    30,
                    30,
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
                SelectObject(mem_dc, font_row);
                SetTextColor(mem_dc, rgb(196, 181, 253));
                let initial = st.all_apps[idx]
                    .name
                    .chars()
                    .next()
                    .unwrap_or('A')
                    .to_uppercase()
                    .to_string();
                let mut r_init = rect;
                let mut t_init: Vec<u16> = initial.encode_utf16().collect();
                DrawTextW(mem_dc, &mut t_init, &mut r_init, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
    }

    // App list rows (strictly clipped inside [list_top..list_bottom] — zero footer bleed!)
    let saved_dc = SaveDC(mem_dc);
    let _ = IntersectClipRect(mem_dc, 0, st.list_top, WIN_W, st.list_bottom);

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
        if is_hover {
            draw_round_box(mem_dc, row_rect, rgb(34, 32, 50), rgb(64, 58, 96), 12);
            // Sleek left violet accent bar on hover (Navio style)
            let accent_bar = RECT {
                left: row_rect.left + 1,
                top: row_rect.top + 10,
                right: row_rect.left + 4,
                bottom: row_rect.bottom - 10,
            };
            let abr = CreateSolidBrush(rgb(139, 92, 246));
            FillRect(mem_dc, &accent_bar, abr);
            let _ = DeleteObject(abr);
        }

        let pkg = st.all_apps[app_idx].package_name.clone();
        st.load_icon_bitmap(&pkg);
        let ix = row_rect.left + 10;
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
            draw_round_box(
                mem_dc,
                RECT {
                    left: ix,
                    top: iy,
                    right: ix + 32,
                    bottom: iy + 32,
                },
                rgb(36, 33, 56),
                rgb(64, 56, 102),
                10,
            );
            SelectObject(mem_dc, font_row);
            SetTextColor(mem_dc, rgb(196, 181, 253));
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
        SetTextColor(mem_dc, rgb(245, 243, 255));
        let mut r_name = RECT {
            left: ix + 42,
            top: row_rect.top + 4,
            right: WIN_W - 108,
            bottom: row_rect.top + 24,
        };
        let mut t_name: Vec<u16> = st.all_apps[app_idx].name.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_name, &mut r_name, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        SelectObject(mem_dc, font_sub);
        SetTextColor(mem_dc, rgb(134, 130, 162));
        let mut r_pkg = RECT {
            left: ix + 42,
            top: row_rect.top + 23,
            right: WIN_W - 108,
            bottom: row_rect.bottom - 3,
        };
        let mut t_pkg: Vec<u16> = st.all_apps[app_idx].package_name.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_pkg, &mut r_pkg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

        // Row action icons: Star, Settings, Shortcut (crisp Fluent glyphs)
        SelectObject(mem_dc, font_ico);
        let pinned = st.all_apps[app_idx].is_pinned;
        SetTextColor(
            mem_dc,
            if pinned {
                rgb(250, 204, 21)
            } else {
                rgb(112, 108, 138)
            },
        );
        let mut r_pin = RECT {
            left: WIN_W - 102,
            top: row_rect.top,
            right: WIN_W - 74,
            bottom: row_rect.bottom,
        };
        let mut t_pin: Vec<u16> = (if pinned { GLYPH_STAR_FILL } else { GLYPH_STAR_OUT })
            .encode_utf16()
            .collect();
        DrawTextW(mem_dc, &mut t_pin, &mut r_pin, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        SetTextColor(mem_dc, rgb(156, 152, 184));
        let mut r_set = RECT {
            left: WIN_W - 72,
            top: row_rect.top,
            right: WIN_W - 44,
            bottom: row_rect.bottom,
        };
        let mut t_set: Vec<u16> = GLYPH_SETTINGS.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_set, &mut r_set, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        let mut r_lnk = RECT {
            left: WIN_W - 42,
            top: row_rect.top,
            right: WIN_W - 14,
            bottom: row_rect.bottom,
        };
        let mut t_lnk: Vec<u16> = GLYPH_SHORTCUT.encode_utf16().collect();
        DrawTextW(mem_dc, &mut t_lnk, &mut r_lnk, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }

    let _ = RestoreDC(mem_dc, saved_dc);

    // Subtle hairline separator above footer
    let sep_br = CreateSolidBrush(rgb(40, 38, 56));
    FillRect(
        mem_dc,
        &RECT {
            left: 14,
            top: st.list_bottom,
            right: WIN_W - 14,
            bottom: st.list_bottom + 1,
        },
        sep_br,
    );
    let _ = DeleteObject(sep_br);

    // Footer status bar (shows hovered favorite app name when hovering icon rail!)
    SelectObject(mem_dc, font_sub);
    SetTextColor(mem_dc, rgb(152, 148, 180));
    let footer_txt = if let Some(pi) = st.hover_pin {
        if let Some(&(app_idx, _)) = st.pinned_rects.get(pi) {
            format!("Buka cepat: {}", st.all_apps[app_idx].name)
        } else {
            st.status_text.clone()
        }
    } else {
        st.status_text.clone()
    };
    let mut r_status = RECT {
        left: 16,
        top: st.list_bottom + 3,
        right: WIN_W - 16,
        bottom: WIN_H - 6,
    };
    let mut t_status: Vec<u16> = footer_txt.encode_utf16().collect();
    DrawTextW(mem_dc, &mut t_status, &mut r_status, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

    SelectObject(mem_dc, old_f);
    let _ = DeleteObject(font_title);
    let _ = DeleteObject(font_sm);
    let _ = DeleteObject(font_row);
    let _ = DeleteObject(font_sub);
    let _ = DeleteObject(font_ico);
    let _ = DeleteObject(font_ico_sm);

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

fn decode_brand_bitmap() -> Option<CachedBitmap> {
    let img = image::load_from_memory(BRAND_PNG).ok()?;
    let small = img
        .resize_exact(26, 26, image::imageops::FilterType::Nearest)
        .to_rgba8();
    let mut bgra = Vec::with_capacity((26 * 26 * 4) as usize);
    for px in small.pixels() {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(px[3]);
    }
    Some(CachedBitmap { w: 26, h: 26, bgra })
}
