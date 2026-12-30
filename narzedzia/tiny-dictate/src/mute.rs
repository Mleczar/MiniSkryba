//! Wyciszanie innych aplikacji na czas nagrywania (WASAPI, per-sesja).
//!
//! Na `start()` wyszukujemy wszystkie aktywne sesje audio na domyślnym urządzeniu wyjściowym
//! (poza własnym procesem) i wyciszamy je przez `ISimpleAudioVolume::SetMute(true)`.
//! Co ~0,6 s ponawiamy skan (żeby wyciszyć sesje, które ruszyły w trakcie nagrywania).
//! `restore()` przywraca tylko te sesje, które same wyciszyliśmy (te już wyciszone przez
//! użytkownika zostają wyciszone). Własny dźwięk start/stop gra w sesji naszego procesu,
//! więc go nie dotykamy.
//!
//! Wszystko dzieje się na osobnym wątku z własną inicjalizacją COM (MTA) — obiekty COM nie
//! wędrują między wątkami.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use windows::core::Interface;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

enum Cmd {
    Start,
    Restore,
    RestoreSync(Sender<()>),
}

static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

fn sender() -> &'static Mutex<Sender<Cmd>> {
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Cmd>();
        thread::Builder::new()
            .name("audio-mute".into())
            .spawn(move || worker(rx))
            .ok();
        Mutex::new(tx)
    })
}

/// Zaczyna cyklicznie wyciszać obce sesje audio (idempotentne).
pub fn start() {
    if let Ok(tx) = sender().lock() {
        let _ = tx.send(Cmd::Start);
    }
}

/// Przywraca dźwięk wyciszonym sesjom (asynchronicznie).
pub fn restore() {
    if let Ok(tx) = sender().lock() {
        let _ = tx.send(Cmd::Restore);
    }
}

/// Przywraca dźwięk i czeka na potwierdzenie (do użycia przed zakończeniem procesu).
pub fn restore_blocking() {
    if let Ok(tx) = sender().lock() {
        let (ack_tx, ack_rx) = mpsc::channel::<()>();
        if tx.send(Cmd::RestoreSync(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(Duration::from_millis(800));
        }
    }
}

fn worker(rx: mpsc::Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut muted: HashMap<String, ISimpleAudioVolume> = HashMap::new();
    let mut active = false;

    loop {
        let cmd = if active {
            match rx.recv_timeout(Duration::from_millis(600)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        };

        match cmd {
            Some(Cmd::Start) => {
                active = true;
                unsafe { mute_new_sessions(&mut muted) };
            }
            Some(Cmd::Restore) => {
                active = false;
                unsafe { unmute_all(&mut muted) };
            }
            Some(Cmd::RestoreSync(ack)) => {
                active = false;
                unsafe { unmute_all(&mut muted) };
                let _ = ack.send(());
            }
            None => {
                if active {
                    unsafe { mute_new_sessions(&mut muted) };
                }
            }
        }
    }
}

/// Wycisza aktywne sesje audio obcych procesów (te, których jeszcze nie wyciszyliśmy).
unsafe fn mute_new_sessions(muted: &mut HashMap<String, ISimpleAudioVolume>) {
    unsafe {
        let Ok(enumr) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };
        let Ok(ep) = enumr.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return;
        };
        let Ok(mgr) = ep.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return;
        };
        let Ok(sessions) = mgr.GetSessionEnumerator() else {
            return;
        };
        let Ok(count) = sessions.GetCount() else {
            return;
        };
        let me = std::process::id();

        for i in 0..count {
            let Ok(ctrl) = sessions.GetSession(i) else {
                continue;
            };
            let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = c2.GetProcessId() else {
                continue;
            };
            if pid == me {
                continue; // własne beepy zostają słyszalne
            }
            let Ok(state) = c2.GetState() else {
                continue;
            };
            if state != AudioSessionStateActive {
                continue;
            }
            // Klucz sesji: identyfikator instancji; gdy go nie ma (błąd/nie-UTF16) — unikalny po pid+i,
            // żeby dwie sesje nie dzieliły klucza "" i nie ginęła druga z nich.
            let key = match c2.GetSessionInstanceIdentifier() {
                Ok(pw) => pw.to_string().unwrap_or_else(|_| format!("pid:{pid}:{i}")),
                Err(_) => format!("pid:{pid}:{i}"),
            };
            if muted.contains_key(&key) {
                continue;
            }
            let Ok(sv) = c2.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            // Nie ruszamy sesji, które użytkownik już miał wyciszone (jego wybór).
            if sv.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            if sv.SetMute(true, std::ptr::null()).is_ok() {
                muted.insert(key, sv);
            }
        }
    }
}

/// Przywraca dźwięk sesjom, które wyciszyliśmy.
unsafe fn unmute_all(muted: &mut HashMap<String, ISimpleAudioVolume>) {
    for (_, sv) in muted.drain() {
        unsafe {
            let _ = sv.SetMute(false, std::ptr::null());
        }
    }
}
