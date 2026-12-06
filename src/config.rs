use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use windows::core::{PCWSTR, w};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamQuality {
    Smooth,   // 4M, 60fps — enteng buat Wi-Fi
    Balanced, // 8M, 60fps — seimbang
    Sharp,    // 16M, 60fps — paling tajam
}

impl Default for StreamQuality {
    fn default() -> Self {
        StreamQuality::Balanced
    }
}

impl StreamQuality {
    pub fn bitrate_arg(self) -> &'static str {
        match self {
            StreamQuality::Smooth => "4M",
            StreamQuality::Balanced => "8M",
            StreamQuality::Sharp => "16M",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StreamQuality::Smooth => "Lancar 4M",
            StreamQuality::Balanced => "Seimbang 8M",
            StreamQuality::Sharp => "Tajam 16M",
        }
    }

    pub fn next(self) -> Self {
        match self {
            StreamQuality::Smooth => StreamQuality::Balanced,
            StreamQuality::Balanced => StreamQuality::Sharp,
            StreamQuality::Sharp => StreamQuality::Smooth,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppProfile {
    #[serde(default = "default_true")]
    pub use_native_resolution: bool,
    #[serde(default = "default_width")]
    pub width: i32,
    #[serde(default = "default_height")]
    pub height: i32,
    #[serde(default = "default_dpi")]
    pub dpi: i32,
    #[serde(default)]
    pub landscape: bool,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    #[serde(default)]
    pub borderless: bool,
    #[serde(default = "default_true")]
    pub audio_enabled: bool,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default = "default_true")]
    pub show_mini_bar: bool,
    #[serde(default)]
    pub mini_bar_minimized: bool,
    #[serde(default = "default_true")]
    pub keep_app_alive_on_close: bool,
}

fn default_true() -> bool { true }
fn default_width() -> i32 { 540 }
fn default_height() -> i32 { 1100 }
fn default_dpi() -> i32 { 240 }
fn default_volume() -> f32 { 1.0 }

impl Default for AppProfile {
    fn default() -> Self {
        Self {
            use_native_resolution: true,
            width: 540,
            height: 1100,
            dpi: 240,
            landscape: false,
            always_on_top: true,
            borderless: false,
            audio_enabled: true,
            volume: 1.0,
            show_mini_bar: true,
            mini_bar_minimized: false,
            keep_app_alive_on_close: true,
        }
    }
}

impl AppProfile {
    pub fn effective_size(&self) -> (i32, i32) {
        if self.landscape {
            (self.width.max(self.height), self.width.min(self.height))
        } else {
            (self.width.min(self.height), self.width.max(self.height))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppConfig {
    #[serde(default)]
    pub scrcpy_dir: String,
    #[serde(default)]
    pub last_wifi_endpoint: String,
    #[serde(default)]
    pub prefer_wifi: bool,
    #[serde(default)]
    pub stream_quality: StreamQuality,
    #[serde(default = "default_pinned")]
    pub pinned_packages: Vec<String>,
    #[serde(default)]
    pub profiles: HashMap<String, AppProfile>,
}

fn default_pinned() -> Vec<String> {
    vec![
        "com.gojek.app".into(),
        "com.whatsapp".into(),
        "com.shopee.id".into(),
        "com.google.android.youtube".into(),
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            scrcpy_dir: String::new(),
            last_wifi_endpoint: String::new(),
            prefer_wifi: false,
            stream_quality: StreamQuality::Balanced,
            pinned_packages: default_pinned(),
            profiles: HashMap::new(),
        }
    }
}

impl AppConfig {
    pub fn data_dir() -> PathBuf {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(base).join("AndroidFloat");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
                return cfg;
            }
        }
        let fresh = Self::default();
        fresh.save();
        fresh
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(Self::config_path(), json);
        }
    }

    pub fn get_or_create_profile(&mut self, pkg: &str) -> &mut AppProfile {
        self.profiles.entry(pkg.to_string()).or_default()
    }
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_ok() {
            let val_name = w!("AndroidFloat");
            let ok = RegQueryValueExW(hkey, val_name, None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            return ok;
        }
        false
    }
}

pub fn set_autostart_enabled(enable: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_WRITE, &mut hkey).is_err() {
            return false;
        }
        let val_name = w!("AndroidFloat");
        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\" --minimized", exe.display());
                let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, val_name, 0, REG_SZ, Some(bytes)).is_ok()
            } else {
                false
            }
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            true
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}
