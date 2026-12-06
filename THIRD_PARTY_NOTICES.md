# Third-Party Notices

Standalone release builds of **AndroidFloat** embed pre-built binaries from the following open-source projects (extracted at runtime into `%LOCALAPPDATA%\AndroidFloat\scrcpy-5.0.1\`):

1. **scrcpy** (v5.0.1) — https://github.com/Genymobile/scrcpy  
   Licensed under the Apache License, Version 2.0.
2. **Android Debug Bridge (`adb`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`)** — Android Open Source Project  
   Licensed under the Apache License, Version 2.0.
3. **SDL3 (`SDL3.dll`)** — https://www.libsdl.org/  
   Licensed under the zlib License.
4. **FFmpeg (`avcodec-63.dll`, `avformat-63.dll`, `avutil-61.dll`, `swresample-7.dll`)** — https://ffmpeg.org/  
   Licensed under the LGPL v2.1+ / GPL (as distributed in the official `scrcpy-win64` release).
5. **libusb (`libusb-1.0.dll`)** — https://libusb.info/  
   Licensed under the LGPL v2.1.

Rust crate dependencies (`windows`, `serde`, `serde_json`, `zip`, `image`) are licensed under MIT / Apache-2.0.
