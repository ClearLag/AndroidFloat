use crate::config::AppConfig;
use image::imageops::FilterType;
use image::ImageFormat;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct IconService {
    cache_dir: PathBuf,
}

impl IconService {
    pub fn new() -> Self {
        let cache_dir = AppConfig::data_dir().join("cache").join("icons");
        let _ = fs::create_dir_all(&cache_dir);
        Self { cache_dir }
    }

    pub fn cached_paths(&self, pkg: &str) -> (PathBuf, PathBuf) {
        let safe: String = pkg
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '.' || c == '_' { c } else { '_' })
            .collect();
        (
            self.cache_dir.join(format!("{safe}.png")),
            self.cache_dir.join(format!("{safe}.ico")),
        )
    }

    pub fn ensure_icon(&self, pkg: &str) -> (Option<PathBuf>, Option<PathBuf>) {
        let (png_path, ico_path) = self.cached_paths(pkg);
        if png_path.exists() && ico_path.exists() {
            return (Some(png_path), Some(ico_path));
        }

        // Fetch Play Store page using built-in Windows curl.exe (zero extra TLS deps)
        let url = format!("https://play.google.com/store/apps/details?id={pkg}&hl=en");
        let html_bytes = match fetch_url_bytes(&url) {
            Some(b) => b,
            None => return (None, None),
        };
        let html = String::from_utf8_lossy(&html_bytes);

        let icon_url = match extract_play_icon_url(&html) {
            Some(u) => u,
            None => return (None, None),
        };

        let bytes = match fetch_url_bytes(&icon_url) {
            Some(b) => b,
            None => return (None, None),
        };

        if let Ok(img) = image::load_from_memory(&bytes) {
            let resized = img.resize_exact(48, 48, FilterType::Lanczos3);
            if resized.save_with_format(&png_path, ImageFormat::Png).is_ok() {
                let _ = resized.save_with_format(&ico_path, ImageFormat::Ico);
                return (
                    Some(png_path),
                    if ico_path.exists() { Some(ico_path) } else { None },
                );
            }
        }
        (None, None)
    }
}

fn fetch_url_bytes(url: &str) -> Option<Vec<u8>> {
    let out = Command::new("curl.exe")
        .args(["-sL", "--max-time", "5", "-A", "Mozilla/5.0", url])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() && !out.stdout.is_empty() {
        Some(out.stdout)
    } else {
        None
    }
}

fn extract_play_icon_url(html: &str) -> Option<String> {
    if let Some(idx) = html.find("property=\"og:image\"") {
        let slice = &html[idx..html.len().min(idx + 500)];
        if let Some(cidx) = slice.find("content=\"") {
            let rest = &slice[cidx + 9..];
            if let Some(end) = rest.find('"') {
                let url = &rest[..end];
                if url.starts_with("http") {
                    return Some(url.to_string());
                }
            }
        }
    }
    if let Some(idx) = html.find("https://play-lh.googleusercontent.com/") {
        let rest = &html[idx..];
        let end = rest
            .find(|c: char| c == '"' || c == '\'' || c == ' ' || c == '<')
            .unwrap_or(rest.len().min(200));
        let mut url = rest[..end].to_string();
        if let Some(eq) = url.find('=') {
            url.truncate(eq);
            url.push_str("=s128");
        }
        return Some(url);
    }
    None
}
