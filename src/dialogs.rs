use crate::adb::AdbService;
use crate::config::AppProfile;
use crate::win32_util::{self, to_wide};
use std::sync::Once;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, GetStockObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, FW_NORMAL, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, GetWindowTextW, LoadCursorW, MessageBoxW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetWindowLongPtrW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
    BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CREATESTRUCTW, ES_AUTOHSCROLL, GWLP_USERDATA,
    IDC_ARROW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MSG, SW_SHOW, WM_COMMAND, WM_CREATE,
    WM_DESTROY, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME,
    WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const BST_CHECKED: usize = 1;
const ID_OK: usize = 1001;
const ID_CANCEL: usize = 1002;

static PAIR_CLASS_ONCE: Once = Once::new();
static SETTINGS_CLASS_ONCE: Once = Once::new();

pub struct PairResult {
    pub connected_endpoint: Option<String>,
}

struct PairDialogState {
    adb: AdbService,
    edit_pair_addr: HWND,
    edit_pair_code: HWND,
    edit_conn_addr: HWND,
    result: Option<String>,
}

pub fn show_wifi_pair_dialog(owner: HWND, adb: AdbService) -> PairResult {
    let class_name = to_wide("AndroidFloatPairDlg");
    let mut state = Box::new(PairDialogState {
        adb,
        edit_pair_addr: HWND::default(),
        edit_pair_code: HWND::default(),
        edit_conn_addr: HWND::default(),
        result: None,
    });
    let state_ptr: *mut PairDialogState = &mut *state;

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        PAIR_CLASS_ONCE.call_once(|| {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(pair_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(GetStockObject(WHITE_BRUSH).0),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });

        if !owner.0.is_null() {
            let _ = EnableWindow(owner, false);
        }

        let title = to_wide("Pairing Wireless ADB (Tanpa Kabel)");
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            420,
            240,
            400,
            285,
            owner,
            None,
            hinst,
            Some(state_ptr as *const _),
        );

        if let Ok(dlg) = hwnd {
            win32_util::enable_dark_titlebar(dlg);
            let _ = ShowWindow(dlg, SW_SHOW);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if !owner.0.is_null() {
            let _ = EnableWindow(owner, true);
        }
    }

    PairResult {
        connected_endpoint: state.result,
    }
}

unsafe fn make_ui_font() -> windows::Win32::Graphics::Gdi::HFONT {
    let face = to_wide("Segoe UI");
    CreateFontW(
        15,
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
    )
}

unsafe fn add_label(parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, font: windows::Win32::Graphics::Gdi::HFONT) {
    let cls = to_wide("STATIC");
    let t = to_wide(text);
    if let Ok(ctrl) = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE,
        x,
        y,
        w,
        h,
        parent,
        None,
        None,
        None,
    ) {
        SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
}

unsafe fn add_edit(parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, font: windows::Win32::Graphics::Gdi::HFONT) -> HWND {
    let cls = to_wide("EDIT");
    let t = to_wide(text);
    let ctrl = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        x,
        y,
        w,
        h,
        parent,
        None,
        None,
        None,
    )
    .unwrap_or_default();
    SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    ctrl
}

unsafe fn add_checkbox(parent: HWND, text: &str, checked: bool, x: i32, y: i32, w: i32, h: i32, font: windows::Win32::Graphics::Gdi::HFONT) -> HWND {
    let cls = to_wide("BUTTON");
    let t = to_wide(text);
    let ctrl = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
        x,
        y,
        w,
        h,
        parent,
        None,
        None,
        None,
    )
    .unwrap_or_default();
    SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    if checked {
        SendMessageW(ctrl, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
    }
    ctrl
}

unsafe fn add_button(parent: HWND, text: &str, id: usize, default: bool, x: i32, y: i32, w: i32, h: i32, font: windows::Win32::Graphics::Gdi::HFONT) {
    let cls = to_wide("BUTTON");
    let t = to_wide(text);
    let style = if default { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
    if let Ok(ctrl) = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style as u32),
        x,
        y,
        w,
        h,
        parent,
        windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut _),
        None,
        None,
    ) {
        SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
}

unsafe fn read_edit_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..len as usize]).trim().to_string()
}

unsafe extern "system" fn pair_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let st = &mut *(cs.lpCreateParams as *mut PairDialogState);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            let font = make_ui_font();

            add_label(hwnd, "Buka Developer Options > Wireless Debugging > Pair with code:", 16, 12, 355, 22, font);
            add_label(hwnd, "IP:Port Pairing (contoh 192.168.0.174:37891):", 16, 40, 355, 18, font);
            st.edit_pair_addr = add_edit(hwnd, "", 16, 60, 352, 24, font);

            add_label(hwnd, "Kode Pairing 6 digit:", 16, 92, 355, 18, font);
            st.edit_pair_code = add_edit(hwnd, "", 16, 112, 352, 24, font);

            add_label(hwnd, "IP:Port Koneksi utama (opsional, dari halaman Wireless Debugging):", 16, 144, 355, 18, font);
            st.edit_conn_addr = add_edit(hwnd, "", 16, 164, 352, 24, font);

            add_button(hwnd, "Pair & Konek", ID_OK, true, 168, 206, 110, 30, font);
            add_button(hwnd, "Batal", ID_CANCEL, false, 286, 206, 82, 30, font);
            let _ = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0));
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == ID_CANCEL {
                let _ = DestroyWindow(hwnd);
            } else if id == ID_OK {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PairDialogState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    let p_addr = read_edit_text(st.edit_pair_addr);
                    let p_code = read_edit_text(st.edit_pair_code);
                    let c_addr = read_edit_text(st.edit_conn_addr);

                    match st.adb.pair_wifi(&p_addr, &p_code) {
                        Ok(msg_ok) => {
                            if !c_addr.is_empty() {
                                match st.adb.connect_wifi(&c_addr) {
                                    Ok(ep) => {
                                        st.result = Some(ep);
                                        let m = to_wide("Pairing & koneksi Wi-Fi berhasil!");
                                        let t = to_wide("AndroidFloat");
                                        MessageBoxW(hwnd, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONINFORMATION);
                                        let _ = DestroyWindow(hwnd);
                                    }
                                    Err(e) => {
                                        let m = to_wide(&format!("Pairing sukses, tapi konek gagal:\n{e}"));
                                        let t = to_wide("AndroidFloat");
                                        MessageBoxW(hwnd, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONWARNING);
                                    }
                                }
                            } else {
                                let m = to_wide(&format!("Pairing berhasil!\n{msg_ok}\n\nKalau belum langsung muncul, masukkan IP:Port koneksi utama."));
                                let t = to_wide("AndroidFloat");
                                MessageBoxW(hwnd, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONINFORMATION);
                                let _ = DestroyWindow(hwnd);
                            }
                        }
                        Err(e) => {
                            let m = to_wide(&e);
                            let t = to_wide("Pairing Gagal");
                            MessageBoxW(hwnd, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONWARNING);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct SettingsDlgState {
    profile: AppProfile,
    saved: bool,
    chk_native: HWND,
    chk_landscape: HWND,
    chk_topmost: HWND,
    chk_borderless: HWND,
    chk_minibar: HWND,
    chk_keep_alive: HWND,
    edit_w: HWND,
    edit_h: HWND,
    edit_dpi: HWND,
}

pub fn show_app_settings_dialog(owner: HWND, app_name: &str, profile: AppProfile) -> Option<AppProfile> {
    let class_name = to_wide("AndroidFloatSettingsDlg");
    let mut state = Box::new(SettingsDlgState {
        profile,
        saved: false,
        chk_native: HWND::default(),
        chk_landscape: HWND::default(),
        chk_topmost: HWND::default(),
        chk_borderless: HWND::default(),
        chk_minibar: HWND::default(),
        chk_keep_alive: HWND::default(),
        edit_w: HWND::default(),
        edit_h: HWND::default(),
        edit_dpi: HWND::default(),
    });
    let state_ptr: *mut SettingsDlgState = &mut *state;

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        SETTINGS_CLASS_ONCE.call_once(|| {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(settings_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(GetStockObject(WHITE_BRUSH).0),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });

        if !owner.0.is_null() {
            let _ = EnableWindow(owner, false);
        }

        let title = to_wide(&format!("Setelan: {app_name}"));
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            440,
            220,
            370,
            345,
            owner,
            None,
            hinst,
            Some(state_ptr as *const _),
        );

        if let Ok(dlg) = hwnd {
            win32_util::enable_dark_titlebar(dlg);
            let _ = ShowWindow(dlg, SW_SHOW);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if !owner.0.is_null() {
            let _ = EnableWindow(owner, true);
        }
    }

    if state.saved {
        Some(state.profile)
    } else {
        None
    }
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let st = &mut *(cs.lpCreateParams as *mut SettingsDlgState);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            let font = make_ui_font();

            st.chk_native = add_checkbox(hwnd, "Resolusi otomatis asli HP (auto-adapt)", st.profile.use_native_resolution, 16, 14, 320, 22, font);
            st.chk_landscape = add_checkbox(hwnd, "Buka dalam mode Landscape (1920x1080)", st.profile.landscape, 16, 42, 320, 22, font);
            st.chk_topmost = add_checkbox(hwnd, "Always on Top (selalu melayang di atas)", st.profile.always_on_top, 16, 70, 320, 22, font);
            st.chk_borderless = add_checkbox(hwnd, "Borderless (tanpa bingkai judul Windows)", st.profile.borderless, 16, 98, 320, 22, font);
            st.chk_minibar = add_checkbox(hwnd, "Tampilkan Mini Nav Bar di bawah window", st.profile.show_mini_bar, 16, 126, 320, 22, font);
            st.chk_keep_alive = add_checkbox(hwnd, "Lanjutkan app di HP saat window ditutup", st.profile.keep_app_alive_on_close, 16, 154, 320, 22, font);

            add_label(hwnd, "Ukuran manual (jika Resolusi otomatis dimatikan):", 16, 188, 320, 18, font);
            add_label(hwnd, "Lebar:", 16, 214, 42, 20, font);
            st.edit_w = add_edit(hwnd, &st.profile.width.to_string(), 60, 211, 60, 22, font);
            add_label(hwnd, "Tinggi:", 130, 214, 46, 20, font);
            st.edit_h = add_edit(hwnd, &st.profile.height.to_string(), 178, 211, 60, 22, font);
            add_label(hwnd, "DPI:", 248, 214, 30, 20, font);
            st.edit_dpi = add_edit(hwnd, &st.profile.dpi.to_string(), 280, 211, 52, 22, font);

            add_button(hwnd, "Simpan", ID_OK, true, 166, 260, 84, 30, font);
            add_button(hwnd, "Batal", ID_CANCEL, false, 258, 260, 76, 30, font);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == ID_CANCEL {
                let _ = DestroyWindow(hwnd);
            } else if id == ID_OK {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsDlgState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    let is_chk = |h: HWND| SendMessageW(h, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED as isize;
                    st.profile.use_native_resolution = is_chk(st.chk_native);
                    st.profile.landscape = is_chk(st.chk_landscape);
                    st.profile.always_on_top = is_chk(st.chk_topmost);
                    st.profile.borderless = is_chk(st.chk_borderless);
                    st.profile.show_mini_bar = is_chk(st.chk_minibar);
                    st.profile.keep_app_alive_on_close = is_chk(st.chk_keep_alive);
                    if let Ok(w) = read_edit_text(st.edit_w).parse::<i32>() {
                        if w >= 240 { st.profile.width = w; }
                    }
                    if let Ok(h) = read_edit_text(st.edit_h).parse::<i32>() {
                        if h >= 320 { st.profile.height = h; }
                    }
                    if let Ok(d) = read_edit_text(st.edit_dpi).parse::<i32>() {
                        if (120..=640).contains(&d) { st.profile.dpi = d; }
                    }
                    st.saved = true;
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
