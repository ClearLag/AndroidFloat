# AndroidFloat

> **Run any Android app as a native floating window on Windows — no emulator, no phone screen wake-up, live battery/temp/CPU monitor, single ~12 MB standalone `.exe`.**  
> **Jalankan aplikasi Android apa saja sebagai jendela melayang native di Windows — tanpa emulator, layar HP tetap mati, dilengkapi monitor baterai/suhu/CPU, cukup 1 file `.exe` mandiri (~12 MB).**

---

## English

### Overview

**AndroidFloat** is a lightweight, native Rust + Win32 launcher built on top of [`scrcpy`](https://github.com/Genymobile/scrcpy) virtual displays (`--new-display`). Instead of mirroring your entire phone inside a heavy desktop shell, AndroidFloat launches individual Android apps (like Gojek, WhatsApp, YouTube, Shopee, etc.) directly as independent floating Windows windows — while your phone's physical screen stays off.

The release binary bundles `scrcpy 5.1` and `adb 37.0.4` inside a single self-extracting executable (~12.4 MB) with an embedded native Windows icon — requiring **no .NET runtime**, **no `windres`**, and **no manual setup** on any Windows 10/11 PC.

### Features

- **Dark Obsidian-Violet Launcher (`Ctrl + Alt + A`)** — Instant System Tray popup styled with native Windows 11 `Segoe Fluent Icons`, live search, icon-only Favorites rail (up to 8 pinned apps), and Enter-to-launch.
- **Live Phone Health & Telemetry** — Ultra-lightweight shared 8-second ADB poller (zero polling when idle):
  - **Launcher Telemetry Card**: Battery % + charging indicator + battery temperature, CPU usage % + CPU temperature, and RAM usage with a progress bar.
  - **Floating Mini Nav Bar**: Compact Battery & CPU pills with automatic overheating & low-battery color alerts (amber ≥40°C / ≤20%, red ≥44°C / ≤15%).
- **Native Floating App Windows** — Each app opens in its own floating window with its real Android app icon injected into the Windows titlebar & taskbar.
- **Auto-Adapting Portrait & Tablet Landscape** — Portrait automatically adapts to any connected phone's native resolution & DPI (`--new-display`); Landscape uses a crisp `1920×1080 / 320 DPI` layout with clean orientation restart.
- **Compact 2-Row Floating Mini Nav Bar (Minimizable)** — Sleek `330×58 px` double-buffered zero-flicker dock using `Segoe Fluent Icons` that sits cleanly under portrait windows without overhang and hides in fullscreen:
  - **Context-Aware Navigation**: Clean `Back` button in single-app mode; `Back`, `Home`, and `Recents` automatically shown in Mirror Main Screen mode.
  - **Rotate (`P` / `L`)**: Portrait ↔ Landscape toggle with live orientation indicator.
  - **Instant Screenshot**: Captures the virtual display window directly on Windows, copies to Clipboard + saves PNG to `Pictures\AndroidFloat\`.
  - **True Fullscreen**: Exit anytime with `Esc` or `Alt + F`.
  - **Per-App Audio Control**: Instant Mute & rounded Volume Slider via Windows Core Audio API (without restarting `scrcpy`).
  - **Always on Top**, **Turn Off Physical Phone Screen**, **Live Battery & CPU Pills**, and **Minimize** into a compact `Nav` pill.
- **Smart Audio Management** — Automatically boosts `remote_submix` audio to 100% for loud PC playback and restores your phone's original speaker volume when all floating windows close.
- **USB + 1-Click Wireless ADB + Auto-Reconnect** — Switch from USB to Wi-Fi in one click (reads `wlan0` IP directly), pair new Android 11+ devices wirelessly without a cable (`Pair`), and auto-reconnect on startup or wake from sleep.
- **Stream Quality Presets** — Cycle between `Lancar 4M` (Wi-Fi friendly), `Seimbang 8M`, and `Tajam 16M` (60 FPS).
- **Mirror Main Phone Screen** — One-click full phone screen mirror from the launcher or System Tray.
- **Autostart with Windows** — Toggle directly from the System Tray right-click menu (no admin rights required).
- **Per-App Profiles & Desktop Shortcuts** — Save custom settings per app and pin native `.lnk` shortcuts to your Windows Desktop.

### Quick Start

1. Download **`AndroidFloat.exe`** from the [Releases](../../releases) page.
2. On your Android phone, enable **Developer Options → USB Debugging** *(Xiaomi / HyperOS users: also enable **USB debugging (Security settings)** so mouse clicks work)*.
3. Connect your phone via USB (or click **`Pair`** for cable-free Android 11+ Wireless Debugging).
4. Double-click **`AndroidFloat.exe`** — press **`Ctrl + Alt + A`** anytime to launch an app!

### Build from Source

Requires Rust (`x86_64-pc-windows-gnu` or `x86_64-pc-windows-msvc`). `build.rs` embeds `assets/app.ico` natively via a pure-Rust COFF generator when `windres` is not present.

```powershell
# 1. Place scrcpy-win64 binaries into assets/scrcpy-bundle.zip (or run the helper script)
.\scripts\prepare-scrcpy.ps1 -ScrcpyDir "C:\scrcpy-win64-v5.1"

# 2. Build release binary
cargo build --release
```

The standalone executable will be generated at `target\release\AndroidFloat.exe`.

---

## Bahasa Indonesia

### Ringkasan

**AndroidFloat** adalah launcher ringan berbahan **Rust + Win32 native** yang memanfaatkan fitur *virtual display* (`--new-display`) dari [`scrcpy`](https://github.com/Genymobile/scrcpy). Aplikasi Android favoritmu (Gojek, WhatsApp, YouTube, Shopee, dll.) langsung terbuka sebagai **jendela melayang mandiri di Windows** tanpa emulator dan tanpa menyalakan layar fisik HP.

Versi rilisnya sudah membundel `scrcpy 5.1` + `adb 37.0.4` dalam **1 file `.exe` utuh (~12,4 MB)** lengkap dengan ikon aplikasi native — gak perlu install .NET dan gak perlu setup manual di PC Windows 10/11 mana pun.

### Fitur Utama

- **Launcher Dark Obsidian-Violet (`Ctrl + Alt + A`)** — Popup pencarian cepat dengan ikon native Windows 11 (`Segoe Fluent Icons`), deretan logo app Favorit (hingga 8 app), dan Enter langsung buka.
- **Monitor Kesehatan HP Real-Time** — Ringan (~0% beban, polling bersama tiap 8 detik & berhenti otomatis saat idle):
  - **Telemetry Card di Launcher**: Baterai % + status cas + suhu baterai, penggunaan CPU % + suhu CPU, serta RAM lengkap dengan progress bar.
  - **Floating Mini Nav Bar**: Pill mungil Baterai & CPU yang otomatis berubah **kuning** (≥40°C / ≤20%) atau **merah** (≥44°C / ≤15%) jika HP mulai kepanasan.
- **Jendela Melayang + Logo Asli** — Tiap app muncul melayang dengan ikon asli Android di titlebar & taskbar Windows.
- **Portrait Auto-Adapt & Landscape Rapi** — Portrait otomatis menyesuaikan resolusi & DPI asli HP apa pun yang terhubung; Landscape pakai skala tablet `1920×1080 / 320 DPI`.
- **Floating Mini Nav Bar 2-Baris Ramping (Bisa Di-minimize)** — Dock kompak `330×58 px` yang pas di bawah jendela portrait tanpa melebar, bebas kedip (*double-buffered*), dan otomatis ngumpet pas fullscreen:
  - **Navigasi Kontekstual**: Tombol `Back` bersih di mode 1 app; `Back`, `Home`, & `Recents` otomatis muncul di mode Mirror Layar Utama HP.
  - **Rotate (`P` / `L`)**: Indikator & tombol putar Portrait ↔ Landscape.
  - **Screenshot Instan**: Capture langsung jendela virtual display di Windows, masuk Clipboard (`Ctrl + V`) + simpan PNG ke `Pictures\AndroidFloat\`.
  - **True Fullscreen**: Keluar kapan saja pakai `Esc` atau `Alt + F`.
  - **Kontrol Audio Instan**: Mute & Slider Volume per-app tanpa restart `scrcpy`.
  - **Always on Top**, **Matikan Layar Fisik HP**, **Pill Baterai & CPU**, dan **Minimize** jadi pill mungil `Nav`.
- **USB, 1-Klik Wi-Fi, Pairing Tanpa Kabel & Auto-Reconnect** — Pindah ke Wi-Fi 1 klik, pairing HP Android 11+ tanpa kabel (`Pair`), dan otomatis nyambung ulang pas PC nyala atau bangun dari sleep.
- **Preset Kualitas Stream** — Pilih cepat `Lancar 4M` (enteng buat Wi-Fi), `Seimbang 8M`, atau `Tajam 16M`.
- **Mirror Layar Utama HP** & **Mulai Otomatis bareng Windows** (centang langsung dari menu klik-kanan System Tray).

### Cara Pakai

1. Download **`AndroidFloat.exe`** di halaman [Releases](../../releases).
2. Aktifkan **USB Debugging** di Developer Options HP *(pengguna Xiaomi / HyperOS: aktifkan juga **USB debugging (Security settings)** agar klik mouse merespons)*.
3. Colok kabel USB (atau klik **`Pair`** untuk Wireless Debugging Android 11+ tanpa kabel).
4. Klik 2x **`AndroidFloat.exe`** dan pencet **`Ctrl + Alt + A`** kapan saja untuk membuka app!

---

## License & Third-Party Notices

- **AndroidFloat** source code is licensed under the **[MIT License](LICENSE)**.
- Pre-built standalone releases bundle third-party open-source binaries (`scrcpy`, `adb`, `SDL3`, `FFmpeg`, `libusb`). See **[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)** for full license details and credits.
