use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CF_DIB: u32 = 8;

#[derive(Debug, Clone)]
pub struct AdbDevice {
    pub serial: String,
    pub model: String,
}

impl AdbDevice {
    pub fn is_wifi(&self) -> bool {
        self.serial.contains(':')
    }

    pub fn display_name(&self) -> String {
        let mode = if self.is_wifi() { "Wi-Fi" } else { "USB" };
        if self.model.is_empty() {
            format!("{} ({})", self.serial, mode)
        } else {
            format!("{} ({})", self.model, mode)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PhoneStats {
    pub battery_pct: i32,
    pub charging: bool,
    pub battery_temp_c: f32,
    pub cpu_pct: Option<u8>,
    pub cpu_temp_c: Option<f32>,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_pct: u8,
}

#[derive(Debug, Clone)]
pub struct AndroidAppItem {
    pub name: String,
    pub package_name: String,
    pub is_system: bool,
    pub is_pinned: bool,
    pub icon_png_path: Option<PathBuf>,
    pub icon_ico_path: Option<PathBuf>,
}

#[derive(Clone)]
pub struct AdbService {
    pub adb_path: PathBuf,
    pub scrcpy_path: PathBuf,
}

impl AdbService {
    pub fn new(adb_path: PathBuf, scrcpy_path: PathBuf) -> Self {
        Self {
            adb_path,
            scrcpy_path,
        }
    }

    pub fn run_cmd(&self, exe: &Path, args: &[&str]) -> (i32, String, String) {
        let output = Command::new(exe)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();

        match output {
            Ok(out) => (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).to_string(),
                String::from_utf8_lossy(&out.stderr).to_string(),
            ),
            Err(e) => (-1, String::new(), e.to_string()),
        }
    }

    pub fn get_devices(&self) -> Vec<AdbDevice> {
        let mut devices = Vec::new();
        if !self.adb_path.exists() {
            return devices;
        }
        let (_, stdout, _) = self.run_cmd(&self.adb_path, &["devices", "-l"]);
        for raw_line in stdout.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 || parts[1] != "device" {
                continue;
            }
            let mut model = String::new();
            for p in &parts[2..] {
                if let Some(m) = p.strip_prefix("model:") {
                    model = m.replace('_', " ");
                    break;
                }
            }
            devices.push(AdbDevice {
                serial: parts[0].to_string(),
                model,
            });
        }
        devices
    }

    pub fn enable_wifi_from_usb(&self, usb_serial: &str) -> Result<String, String> {
        let (_, addr_out, _) = self.run_cmd(
            &self.adb_path,
            &["-s", usb_serial, "shell", "ip", "-f", "inet", "addr", "show", "wlan0"],
        );
        let ip = extract_ipv4_after_inet(&addr_out).or_else(|| {
            let (_, route_out, _) =
                self.run_cmd(&self.adb_path, &["-s", usb_serial, "shell", "ip", "route"]);
            for line in route_out.lines() {
                if line.contains("dev wlan") {
                    if let Some(idx) = line.find("src ") {
                        let rest = &line[idx + 4..];
                        if let Some(tok) = rest.split_whitespace().next() {
                            if tok.split('.').count() == 4 {
                                return Some(tok.to_string());
                            }
                        }
                    }
                }
            }
            None
        });

        let ip = ip.ok_or_else(|| {
            "Gak nemu IP Wi-Fi (wlan0) HP. Pastiin Wi-Fi HP nyala & 1 jaringan sama PC.".to_string()
        })?;
        let endpoint = format!("{ip}:5555");

        let _ = self.run_cmd(&self.adb_path, &["-s", usb_serial, "tcpip", "5555"]);
        std::thread::sleep(std::time::Duration::from_millis(1200));

        let (_, out, err) = self.run_cmd(&self.adb_path, &["connect", &endpoint]);
        let combined = format!("{out} {err}").trim().to_string();
        if combined.to_lowercase().contains("connected") {
            Ok(endpoint)
        } else {
            Err(format!("Gagal konek Wi-Fi ({endpoint}): {combined}"))
        }
    }

    pub fn connect_wifi(&self, endpoint: &str) -> Result<String, String> {
        let ep = endpoint.trim();
        if ep.is_empty() {
            return Err("Alamat IP:Port kosong.".into());
        }
        let ep = if ep.contains(':') {
            ep.to_string()
        } else {
            format!("{ep}:5555")
        };
        let (_, out, err) = self.run_cmd(&self.adb_path, &["connect", &ep]);
        let msg = format!("{out} {err}").trim().to_string();
        if msg.to_lowercase().contains("connected") {
            Ok(ep)
        } else {
            Err(msg)
        }
    }

    pub fn pair_wifi(&self, pair_addr: &str, code: &str) -> Result<String, String> {
        let addr = pair_addr.trim();
        let code = code.trim();
        if addr.is_empty() || code.is_empty() {
            return Err("Isi IP:Port Pairing dan Kode Pairing-nya dulu.".into());
        }
        let (_, out, err) = self.run_cmd(&self.adb_path, &["pair", addr, code]);
        let msg = format!("{out} {err}").trim().to_string();
        if msg.to_lowercase().contains("successfully paired") {
            Ok(msg)
        } else {
            Err(if msg.is_empty() {
                "Gagal pairing. Cek IP:Port dan kode pairing di Developer Options HP.".into()
            } else {
                msg
            })
        }
    }

    pub fn get_installed_apps(&self, serial: &str, pinned: &[String]) -> Vec<AndroidAppItem> {
        let mut apps = Vec::new();
        if !self.scrcpy_path.exists() {
            return apps;
        }
        let (_, stdout, _) = self.run_cmd(&self.scrcpy_path, &["-s", serial, "--list-apps"]);
        for raw_line in stdout.lines() {
            let line = raw_line.trim();
            if line.len() < 4 {
                continue;
            }
            let (is_system, rest) = if let Some(r) = line.strip_prefix('*') {
                (true, r.trim())
            } else if let Some(r) = line.strip_prefix('-') {
                (false, r.trim())
            } else {
                continue;
            };
            // Split last whitespace token as package name
            if let Some(last_ws) = rest.rfind(char::is_whitespace) {
                let pkg = rest[last_ws..].trim();
                let name = rest[..last_ws].trim();
                if !name.is_empty() && pkg.contains('.') {
                    apps.push(AndroidAppItem {
                        name: name.to_string(),
                        package_name: pkg.to_string(),
                        is_system,
                        is_pinned: pinned.iter().any(|p| p == pkg),
                        icon_png_path: None,
                        icon_ico_path: None,
                    });
                }
            }
        }
        apps.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then(a.is_system.cmp(&b.is_system))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        apps
    }

    pub fn send_keyevent(&self, serial: &str, display_id: i32, keycode: i32) {
        let kc = keycode.to_string();
        if display_id >= 0 {
            let d = display_id.to_string();
            let _ = self.run_cmd(
                &self.adb_path,
                &["-s", serial, "shell", "input", "-d", &d, "keyevent", &kc],
            );
        } else {
            let _ = self.run_cmd(
                &self.adb_path,
                &["-s", serial, "shell", "input", "keyevent", &kc],
            );
        }
    }

    pub fn turn_main_screen_off(&self, serial: &str) {
        let _ = self.run_cmd(
            &self.adb_path,
            &["-s", serial, "shell", "input", "-d", "0", "keyevent", "223"],
        );
    }

    pub fn get_media_volume(&self, serial: &str) -> Option<(i32, i32)> {
        let (_, out, err) = self.run_cmd(
            &self.adb_path,
            &[
                "-s",
                serial,
                "shell",
                "cmd",
                "media_session",
                "volume",
                "--get",
                "--stream",
                "3",
            ],
        );
        let combined = format!("{out}\n{err}");
        // Match: "volume is 51 in range [0..150]"
        let lower = combined.to_lowercase();
        let idx = lower.find("volume is ")?;
        let after = &lower[idx + 10..];
        let cur_str = after.split_whitespace().next()?;
        let cur: i32 = cur_str.parse().ok()?;
        let r_idx = after.find("..")?;
        let after_dots = &after[r_idx + 2..];
        let end_bracket = after_dots.find(']')?;
        let max: i32 = after_dots[..end_bracket].trim().parse().ok()?;
        if max > 0 {
            Some((cur, max))
        } else {
            None
        }
    }

    pub fn set_media_volume_percent(&self, serial: &str, percent: f32) {
        let pct = percent.clamp(0.0, 1.0);
        let (cur, max) = match self.get_media_volume(serial) {
            Some(v) => v,
            None => return,
        };
        let target = (pct * max as f32).round() as i32;
        let step_size = ((max as f32 / 15.0).round() as i32).max(1);
        let diff = target - cur;
        let steps = ((diff.abs() as f32) / (step_size as f32)).round() as i32;
        if steps == 0 {
            return;
        }
        let keycode = if diff > 0 { 24 } else { 25 };
        let count = if pct >= 0.99 || pct <= 0.01 {
            (steps + 1).min(17)
        } else {
            steps.min(16)
        };
        let shell_cmd = format!(
            "input keyevent {keycode}; sleep 0.3; i=0; while [ $i -lt {count} ]; do input keyevent {keycode}; sleep 0.08; i=$((i+1)); done"
        );
        let _ = self.run_cmd(&self.adb_path, &["-s", serial, "shell", &shell_cmd]);
    }

    pub fn capture_screenshot(
        &self,
        serial: &str,
        display_id: i32,
        app_name: &str,
    ) -> Result<PathBuf, String> {
        let mut args = vec!["-s", serial, "exec-out", "screencap", "-p"];
        let d_str;
        if display_id >= 0 {
            d_str = display_id.to_string();
            args.push("-d");
            args.push(&d_str);
        }
        let out = Command::new(&self.adb_path)
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| e.to_string())?;

        if out.stdout.len() < 100 || !out.stdout.starts_with(&[0x89, b'P', b'N', b'G']) {
            return Err("Gagal ambil screenshot dari HP.".into());
        }

        // Save PNG to Pictures\AndroidFloat
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(user_profile)
            .join("Pictures")
            .join("AndroidFloat");
        let _ = fs::create_dir_all(&dir);
        let safe_name: String = app_name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let file_path = dir.join(format!("{safe_name}_{ts}.png"));
        let _ = fs::write(&file_path, &out.stdout);

        // Copy image to Windows Clipboard as CF_DIB
        if let Ok(img) = image::load_from_memory(&out.stdout) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let _ = copy_rgba_to_clipboard(w, h, rgba.as_raw());
        }

        Ok(file_path)
    }

    pub fn save_screenshot_rgba(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
        app_name: &str,
    ) -> Result<PathBuf, String> {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(user_profile)
            .join("Pictures")
            .join("AndroidFloat");
        let _ = fs::create_dir_all(&dir);
        let safe_name: String = app_name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let file_path = dir.join(format!("{safe_name}_{ts}.png"));

        if let Some(img) = image::RgbaImage::from_raw(width, height, rgba.to_vec()) {
            img.save(&file_path).map_err(|e| e.to_string())?;
        } else {
            return Err("Buffer screenshot tidak valid.".into());
        }

        let _ = copy_rgba_to_clipboard(width, height, rgba);
        Ok(file_path)
    }

    pub fn create_desktop_shortcut(&self, app_name: &str, pkg: &str, ico_path: Option<&Path>) -> Result<PathBuf, String> {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        let desktop = PathBuf::from(user_profile).join("Desktop");
        let safe: String = app_name
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
            .collect();
        let lnk = desktop.join(format!("{safe} (Android).lnk"));
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let icon_line = if let Some(ico) = ico_path {
            if ico.exists() {
                format!("$s.IconLocation = '{}';", ico.display().to_string().replace('\'', "''"))
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let ps = format!(
            "$ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut('{}'); $s.TargetPath = '{}'; $s.Arguments = '--launch {}'; {} $s.Save();",
            lnk.display().to_string().replace('\'', "''"),
            exe.display().to_string().replace('\'', "''"),
            pkg,
            icon_line
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        Ok(lnk)
    }
}

fn extract_ipv4_after_inet(text: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("inet ") {
            if let Some(cidr) = rest.split_whitespace().next() {
                let ip = cidr.split('/').next().unwrap_or("");
                if ip.split('.').count() == 4 {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

impl AdbService {
    pub fn set_device_idle_enabled(&self, serial: &str, enabled: bool) {
        if serial.is_empty() {
            return;
        }
        let arg = if enabled { "enable" } else { "disable" };
        let _ = self.run_cmd(
            &self.adb_path,
            &["-s", serial, "shell", "dumpsys", "deviceidle", arg],
        );
    }

    pub fn get_phone_stats(&self, serial: &str) -> Option<PhoneStats> {
        if serial.is_empty() {
            return None;
        }
        let cmd = "dumpsys battery | grep -E 'level:|status:|temperature:'; echo '---MEM---'; grep -E 'MemTotal:|MemAvailable:' /proc/meminfo; echo '---THERMAL---'; dumpsys thermalservice | grep -E 'mType=0' | head -n 10; echo '---TOP---'; top -bn1 -m 1 2>/dev/null | grep '%cpu' | head -n 1";
        let (code, stdout, _) = self.run_cmd(&self.adb_path, &["-s", serial, "shell", cmd]);
        if code != 0 || stdout.trim().is_empty() {
            return None;
        }

        let mut battery_pct: i32 = -1;
        let mut charging = false;
        let mut battery_temp_c: f32 = 0.0;
        let mut mem_total_kb: u64 = 0;
        let mut mem_avail_kb: u64 = 0;
        let mut cpu_temps_normal: Vec<f32> = Vec::new();
        let mut cpu_temps_all: Vec<f32> = Vec::new();
        let mut cpu_pct: Option<u8> = None;

        let mut section = 0u8; // 0=battery, 1=mem, 2=thermal, 3=top
        for line in stdout.lines() {
            let l = line.trim();
            if l == "---MEM---" {
                section = 1;
                continue;
            } else if l == "---THERMAL---" {
                section = 2;
                continue;
            } else if l == "---TOP---" {
                section = 3;
                continue;
            }

            match section {
                0 => {
                    if let Some(v) = l.strip_prefix("level:") {
                        if let Ok(n) = v.trim().parse::<i32>() {
                            battery_pct = n.clamp(0, 100);
                        }
                    } else if let Some(v) = l.strip_prefix("status:") {
                        if let Ok(s) = v.trim().parse::<i32>() {
                            // 2 = CHARGING, 5 = FULL
                            charging = s == 2 || s == 5;
                        }
                    } else if let Some(v) = l.strip_prefix("temperature:") {
                        if let Ok(t) = v.trim().parse::<i32>() {
                            battery_temp_c = (t as f32) / 10.0;
                        }
                    }
                }
                1 => {
                    if let Some(v) = l.strip_prefix("MemTotal:") {
                        if let Some(num) = v.split_whitespace().next() {
                            mem_total_kb = num.parse().unwrap_or(0);
                        }
                    } else if let Some(v) = l.strip_prefix("MemAvailable:") {
                        if let Some(num) = v.split_whitespace().next() {
                            mem_avail_kb = num.parse().unwrap_or(0);
                        }
                    }
                }
                2 => {
                    if let Some(pos) = l.find("mValue=") {
                        let rest = &l[pos + 7..];
                        let num_str = rest.split(',').next().unwrap_or("").trim();
                        if let Ok(val) = num_str.parse::<f32>() {
                            if val > 10.0 && val < 115.0 {
                                cpu_temps_all.push(val);
                                // Filter out Snapdragon parked-core ~89.9C sentinel if real active cores exist
                                if val < 88.5 {
                                    cpu_temps_normal.push(val);
                                }
                            }
                        }
                    }
                }
                3 => {
                    // Format: "800%cpu  60%user  20%nice 127%sys 560%idle ..."
                    let mut total_cpu: Option<f32> = None;
                    let mut idle_cpu: Option<f32> = None;
                    for tok in l.split_whitespace() {
                        if let Some(n) = tok.strip_suffix("%cpu") {
                            total_cpu = n.parse().ok();
                        } else if let Some(n) = tok.strip_suffix("%idle") {
                            idle_cpu = n.parse().ok();
                        }
                    }
                    if let (Some(tot), Some(idle)) = (total_cpu, idle_cpu) {
                        if tot > 0.0 {
                            let used = ((tot - idle).max(0.0) / tot * 100.0).round() as u8;
                            cpu_pct = Some(used.min(100));
                        }
                    }
                }
                _ => {}
            }
        }

        if battery_pct < 0 {
            return None;
        }

        let cpu_temp_c = if !cpu_temps_normal.is_empty() {
            Some(cpu_temps_normal.iter().sum::<f32>() / cpu_temps_normal.len() as f32)
        } else if !cpu_temps_all.is_empty() {
            Some(cpu_temps_all.iter().sum::<f32>() / cpu_temps_all.len() as f32)
        } else {
            None
        };

        let ram_total_gb = (mem_total_kb as f32) / 1_048_576.0;
        let ram_used_kb = mem_total_kb.saturating_sub(mem_avail_kb);
        let ram_used_gb = (ram_used_kb as f32) / 1_048_576.0;
        let ram_pct = if mem_total_kb > 0 {
            ((ram_used_kb as f32 / mem_total_kb as f32) * 100.0).round().clamp(0.0, 100.0) as u8
        } else {
            0
        };

        Some(PhoneStats {
            battery_pct,
            charging,
            battery_temp_c,
            cpu_pct,
            cpu_temp_c,
            ram_used_gb,
            ram_total_gb,
            ram_pct,
        })
    }
}

fn copy_rgba_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> Result<(), ()> {
    let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (width as usize) * (height as usize) * 4;
    let total_size = header_size + pixel_bytes;

    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total_size).map_err(|_| ())?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            return Err(());
        }

        let header = BITMAPINFOHEADER {
            biSize: header_size as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: pixel_bytes as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        std::ptr::copy_nonoverlapping(
            &header as *const BITMAPINFOHEADER as *const u8,
            ptr,
            header_size,
        );

        let dst = std::slice::from_raw_parts_mut(ptr.add(header_size), pixel_bytes);
        for (i, chunk) in rgba.chunks_exact(4).enumerate() {
            let o = i * 4;
            dst[o] = chunk[2];     // B
            dst[o + 1] = chunk[1]; // G
            dst[o + 2] = chunk[0]; // R
            dst[o + 3] = chunk[3]; // A
        }
        let _ = GlobalUnlock(hmem);

        if OpenClipboard(HWND::default()).is_ok() {
            let _ = EmptyClipboard();
            let _ = SetClipboardData(CF_DIB, HANDLE(hmem.0));
            let _ = CloseClipboard();
            Ok(())
        } else {
            Err(())
        }
    }
}
