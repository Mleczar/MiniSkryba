//! Podgląd sesji audio na domyślnym urządzeniu wyjściowym (do testów wyciszania).
//! Użycie: cargo run --release --example audio_sessions
//! Wypisuje: pid, stan (active/inactive/expired), mute (0/1), skrót identyfikatora sesji.
use windows::core::Interface;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired, AudioSessionStateInactive,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

fn state_name(s: windows::Win32::Media::Audio::AudioSessionState) -> &'static str {
    if s == AudioSessionStateActive {
        "active"
    } else if s == AudioSessionStateInactive {
        "inactive"
    } else if s == AudioSessionStateExpired {
        "expired"
    } else {
        "?"
    }
}

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        println!("our_pid\t{}", std::process::id());
        let Ok(enumr) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            eprintln!("brak IMMDeviceEnumerator");
            return;
        };
        let Ok(ep) = enumr.GetDefaultAudioEndpoint(eRender, eConsole) else {
            eprintln!("brak domyślnego urządzenia wyjściowego");
            return;
        };
        let Ok(mgr) = ep.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            eprintln!("brak IAudioSessionManager2");
            return;
        };
        let Ok(sessions) = mgr.GetSessionEnumerator() else {
            return;
        };
        let count = sessions.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl) = sessions.GetSession(i) else { continue };
            let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
            let pid = c2.GetProcessId().unwrap_or(0);
            let st = c2.GetState().map(state_name).unwrap_or("?");
            let id = c2
                .GetSessionInstanceIdentifier()
                .map(|p| p.to_string().unwrap_or_default())
                .unwrap_or_default();
            let mute = c2
                .cast::<ISimpleAudioVolume>()
                .ok()
                .and_then(|sv| sv.GetMute().ok())
                .map(|b| b.as_bool() as u8)
                .unwrap_or(0);
            let short: String = id.chars().rev().take(10).collect::<String>().chars().rev().collect();
            println!("{pid}\t{st}\tmute={mute}\t…{short}");
        }
    }
}
