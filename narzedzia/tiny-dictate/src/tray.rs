//! Tray icon (zasobnik systemowy): lewy klik = pokaż/ukryj nakładkę, prawy klik = menu.
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const CMD_TOGGLE: usize = 1;
const CMD_EXIT: usize = 2;
const CMD_HOTKEY: usize = 3;
const CMD_LOWCPU: usize = 4;
const CMD_FAST_BEAM: usize = 5;
const CMD_ABOUT: usize = 6;
const CMD_TOP: usize = 7;

/// Wbudowana ikona tray (multi-size ICO: 16/20/24/32/48/64, DIB 32-bit).
const APP_ICON: &[u8] = include_bytes!("../assets/ikona.ico");

/// Wybiera z ICO wpis najbliższy żądanemu rozmiarowi (najmniejszy >= desired, inaczej największy).
/// Zwraca (dane DIB, rozmiar wpisu w bajtach).
fn pick_ico_entry(ico: &[u8], desired: usize) -> Option<(&[u8], usize)> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(u8, usize, usize, usize)> = None; // (tier, score, offset, len)
    for i in 0..count {
        let e = 6 + i * 16;
        if e + 16 > ico.len() {
            break;
        }
        let w = if ico[e] == 0 { 256 } else { ico[e] as usize };
        let len = u32::from_le_bytes([ico[e + 8], ico[e + 9], ico[e + 10], ico[e + 11]]) as usize;
        let off = u32::from_le_bytes([ico[e + 12], ico[e + 13], ico[e + 14], ico[e + 15]]) as usize;
        if off + len > ico.len() {
            continue;
        }
        let (tier, score) = if w >= desired {
            (0u8, w - desired)
        } else {
            (1u8, usize::MAX - w)
        };
        if best.map_or(true, |(bt, bs, _, _)| (tier, score) < (bt, bs)) {
            best = Some((tier, score, off, len));
        }
    }
    best.map(|(_, _, off, len)| (&ico[off..off + len], len))
}

unsafe fn load_tray_icon() -> HICON {
    unsafe {
        let desired = (GetSystemMetrics(SM_CXSMICON).max(16)) as usize;
        if let Some((data, len)) = pick_ico_entry(APP_ICON, desired) {
            let h = CreateIconFromResourceEx(data.as_ptr(), len as u32, 1, 0x0003_0000, 0, 0, 0);
            if !h.is_null() {
                return h;
            }
        }
        LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
    }
}

struct Callbacks {
    on_toggle: Box<dyn Fn() + Send + Sync>,
    on_hotkey: Box<dyn Fn() + Send + Sync>,
    on_settings: Box<dyn Fn() + Send + Sync>,
    on_about: Box<dyn Fn() + Send + Sync>,
    on_exit: Box<dyn Fn() + Send + Sync>,
}

/// Stan menu tray (checkboxy): LOW_CPU (Tryb oszczędny), BEAM (Szybkie dekodowanie = beam < 4), TOP (Okno na górze).
static ICON: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static LOW_CPU: AtomicBool = AtomicBool::new(false);
static BEAM: AtomicU8 = AtomicU8::new(4);
static TOP: AtomicBool = AtomicBool::new(false);

pub fn set_preview_ui(low_cpu: bool, beam: u8) {
    LOW_CPU.store(low_cpu, Ordering::SeqCst);
    BEAM.store(beam.clamp(1, 4), Ordering::SeqCst);
}

/// Aktualne ustawienia podglądu: (low_cpu, beam 1–4).
pub fn preview_ui() -> (bool, u8) {
    (LOW_CPU.load(Ordering::SeqCst), BEAM.load(Ordering::SeqCst))
}

pub fn set_window_top(top: bool) {
    TOP.store(top, Ordering::SeqCst);
}

/// Okno przy górnej krawędzi ekranu (true) czy dolnej (false).
pub fn window_top() -> bool {
    TOP.load(Ordering::SeqCst)
}

static CALLBACKS: Mutex<Option<Callbacks>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fire_toggle() {
    if let Ok(guard) = CALLBACKS.lock() {
        if let Some(cb) = guard.as_ref() {
            (cb.on_toggle)();
        }
    }
}

fn fire_exit() {
    if let Ok(guard) = CALLBACKS.lock() {
        if let Some(cb) = guard.as_ref() {
            (cb.on_exit)();
        }
    }
}

fn fire_hotkey() {
    if let Ok(guard) = CALLBACKS.lock() {
        if let Some(cb) = guard.as_ref() {
            (cb.on_hotkey)();
        }
    }
}

fn fire_settings() {
    if let Ok(guard) = CALLBACKS.lock() {
        if let Some(cb) = guard.as_ref() {
            (cb.on_settings)();
        }
    }
}

fn fire_about() {
    if let Ok(guard) = CALLBACKS.lock() {
        if let Some(cb) = guard.as_ref() {
            (cb.on_about)();
        }
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let toggle_label = wide("Pokaż / ukryj okno");
    let hotkey_label = wide("Zmień skrót…");
    let exit_label = wide("Zakończ");
    AppendMenuW(menu, MF_STRING, CMD_TOGGLE, toggle_label.as_ptr());
    AppendMenuW(menu, MF_STRING, CMD_HOTKEY, hotkey_label.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    let lowcpu_label = wide("Tryb oszczędny");
    let lowcpu_flags = MF_STRING | if LOW_CPU.load(Ordering::SeqCst) { MF_CHECKED } else { 0 };
    AppendMenuW(menu, lowcpu_flags, CMD_LOWCPU, lowcpu_label.as_ptr());
    let fast_label = wide("Szybkie dekodowanie");
    let fast_flags = MF_STRING | if BEAM.load(Ordering::SeqCst) < 4 { MF_CHECKED } else { 0 };
    AppendMenuW(menu, fast_flags, CMD_FAST_BEAM, fast_label.as_ptr());
    let top_label = wide("Okno na górze");
    let top_flags = MF_STRING | if TOP.load(Ordering::SeqCst) { MF_CHECKED } else { 0 };
    AppendMenuW(menu, top_flags, CMD_TOP, top_label.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    let about_label = wide("Informacje…");
    AppendMenuW(menu, MF_STRING, CMD_ABOUT, about_label.as_ptr());
    AppendMenuW(menu, MF_STRING, CMD_EXIT, exit_label.as_ptr());
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    }
}

/// Odsiewa podwójny klik na ikonie tray (Windows dosyła drugi WM_LBUTTONUP przy dwukliku):
/// przełączenie działa tylko, gdy od poprzedniego minęło ≥ 300 ms.
static LAST_TRAY_CLICK: Mutex<Option<Instant>> = Mutex::new(None);

fn tray_click_allowed() -> bool {
    match LAST_TRAY_CLICK.lock() {
        Ok(mut last) => {
            let now = Instant::now();
            if let Some(t) = *last {
                if now.duration_since(t) < Duration::from_millis(300) {
                    return false;
                }
            }
            *last = Some(now);
            true
        }
        Err(_) => true,
    }
}

unsafe extern "system" fn tray_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
    match msg {
        WM_TRAY => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                if tray_click_allowed() {
                    fire_toggle();
                }
            } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                show_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                CMD_TOGGLE => fire_toggle(),
                CMD_HOTKEY => fire_hotkey(),
                CMD_LOWCPU => {
                    LOW_CPU.store(!LOW_CPU.load(Ordering::SeqCst), Ordering::SeqCst);
                    fire_settings();
                }
                CMD_FAST_BEAM => {
                    // przełącznik: szybkie dekodowanie = beam 1, pełna dokładność = beam 4
                    let cur = BEAM.load(Ordering::SeqCst);
                    BEAM.store(if cur < 4 { 4 } else { 1 }, Ordering::SeqCst);
                    fire_settings();
                }
                CMD_TOP => {
                    TOP.store(!TOP.load(Ordering::SeqCst), Ordering::SeqCst);
                    fire_settings();
                }
                CMD_ABOUT => fire_about(),
                CMD_EXIT => {
                    PostQuitMessage(0);
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    }
}

/// Tworzy ikonę w zasobniku w osobnym wątku z własną pętlą komunikatów.
pub fn spawn(
    tooltip: &str,
    on_toggle: impl Fn() + Send + Sync + 'static,
    on_hotkey: impl Fn() + Send + Sync + 'static,
    on_settings: impl Fn() + Send + Sync + 'static,
    on_about: impl Fn() + Send + Sync + 'static,
    on_exit: impl Fn() + Send + Sync + 'static,
) {
    if let Ok(mut guard) = CALLBACKS.lock() {
        *guard = Some(Callbacks {
            on_toggle: Box::new(on_toggle),
            on_hotkey: Box::new(on_hotkey),
            on_settings: Box::new(on_settings),
            on_about: Box::new(on_about),
            on_exit: Box::new(on_exit),
        });
    }
    let tooltip: Vec<u16> = wide(tooltip);

    thread::spawn(move || unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("MiniSkrybaTrayClass");
        let hicon = load_tray_icon();
        ICON.store(hicon, Ordering::SeqCst);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(tray_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: hicon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }

        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = hicon;
        let n = tooltip.len().min(nid.szTip.len());
        nid.szTip[..n].copy_from_slice(&tooltip[..n]);
        Shell_NotifyIconW(NIM_ADD, &nid);

        let taskbar_created_msg = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let mut message: MSG = std::mem::zeroed();
        loop {
            let got = GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
            if got <= 0 {
                break;
            }
            if taskbar_created_msg != 0 && message.message == taskbar_created_msg {
                Shell_NotifyIconW(NIM_ADD, &nid);
            } else {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        Shell_NotifyIconW(NIM_DELETE, &nid);
        fire_exit();
    });
}

/// Zwalnia ikonę tray przy zamykaniu aplikacji (wywoływane z callbacku „Zakończ").
pub fn cleanup() {
    let p = ICON.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !p.is_null() {
        unsafe {
            DestroyIcon(p);
        }
    }
}
