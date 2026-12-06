use crate::config::AppConfig;
use std::fs;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use zip::ZipArchive;

static SCRCPY_BUNDLE: &[u8] = include_bytes!("../assets/scrcpy-bundle.zip");
static APP_ICO: &[u8] = include_bytes!("../assets/app.ico");

pub struct BundledPaths {
    pub scrcpy_dir: PathBuf,
    pub scrcpy_exe: PathBuf,
    pub adb_exe: PathBuf,
    pub app_ico: PathBuf,
}

pub fn ensure_extracted() -> Result<BundledPaths, String> {
    let data_dir = AppConfig::data_dir();
    let app_ico = data_dir.join("app.ico");
    if !app_ico.exists() {
        let _ = fs::write(&app_ico, APP_ICO);
    }

    let scrcpy_dir = data_dir.join("scrcpy-5.0.1");
    let scrcpy_exe = scrcpy_dir.join("scrcpy.exe");
    let adb_exe = scrcpy_dir.join("adb.exe");
    let server = scrcpy_dir.join("scrcpy-server");

    if !scrcpy_exe.exists() || !adb_exe.exists() || !server.exists() {
        fs::create_dir_all(&scrcpy_dir).map_err(|e| format!("Gagal buat folder scrcpy: {e}"))?;
        let reader = Cursor::new(SCRCPY_BUNDLE);
        let mut archive = ZipArchive::new(reader).map_err(|e| format!("Bundle zip rusak: {e}"))?;
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).map_err(|e| format!("Gagal baca zip: {e}"))?;
            let out_name = match file.enclosed_name() {
                Some(p) => p.to_owned(),
                None => continue,
            };
            let out_path = scrcpy_dir.join(out_name);
            if file.is_dir() {
                let _ = fs::create_dir_all(&out_path);
            } else {
                if let Some(parent) = out_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let mut buf = Vec::with_capacity(file.size() as usize);
                file.read_to_end(&mut buf).map_err(|e| format!("Gagal ekstrak: {e}"))?;
                fs::write(&out_path, &buf).map_err(|e| format!("Gagal tulis file: {e}"))?;
            }
        }
    }

    Ok(BundledPaths {
        scrcpy_dir,
        scrcpy_exe,
        adb_exe,
        app_ico,
    })
}
