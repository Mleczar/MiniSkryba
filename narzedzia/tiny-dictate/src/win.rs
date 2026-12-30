//! Pomocnicze Win32 dla nakładki: pokazywanie/ukrywanie okna bez zabierania fokusu,
//! wybudzanie pętli UI z obcego wątku oraz wklejanie tekstu (schowek + Ctrl+V).

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_HIDE, SW_SHOW,
    SW_SHOWNOACTIVATE,
};

fn wide_title() -> Vec<u16> {
    "miniskryba-overlay\0".encode_utf16().collect()
}

/// Wątek „ui-wake”: ukryte okno nie dostaje WM_PAINT/RedrawRequested, więc samo
/// `Context::request_repaint()` z obcego wątku nie wybudza pętli eframe - trzeba pokazać okno.
/// Robi to jeden pomocniczy wątek, żeby hook myszy i callback tray nie robiły blokujących
/// wywołań Win32 (ShowWindow czeka na wątek okna).
static WAKE_TX: OnceLock<Sender<eframe::egui::Context>> = OnceLock::new();

fn wake_channel() -> &'static Sender<eframe::egui::Context> {
    WAKE_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<eframe::egui::Context>();
        let _ = thread::Builder::new().name("ui-wake".into()).spawn(move || {
            for ctx in rx {
                unsafe {
                    let title = wide_title();
                    let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                    if !hwnd.is_null() && IsWindowVisible(hwnd) == 0 {
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                }
                ctx.request_repaint();
            }
        });
        tx
    })
}

/// Wybudza pętlę UI z innego wątku (hook myszy, tray, wątek skrótu). Nie blokuje wołającego.
pub fn wake_ui(ctx: &eframe::egui::Context) {
    let _ = wake_channel().send(ctx.clone());
}

/// Pokazuje okno i oddaje mu fokus (tryb zmiany skrótu).
pub fn focus_overlay() {
    unsafe {
        let title = wide_title();
        let h = FindWindowW(std::ptr::null(), title.as_ptr());
        if !h.is_null() {
            ShowWindow(h, SW_SHOW);
            SetForegroundWindow(h);
        }
    }
}

pub fn set_window_visible(visible: bool) {
    unsafe {
        let title = wide_title();
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

/// Wkleja `text` do aktywnego okna (Ctrl+V); tekst zostaje w schowku.
/// Gdy schowek jest chwilowo zajęty przez inny proces, ponawia zapis (5 × 40 ms);
/// po niepowodzeniu nic nie jest wklejane i wraca opis błędu.
pub fn inject_text_windows(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|e| format!("Nie udało się otworzyć schowka ({})", e))?;
    let mut last_err = String::new();
    let mut written = false;
    for attempt in 0..5 {
        match clipboard.set_text(text) {
            Ok(()) => {
                written = true;
                break;
            }
            Err(e) => {
                last_err = e.to_string();
                if attempt < 4 {
                    thread::sleep(Duration::from_millis(40));
                }
            }
        }
    }
    if !written {
        return Err(format!("Nie udało się wkleić - schowek zajęty ({})", last_err));
    }
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| format!("Nie udało się wysłać Ctrl+V ({}). Tekst jest w schowku", e))?;
    let ctrl = Key::Control;
    let v = Key::Unicode('v');
    let _ = enigo.key(ctrl, Direction::Press);
    let _ = enigo.key(v, Direction::Click);
    let _ = enigo.key(ctrl, Direction::Release);
    Ok(())
}
