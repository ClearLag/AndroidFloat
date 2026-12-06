#![windows_subsystem = "windows"]

mod adb;
mod audio;
mod bundler;
mod config;
mod dialogs;
mod icons;
mod launcher;
mod minibar;
mod session;
mod win32_util;

use adb::{AdbService, AndroidAppItem};
use config::AppConfig;
use icons::IconService;
use session::SessionManager;
use std::sync::{Arc, Mutex};
use win32_util::to_wide;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Extract bundled scrcpy + adb + app.ico on first run (100% offline standalone!)
    let paths = match bundler::ensure_extracted() {
        Ok(p) => p,
        Err(e) => {
            unsafe {
                let m = to_wide(&format!("Gagal menyiapkan bundle scrcpy:\n{e}"));
                let t = to_wide("AndroidFloat");
                MessageBoxW(HWND::default(), PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONERROR);
            }
            return;
        }
    };

    let mut cfg = AppConfig::load();
    cfg.scrcpy_dir = paths.scrcpy_dir.to_string_lossy().to_string();
    cfg.save();

    let cfg_arc = Arc::new(Mutex::new(cfg));
    let adb = AdbService::new(paths.adb_exe, paths.scrcpy_exe);
    let icons = Arc::new(IconService::new());
    let mgr = SessionManager::new(Arc::clone(&cfg_arc), adb.clone(), Arc::clone(&icons), paths.app_ico.clone());

    // Handle direct desktop shortcut launch: AndroidFloat.exe --launch <package>
    if let Some(pos) = args.iter().position(|a| a == "--launch") {
        if let Some(pkg) = args.get(pos + 1) {
            let mut devices = adb.get_devices();
            if devices.is_empty() {
                let last_ep = cfg_arc.lock().unwrap().last_wifi_endpoint.clone();
                if !last_ep.is_empty() && adb.connect_wifi(&last_ep).is_ok() {
                    devices = adb.get_devices();
                }
            }
            if let Some(dev) = devices.first() {
                let app = AndroidAppItem {
                    name: pkg.split('.').last().unwrap_or(pkg).to_string(),
                    package_name: pkg.clone(),
                    is_system: false,
                    is_pinned: false,
                    icon_png_path: None,
                    icon_ico_path: None,
                };
                mgr.launch_app(&dev.serial, app, false);
                // Keep shortcut helper alive until scrcpy session exits
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    if mgr.sessions.lock().unwrap().is_empty() {
                        break;
                    }
                }
            }
            return;
        }
    }

    // Single-instance check for main Tray + Launcher app
    unsafe {
        let mutex_name = to_wide("Global\\AndroidFloatRustSingleInstance");
        let _hmutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }

    let start_minimized = args.iter().any(|a| a == "--minimized");
    launcher::run_app(cfg_arc, adb, icons, mgr, paths.app_ico, start_minimized);
}
