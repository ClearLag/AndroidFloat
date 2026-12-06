use windows::core::{Interface, GUID};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

fn with_audio_session<F>(pid: u32, f: F) -> bool
where
    F: FnOnce(&ISimpleAudioVolume) -> bool,
{
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                Ok(e) => e,
                Err(_) => return false,
            };
        let device = match enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
            Ok(d) => d,
            Err(_) => return false,
        };
        let mgr: IAudioSessionManager2 = match device.Activate(CLSCTX_ALL, None) {
            Ok(m) => m,
            Err(_) => return false,
        };
        let session_enum = match mgr.GetSessionEnumerator() {
            Ok(s) => s,
            Err(_) => return false,
        };
        let count = match session_enum.GetCount() {
            Ok(c) => c,
            Err(_) => return false,
        };

        for i in 0..count {
            if let Ok(ctrl) = session_enum.GetSession(i) {
                if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                    if let Ok(spid) = ctrl2.GetProcessId() {
                        if spid == pid {
                            if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                                return f(&vol);
                            }
                        }
                    }
                }
            }
        }
        false
    }
}

pub fn set_process_mute(pid: u32, mute: bool) -> bool {
    with_audio_session(pid, |vol| unsafe {
        vol.SetMute(mute, &GUID::zeroed()).is_ok()
    })
}

pub fn set_process_volume(pid: u32, level: f32) -> bool {
    let clamped = level.clamp(0.0, 1.0);
    with_audio_session(pid, |vol| unsafe {
        vol.SetMasterVolume(clamped, &GUID::zeroed()).is_ok()
    })
}
