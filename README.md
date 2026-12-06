# AndroidFloat

> **Run any Android app as a native floating window on Windows — no emulator, no phone screen wake-up, single ~12 MB standalone `.exe`.**  
> **Jalankan aplikasi Android apa saja sebagai jendela melayang native di Windows — tanpa emulator, layar HP tetap mati, cukup 1 file `.exe` mandiri (~12 MB).**

---

## English

### Overview

**AndroidFloat** is a lightweight, native Rust + Win32 launcher built on top of [`scrcpy`](https://github.com/Genymobile/scrcpy) virtual displays (`--new-display`). Instead of mirroring your entire phone inside a heavy desktop shell, AndroidFloat launches individual Android apps (like Gojek, WhatsApp, YouTube, Shopee, etc.) directly as independent floating Windows windows — while your phone's physical screen stays off.

The release binary bundles `scrcpy 5.0.1` and `adb` inside a single self-extracting executable (~12 MB), requiring **no .NET runtime** and **no manual setup** on any Windows 10/11 PC.

### Features

- **System Tray + Global Hotkey (`Ctrl + Alt + A`)** — Instant dark popup launcher with live search, pinned favorites, and Enter-to-launch.
- **Native Floating App Windows** — Each app opens in its own floating window with its real Android app icon injected into the Windows titlebar & taskbar.
- **Auto-Adapting Portrait & Tablet Landscape** — Portrait automatically adapts to any connected phone's native resolution & DPI (`--new-display`); Landscape uses a crisp `1920×1080 / 320 DPI` layout with clean orientation restart.
- **Floating Mini Nav Bar (Minimizable)** — Automatically tracks each app window and hides cleanly in fullscreen:
  - `◀` Back, `●` Home, `▢` Recents
  - `↻ P` / `↻ L` Portrait ↔ Landscape toggle with live orientation indicator
  - `📷` Instant Screenshot (copies directly to Windows Clipboard + saves PNG to `Pictures\AndroidFloat\`)
  - `⛶` True Fullscreen (`Esc` or `Alt + F` to exit)
  - `📌` Always on Top toggle
  - `🔊 / 🔇` Instant Per-App Mute & Volume Slider via Windows Core Audio API (without restarting `scrcpy`)
  - `🌙` Turn off physical phone screen
  - `−` Minimize bar into a tiny `▲ Nav` pill
- **Smart Audio Management** — Automatically boosts `remote_submix` audio to 100% for loud PC playback and restores your phone's original speaker volume when all floating windows close.
- **USB + 1-Click Wireless ADB + Auto-Reconnect** — Switch from USB to Wi-Fi in one click (reads `wlan0` IP directly), pair new Android 11+ devices wirelessly without a cable (`🔗 Pair`), and auto-reconnect on startup or wake from sleep.
- **Stream Quality Presets** — Cycle between `Lancar 4M` (Wi-Fi friendly), `Seimbang 8M`, and `Tajam 16M` (60 FPS).
- **Mirror Main Phone Screen** — One-click full phone screen mirror from the launcher or System Tray.
- **Autostart with Windows** — Toggle directly from the System Tray right-click menu (no admin rights required).
- **Per-App Profiles & Desktop Shortcuts** — Save custom settings per app (`⚙`) and pin native `.lnk` shortcuts (`↗`) to your Windows Desktop.

### Quick Start

1. Download **`AndroidFloat.exe`** from the [Releases](../../releases) page.
2. On your Android phone, enable **Developer Options → USB Debugging** *(Xiaomi / HyperOS users: also enable **USB debugging (Security settings)** so mouse clicks work)*.
3. Connect your phone via USB (or click **`🔗 Pair`** for cable-free Android 11+ Wireless Debugging).
4. Double-click **`AndroidFloat.exe`** — press **`Ctrl + Alt + A`** anytime to launch an app!

### Build from Source

Requires Rust (`x86_64-pc-windows-gnu` or `x86_64-pc-windows-msvc`).

```powershell
# 1. Place scrcpy-win64 binaries into assets/scrcpy-bundle.zip (or run the helper script)
.\scripts\prepare-scrcpy.ps1 -ScrcpyDir "C:\scrcpy-win64-v5.0.1"

# 2. Build release binary
cargo build --release
```

The standalone executable will be generated at `target\release\AndroidFloat.exe`.

---

## Bahasa Indonesia

### Ringkasan

**AndroidFloat** adalah launcher ringan berbahan **Rust + Win32 native** yang memanfaatkan fitur *virtual display* (`--new-display`) dari [`scrcpy`](https://github.com/Genymobile/scrcpy). Aplikasi Android favoritmu (Gojek, WhatsApp, YouTube, Shopee, dll.) langsung terbuka sebagai **jendela melayang mandiri di Windows** tanpa emulator dan tanpa menyalakan layar fisik HP.

Versi rilisnya sudah membundel `scrcpy 5.0.1` + `adb` dalam **1 file `.exe` utuh (~12 MB)** — gak perlu install .NET dan gak perlu setup manual di PC Windows 10/11 mana pun.

### Fitur Utama

- **System Tray + Hotkey (`Ctrl + Alt + A`)** — Popup pencarian app gelap dengan daftar Favorit (Pin) dan Enter langsung buka.
- **Jendela Melayang + Logo Asli** — Tiap app muncul melayang dengan ikon asli Android di titlebar & taskbar Windows.
- **Portrait Auto-Adapt & Landscape Rapi** — Portrait otomatis menyesuaikan resolusi & DPI asli HP apa pun yang terhubung; Landscape pakai skala tablet `1920×1080 / 320 DPI`.
- **Mini Nav Bar (Bisa Di-minimize)** — Mengikuti tiap window app dan otomatis ngumpet pas fullscreen:
  - `◀` Back, `●` Home, `▢` Recents
  - `↻ P` / `↻ L` Indikator & tombol putar Portrait ↔ Landscape
  - `📷` Screenshot cepat (langsung masuk Clipboard Windows tinggal `Ctrl + V` + simpan ke `Pictures\AndroidFloat\`)
  - `⛶` True Fullscreen (keluar pakai `Esc` atau `Alt + F`)
  - `📌` Always on Top
  - `🔊 / 🔇` Mute & Slider Volume per-app secara instan (tanpa restart `scrcpy`)
  - `🌙` Matikan layar fisik HP
  - `−` Minimize menjadi tombol mungil `▲ Nav`
- **USB, 1-Klik Wi-Fi, Pairing Tanpa Kabel & Auto-Reconnect** — Pindah ke Wi-Fi 1 klik, pairing HP Android 11+ tanpa kabel (`🔗 Pair`), dan otomatis nyambung ulang pas PC nyala atau bangun dari sleep.
- **Preset Kualitas Stream** — Pilih cepat `Lancar 4M` (enteng buat Wi-Fi), `Seimbang 8M`, atau `Tajam 16M`.
- **Mirror Layar Utama HP** & **Mulai Otomatis bareng Windows** (centang langsung dari menu klik-kanan System Tray).

### Cara Pakai

1. Download **`AndroidFloat.exe`** di halaman [Releases](../../releases).
2. Aktifkan **USB Debugging** di Developer Options HP *(pengguna Xiaomi / HyperOS: aktifkan juga **USB debugging (Security settings)** agar klik mouse merespons)*.
3. Colok kabel USB (atau klik **`🔗 Pair`** untuk Wireless Debugging Android 11+ tanpa kabel).
4. Klik 2x **`AndroidFloat.exe`** dan pencet **`Ctrl + Alt + A`** kapan saja untuk membuka app!

---

## License & Third-Party Notices

- **AndroidFloat** source code is licensed under the **[MIT License](LICENSE)**.
- Pre-built standalone releases bundle third-party open-source binaries (`scrcpy`, `adb`, `SDL3`, `FFmpeg`, `libusb`). See **[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)** for full license details and credits.
