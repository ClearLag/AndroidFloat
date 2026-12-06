use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_F,
    VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, LoadImageW, SendMessageW, SetForegroundWindow, SetWindowPos, HICON,
    HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_LOADFROMFILE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, WM_SETICON,
};

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn find_main_window_for_pid(pid: u32) -> Option<HWND> {
    struct SearchCtx {
        pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut win_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut win_pid));
        if win_pid == ctx.pid {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok()
                && (r.right - r.left) > 50
                && (r.bottom - r.top) > 50
            {
                ctx.found = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        pid,
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut SearchCtx as isize));
    }
    if ctx.found.0.is_null() {
        None
    } else {
        Some(ctx.found)
    }
}

pub fn get_visible_window_rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            && (r.right - r.left) > 0
            && (r.bottom - r.top) > 0
        {
            return Some(r);
        }
        if GetWindowRect(hwnd, &mut r).is_ok() {
            return Some(r);
        }
        None
    }
}

pub fn apply_window_icon(hwnd: HWND, ico_path: &Path) -> (HICON, HICON) {
    if hwnd.0.is_null() || !ico_path.exists() {
        return (HICON::default(), HICON::default());
    }
    let wide = to_wide(&ico_path.to_string_lossy());
    unsafe {
        let small = LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_ICON,
            16,
            16,
            LR_LOADFROMFILE,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default();
        let big = LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_ICON,
            48,
            48,
            LR_LOADFROMFILE,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default();

        if !small.0.is_null() {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small.0 as isize));
        }
        if !big.0.is_null() {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(big.0 as isize));
        }
        (small, big)
    }
}

pub fn reapply_window_icon(hwnd: HWND, small: HICON, big: HICON) {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        if !small.0.is_null() {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small.0 as isize));
        }
        if !big.0.is_null() {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(big.0 as isize));
        }
    }
}

pub fn destroy_icons(small: HICON, big: HICON) {
    unsafe {
        if !small.0.is_null() {
            let _ = DestroyIcon(small);
        }
        if !big.0.is_null() {
            let _ = DestroyIcon(big);
        }
    }
}

pub fn set_topmost(hwnd: HWND, top_most: bool) {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        let _ = SetWindowPos(
            hwnd,
            if top_most { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn enable_dark_titlebar(hwnd: HWND) {
    unsafe {
        if hwnd.0.is_null() {
            return;
        }
        let enabled: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &enabled as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

pub fn is_window_alive(hwnd: HWND) -> bool {
    unsafe { !hwnd.0.is_null() && IsWindow(hwnd).as_bool() }
}

pub fn is_window_minimized_or_hidden(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() }
}

pub fn send_alt_f(hwnd: HWND) {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        let _ = SetForegroundWindow(hwnd);
        std::thread::sleep(std::time::Duration::from_millis(60));
        let make_key = |vk: VIRTUAL_KEY, key_up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up { KEYEVENTF_KEYUP } else { Default::default() },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            make_key(VK_MENU, false),
            make_key(VK_F, false),
            make_key(VK_F, true),
            make_key(VK_MENU, true),
        ];
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
