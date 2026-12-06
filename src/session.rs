use crate::adb::{AdbService, AndroidAppItem, PhoneStats};
use crate::audio;
use crate::config::{AppConfig, AppProfile};
use crate::icons::IconService;
use crate::minibar;
use crate::win32_util;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetForegroundWindow, HICON};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct SessionState {
    pub serial: String,
    pub app: AndroidAppItem,
    pub is_mirror_main: bool,
    pub pid: u32,
    pub hwnd: AtomicUsize,
    pub display_id: AtomicI32,
    pub alive: AtomicBool,
    pub profile: Mutex<AppProfile>,
    pub icons: Mutex<(isize, isize)>,
    child: Mutex<Option<Child>>,
}

impl SessionState {
    pub fn get_hwnd(&self) -> HWND {
        HWND(self.hwnd.load(Ordering::SeqCst) as *mut _)
    }

    pub fn kill(&self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
            }
        }
        if let Ok(mut ic) = self.icons.lock() {
            win32_util::destroy_icons(HICON(ic.0 as *mut _), HICON(ic.1 as *mut _));
            *ic = (0, 0);
        }
    }
}

pub struct SessionManager {
    pub config: Arc<Mutex<AppConfig>>,
    pub adb: AdbService,
    pub icons: Arc<IconService>,
    pub app_ico: PathBuf,
    pub sessions: Arc<Mutex<Vec<Arc<SessionState>>>>,
    pub phone_stats: Arc<Mutex<Option<PhoneStats>>>,
    pub active_serial: Arc<Mutex<String>>,
    pub launcher_visible: Arc<AtomicBool>,
    saved_volumes: Arc<Mutex<HashMap<String, (i32, i32)>>>,
    relaunching: Arc<AtomicBool>,
}

impl SessionManager {
    pub fn new(
        config: Arc<Mutex<AppConfig>>,
        adb: AdbService,
        icons: Arc<IconService>,
        app_ico: PathBuf,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            adb,
            icons,
            app_ico,
            sessions: Arc::new(Mutex::new(Vec::new())),
            phone_stats: Arc::new(Mutex::new(None)),
            active_serial: Arc::new(Mutex::new(String::new())),
            launcher_visible: Arc::new(AtomicBool::new(false)),
            saved_volumes: Arc::new(Mutex::new(HashMap::new())),
            relaunching: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn set_active_serial(&self, serial: &str) {
        if let Ok(mut g) = self.active_serial.lock() {
            *g = serial.to_string();
        }
        if serial.is_empty() {
            if let Ok(mut s) = self.phone_stats.lock() {
                *s = None;
            }
        }
    }

    pub fn start_stats_poller(self: &Arc<Self>, launcher_hwnd: HWND, notify_msg: u32) {
        let mgr = Arc::clone(self);
        let hwnd_raw = launcher_hwnd.0 as usize;
        std::thread::spawn(move || {
            let mut ticks_since_poll = 8u32; // poll immediately on first active tick
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                ticks_since_poll = ticks_since_poll.saturating_add(1);

                let visible = mgr.launcher_visible.load(Ordering::SeqCst);
                let has_sessions = mgr
                    .sessions
                    .lock()
                    .map(|v| v.iter().any(|s| s.alive.load(Ordering::SeqCst)))
                    .unwrap_or(false);

                if !visible && !has_sessions {
                    continue;
                }
                if ticks_since_poll < 8 {
                    continue;
                }
                ticks_since_poll = 0;

                let serial = mgr
                    .active_serial
                    .lock()
                    .map(|s| s.clone())
                    .unwrap_or_default();
                if serial.is_empty() {
                    continue;
                }

                let stats = mgr.adb.get_phone_stats(&serial);
                let changed = {
                    let mut guard = mgr.phone_stats.lock().unwrap();
                    let diff = *guard != stats;
                    *guard = stats;
                    diff
                };

                if changed && visible && hwnd_raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            notify_msg,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        });
    }

    pub fn launch_mirror_main(self: &Arc<Self>, serial: &str) {
        let app = AndroidAppItem {
            name: "Layar Utama HP".into(),
            package_name: "__mirror_main__".into(),
            is_system: false,
            is_pinned: false,
            icon_png_path: None,
            icon_ico_path: Some(self.app_ico.clone()),
        };
        self.launch_internal(serial, app, false, true);
    }

    pub fn launch_app(self: &Arc<Self>, serial: &str, app: AndroidAppItem, force_restart_app: bool) {
        self.launch_internal(serial, app, force_restart_app, false);
    }

    fn launch_internal(
        self: &Arc<Self>,
        serial: &str,
        mut app: AndroidAppItem,
        force_restart_app: bool,
        is_mirror_main: bool,
    ) {
        // Focus existing window if already open
        if let Ok(list) = self.sessions.lock() {
            if let Some(existing) = list.iter().find(|s| {
                s.alive.load(Ordering::SeqCst)
                    && s.app
                        .package_name
                        .eq_ignore_ascii_case(&app.package_name)
            }) {
                let h = existing.get_hwnd();
                if win32_util::is_window_alive(h) {
                    unsafe {
                        let _ = SetForegroundWindow(h);
                    }
                    return;
                }
            }
        }

        let (profile, quality) = {
            let mut cfg = self.config.lock().unwrap();
            let q = cfg.stream_quality;
            let p = cfg.get_or_create_profile(&app.package_name).clone();
            cfg.save();
            (p, q)
        };

        let serial_owned = serial.to_string();
        let mgr = Arc::clone(self);

        std::thread::spawn(move || {
            if !is_mirror_main {
                let (png, ico) = mgr.icons.ensure_icon(&app.package_name);
                app.icon_png_path = png;
                app.icon_ico_path = ico;
            }

            let mut args: Vec<String> = vec![
                "-s".into(),
                serial_owned.clone(),
                "--window-title".into(),
                app.name.replace('"', ""),
                "--video-bit-rate".into(),
                quality.bitrate_arg().into(),
                "--max-fps".into(),
                "60".into(),
                "--no-mouse-hover".into(),
            ];

            if is_mirror_main {
                args.push("--window-height=880".into());
            } else {
                let start_arg = if force_restart_app {
                    format!("--start-app=+{}", app.package_name)
                } else {
                    format!("--start-app={}", app.package_name)
                };
                args.push(start_arg);

                if profile.use_native_resolution {
                    if profile.landscape {
                        args.push("--new-display=1920x1080/320".into());
                        args.push("--window-width=1060".into());
                    } else {
                        args.push("--new-display".into());
                        args.push("--window-height=880".into());
                    }
                } else {
                    let (w, h) = profile.effective_size();
                    args.push(format!("--new-display={w}x{h}/{}", profile.dpi));
                }

                if profile.keep_app_alive_on_close {
                    args.push("--no-vd-destroy-content".into());
                }
            }

            if profile.always_on_top {
                args.push("--always-on-top".into());
            }
            if profile.borderless {
                args.push("--window-borderless".into());
            }

            // Record phone original speaker volume before first session
            let mut should_boost = false;
            {
                let mut sv = mgr.saved_volumes.lock().unwrap();
                if !sv.contains_key(&serial_owned) {
                    if let Some(v) = mgr.adb.get_media_volume(&serial_owned) {
                        sv.insert(serial_owned.clone(), v);
                        should_boost = true;
                    }
                    // Prevent Android Deep/Light Doze from freezing virtual-display UI threads
                    // while the physical phone screen is off (restored when all sessions close).
                    mgr.adb.set_device_idle_enabled(&serial_owned, false);
                }
            }

            let mut cmd = Command::new(&mgr.adb.scrcpy_path);
            cmd.args(&args)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(_) => return,
            };
            let pid = child.id();
            let stdout = child.stdout.take();
            let stderr = child.stderr.take();

            let state = Arc::new(SessionState {
                serial: serial_owned.clone(),
                app: app.clone(),
                is_mirror_main,
                pid,
                hwnd: AtomicUsize::new(0),
                display_id: AtomicI32::new(if is_mirror_main { 0 } else { -1 }),
                alive: AtomicBool::new(true),
                profile: Mutex::new(profile.clone()),
                icons: Mutex::new((0, 0)),
                child: Mutex::new(Some(child)),
            });

            {
                let mut list = mgr.sessions.lock().unwrap();
                list.push(Arc::clone(&state));
            }

            // Parse display id from stdout/stderr
            let parse_display = |line: &str, st: &Arc<SessionState>| {
                if let Some(idx) = line.find("(id=") {
                    let rest = &line[idx + 4..];
                    if let Some(end) = rest.find(')') {
                        if let Ok(id) = rest[..end].trim().parse::<i32>() {
                            st.display_id.store(id, Ordering::SeqCst);
                        }
                    }
                }
            };

            if let Some(out) = stdout {
                let st = Arc::clone(&state);
                std::thread::spawn(move || {
                    for line in BufReader::new(out).lines().flatten() {
                        parse_display(&line, &st);
                    }
                });
            }
            if let Some(err) = stderr {
                let st = Arc::clone(&state);
                std::thread::spawn(move || {
                    for line in BufReader::new(err).lines().flatten() {
                        parse_display(&line, &st);
                    }
                });
            }

            // Wait for scrcpy window HWND
            let mut found_hwnd = None;
            for _ in 0..70 {
                if !state.alive.load(Ordering::SeqCst) {
                    break;
                }
                if let Some(h) = win32_util::find_main_window_for_pid(pid) {
                    found_hwnd = Some(h);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }

            if let Some(hwnd) = found_hwnd {
                state.hwnd.store(hwnd.0 as usize, Ordering::SeqCst);

                // Inject app icon into titlebar & taskbar
                let ico_to_use = app
                    .icon_ico_path
                    .clone()
                    .filter(|p| p.exists())
                    .unwrap_or_else(|| mgr.app_ico.clone());
                let (small, big) = win32_util::apply_window_icon(hwnd, &ico_to_use);
                if let Ok(mut ic) = state.icons.lock() {
                    *ic = (small.0 as isize, big.0 as isize);
                }

                // Re-apply icon once after 800ms in case SDL resets it
                {
                    let st = Arc::clone(&state);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(800));
                        if st.alive.load(Ordering::SeqCst) {
                            let h = st.get_hwnd();
                            if let Ok(ic) = st.icons.lock() {
                                win32_util::reapply_window_icon(
                                    h,
                                    HICON(ic.0 as *mut _),
                                    HICON(ic.1 as *mut _),
                                );
                            }
                        }
                    });
                }

                // Boost remote_submix volume to 100% after scrcpy attaches audio
                if should_boost {
                    let adb = mgr.adb.clone();
                    let ser = serial_owned.clone();
                    let st = Arc::clone(&state);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(1100));
                        if st.alive.load(Ordering::SeqCst) {
                            adb.set_media_volume_percent(&ser, 1.0);
                        }
                    });
                }

                // Apply saved per-app Windows Core Audio volume/mute
                {
                    let st = Arc::clone(&state);
                    let vol = profile.volume;
                    let enabled = profile.audio_enabled;
                    std::thread::spawn(move || {
                        for _ in 0..15 {
                            if !st.alive.load(Ordering::SeqCst) {
                                break;
                            }
                            if audio::set_process_volume(pid, vol) {
                                audio::set_process_mute(pid, !enabled);
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(400));
                        }
                    });
                }

                // Spawn floating Mini Nav Bar window on its own UI thread
                if profile.show_mini_bar {
                    minibar::spawn_minibar(Arc::clone(&state), Arc::clone(&mgr));
                }
            }

            // Wait for scrcpy process to exit
            loop {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let exited = if let Ok(mut guard) = state.child.lock() {
                    if let Some(c) = guard.as_mut() {
                        matches!(c.try_wait(), Ok(Some(_)))
                    } else {
                        true
                    }
                } else {
                    true
                };
                if exited {
                    break;
                }
            }

            state.alive.store(false, Ordering::SeqCst);
            if let Ok(mut ic) = state.icons.lock() {
                win32_util::destroy_icons(HICON(ic.0 as *mut _), HICON(ic.1 as *mut _));
                *ic = (0, 0);
            }

            let remaining_for_device = {
                let mut list = mgr.sessions.lock().unwrap();
                list.retain(|s| s.pid != pid && s.alive.load(Ordering::SeqCst));
                list.iter().any(|s| s.serial == serial_owned)
            };

            if !mgr.relaunching.load(Ordering::SeqCst) && !remaining_for_device {
                let saved = mgr.saved_volumes.lock().unwrap().remove(&serial_owned);
                if let Some((orig, max)) = saved {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    mgr.adb.set_device_idle_enabled(&serial_owned, true);
                    if let Some((cur, _)) = mgr.adb.get_media_volume(&serial_owned) {
                        if (cur - orig).abs() >= 5 {
                            let pct = if max > 0 {
                                orig as f32 / max as f32
                            } else {
                                0.3
                            };
                            mgr.adb.set_media_volume_percent(&serial_owned, pct);
                        }
                    }
                }
            }
        });
    }

    pub fn relaunch_rotate(self: &Arc<Self>, state: &Arc<SessionState>) {
        if state.is_mirror_main {
            return;
        }
        let serial = state.serial.clone();
        let app = state.app.clone();
        {
            let mut cfg = self.config.lock().unwrap();
            let p = cfg.get_or_create_profile(&app.package_name);
            p.landscape = !p.landscape;
            cfg.save();
        }

        self.relaunching.store(true, Ordering::SeqCst);
        state.kill();
        if let Ok(mut list) = self.sessions.lock() {
            list.retain(|s| s.pid != state.pid);
        }

        let mgr = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(350));
            mgr.launch_app(&serial, app, true);
            std::thread::sleep(std::time::Duration::from_millis(1200));
            mgr.relaunching.store(false, Ordering::SeqCst);
        });
    }

    pub fn close_all(&self) {
        let list: Vec<Arc<SessionState>> = {
            let mut guard = self.sessions.lock().unwrap();
            guard.drain(..).collect()
        };
        for s in list {
            s.kill();
        }
        let saved_map: Vec<(String, (i32, i32))> = {
            let mut guard = self.saved_volumes.lock().unwrap();
            guard.drain().collect()
        };
        for (serial, (orig, max)) in saved_map {
            let adb = self.adb.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                adb.set_device_idle_enabled(&serial, true);
                if let Some((cur, _)) = adb.get_media_volume(&serial) {
                    if (cur - orig).abs() >= 5 {
                        let pct = if max > 0 {
                            orig as f32 / max as f32
                        } else {
                            0.3
                        };
                        adb.set_media_volume_percent(&serial, pct);
                    }
                }
            });
        }
    }
}
