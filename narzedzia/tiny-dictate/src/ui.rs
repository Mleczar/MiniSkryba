use crate::audio;
use crate::config::{AppConfig, HotkeySpec};
use crate::ffi::Models;
use crate::mute;
use crate::preview;
use crate::render;
use crate::sound;
use crate::theme;
use crate::tray;
use crate::win::{inject_text_windows, set_window_visible, wake_ui};
use eframe::egui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};

/// Wynik ostatniej rejestracji skrótu klawiaturowego (wątek skrótu → UI):
/// 0 = brak, 1 = zarejestrowany, 2 = odrzucony (kombinacja zajęta przez inną aplikację).
const REG_NONE: u8 = 0;
const REG_OK: u8 = 1;
const REG_FAILED: u8 = 2;
static HOTKEY_REG_RESULT: AtomicU8 = AtomicU8::new(REG_NONE);
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;
use std::time::Instant;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging as winmsg;

const WM_XBUTTONDOWN: usize = 0x020B;

const BARS: usize = theme::BARS;

/// Czas trwania animacji pojawiania/znikania karty (s).
const ANIM_SECS: f32 = 0.14;
/// Jak długo widać komunikat błędu (s).
const ERROR_SHOW_SECS: f32 = 3.5;

/// Prosi eframe o kolejną klatkę za `ms` milisekund.
fn repaint_in(ctx: &egui::Context, ms: u64) {
    ctx.request_repaint_after(Duration::from_millis(ms));
}

/// Mnoży wszystkie kanały koloru (premultiplied) przez `k` - do zanikania karty.
fn fade(c: egui::Color32, k: f32) -> egui::Color32 {
    if k >= 0.999 {
        return c;
    }
    let a = c.to_array();
    egui::Color32::from_rgba_premultiplied(
        (a[0] as f32 * k) as u8,
        (a[1] as f32 * k) as u8,
        (a[2] as f32 * k) as u8,
        (a[3] as f32 * k) as u8,
    )
}

/// Stan hotkeya w czasie działania aplikacji: rejestracja klawiatury (wątek z pętlą komunikatów),
/// hook myszy (winmsg::WH_MOUSE_LL, zawsze zainstalowany) + tryb przechwytywania nowej kombinacji.
struct HotkeyRt {
    toggle: Arc<AtomicBool>,
    ctx: egui::Context,
    /// Aktywny przycisk myszy jako hotkey: 0x0001 (Mouse4), 0x0002 (Mouse5) albo 0.
    mouse_btn: AtomicU16,
    /// Trwa „Zmień hotkey…”: hook myszy zapisuje przycisk do `captured_mouse` zamiast przełączać.
    capturing: AtomicBool,
    captured_mouse: AtomicU16,
    key_tx: mpsc::Sender<Option<(u32, u32)>>,
    key_tid: AtomicU32,
}

static HOTKEY_RT: OnceLock<HotkeyRt> = OnceLock::new();

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: usize, lparam: isize) -> isize {
    unsafe {
        if code >= 0 {
            if let Some(rt) = HOTKEY_RT.get() {
                let info = &*(lparam as *const winmsg::MSLLHOOKSTRUCT);
                let xb = ((info.mouseData >> 16) & 0xFFFF) as u16;
                if xb == 0x0001 || xb == 0x0002 {
                    if rt.capturing.load(Ordering::SeqCst) {
                        if wparam == WM_XBUTTONDOWN {
                            rt.captured_mouse.store(xb, Ordering::SeqCst);
                            // tylko wybudź UI - bez blokujących wywołań Win32 w hooku
                            wake_ui(&rt.ctx);
                        }
                        return 1;
                    }
                    if rt.mouse_btn.load(Ordering::SeqCst) == xb {
                        if wparam == WM_XBUTTONDOWN {
                            rt.toggle.store(true, Ordering::SeqCst);
                            wake_ui(&rt.ctx);
                        }
                        return 1; // przechwyć przycisk (nie oddawaj do przeglądarki itd.)
                    }
                }
            }
        }
        winmsg::CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

const HOTKEY_ID: i32 = 1;

/// Rejestruje skrót klawiaturowy na wątku skrótu (tam trafiają komunikaty WM_HOTKEY).
fn register_hotkey(mods: u32, vk: u32) -> bool {
    unsafe { RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, vk) != 0 }
}

/// Pętla komunikatów wątku skrótu: `WM_APP + 5` przeładowuje rejestrację z kanału,
/// `WM_HOTKEY` (nasz identyfikator) zgłasza przełączenie nagrywania.
unsafe fn hotkey_message_loop(
    key_rx: &mpsc::Receiver<Option<(u32, u32)>>,
    toggle: &AtomicBool,
    ctx: &egui::Context,
) {
    let mut message: winmsg::MSG = unsafe { std::mem::zeroed() };
    loop {
        let got = unsafe { winmsg::GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if got <= 0 {
            break;
        }
        match message.message {
            m if m == winmsg::WM_APP + 5 => {
                while let Ok(command) = key_rx.try_recv() {
                    unsafe { UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID) };
                    if let Some((mods, vk)) = command {
                        let ok = register_hotkey(mods, vk);
                        HOTKEY_REG_RESULT.store(if ok { REG_OK } else { REG_FAILED }, Ordering::SeqCst);
                        wake_ui(ctx);
                    }
                }
            }
            m if m == winmsg::WM_HOTKEY && message.wParam == HOTKEY_ID as usize => {
                toggle.store(true, Ordering::SeqCst);
                wake_ui(ctx);
            }
            _ => {}
        }
    }
}

/// Zwykła pętla komunikatów wątku hooka myszy (hook działa, dopóki pętla żyje).
unsafe fn dispatch_messages_forever() {
    let mut message: winmsg::MSG = unsafe { std::mem::zeroed() };
    loop {
        let got = unsafe { winmsg::GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if got <= 0 {
            break;
        }
        unsafe {
            winmsg::TranslateMessage(&message);
            winmsg::DispatchMessageW(&message);
        }
    }
}

/// Co zrobić po wyniku rejestracji skrótu z wątku klawiatury (czysta logika - testowalna).
#[derive(Debug, PartialEq, Eq)]
enum RegOutcome {
    /// Nic (brak oczekującej zmiany).
    Nothing,
    /// Rejestracja udana: zapisz nowy skrót do configu.
    SaveNew(String),
    /// Rejestracja nieudana: wróć do starego skrótu i pokaż komunikat.
    Rollback { old: String, error: String },
    /// Rejestracja nieudana, bez poprzedniego skrótu do przywrócenia (np. start programu).
    Error(String),
}

/// Zamienia wynik rejestracji + oczekującą zmianę (stary, nowy) na decyzję.
fn resolve_reg_result(result: u8, pending: &mut Option<(String, String)>) -> RegOutcome {
    match result {
        REG_OK => match pending.take() {
            Some((_, new_hk)) => RegOutcome::SaveNew(new_hk),
            None => RegOutcome::Nothing,
        },
        REG_FAILED => match pending.take() {
            Some((old, _)) => {
                let error = format!("Skrót zajęty przez inną aplikację - zostaje {}", old);
                RegOutcome::Rollback { old, error }
            }
            None => RegOutcome::Error(
                "Skrót zajęty przez inną aplikację - wybierz inny (tray → Zmień skrót)".to_string(),
            ),
        },
        _ => RegOutcome::Nothing,
    }
}

/// Instaluje/zmienia hotkey na żywo (klawiatura ↔ mysz).
fn apply_hotkey(spec: HotkeySpec) {
    if let Some(rt) = HOTKEY_RT.get() {
        let (mouse, cmd) = match spec {
            HotkeySpec::Key { mods, vk } => (0u16, Some((mods, vk))),
            HotkeySpec::Mouse(b) => (if b == 1 { 0x0001 } else { 0x0002 }, None),
        };
        rt.mouse_btn.store(mouse, Ordering::SeqCst);
        let _ = rt.key_tx.send(cmd);
        unsafe {
            winmsg::PostThreadMessageW(rt.key_tid.load(Ordering::SeqCst), winmsg::WM_APP + 5, 0, 0);
        }
    }
}

/// Wynik tłumaczenia zdarzenia klawisza na skrót.
#[derive(Debug, PartialEq, Eq)]
enum KeyCombo {
    Ok(String),
    /// Litera/cyfra/Spacja bez modyfikatora - potrzebny Ctrl/Alt/Shift.
    NeedModifier,
    /// Klawisz, którego nie da się użyć jako skrót (Delete, Tab, interpunkcja…).
    Unsupported,
}

/// Egui-owe zdarzenie klawisza → token zrozumiały dla `AppConfig::parse_win32_hotkey`.
/// Wymaga modyfikatora dla liter/cyfr/Spacji (same F1-F12 oraz Insert mogą być bez modyfikatora).
fn combo_from_key(mods: egui::Modifiers, key: egui::Key) -> KeyCombo {
    use egui::Key as K;
    let tok: &'static str = match key {
        K::Space => "Space",
        K::Insert => "Insert",
        K::Backtick => "Tilde",
        K::F1 => "F1", K::F2 => "F2", K::F3 => "F3", K::F4 => "F4",
        K::F5 => "F5", K::F6 => "F6", K::F7 => "F7", K::F8 => "F8",
        K::F9 => "F9", K::F10 => "F10", K::F11 => "F11", K::F12 => "F12",
        K::Num0 => "0", K::Num1 => "1", K::Num2 => "2", K::Num3 => "3", K::Num4 => "4",
        K::Num5 => "5", K::Num6 => "6", K::Num7 => "7", K::Num8 => "8", K::Num9 => "9",
        K::A => "A", K::B => "B", K::C => "C", K::D => "D", K::E => "E", K::F => "F",
        K::G => "G", K::H => "H", K::I => "I", K::J => "J", K::K => "K", K::L => "L",
        K::M => "M", K::N => "N", K::O => "O", K::P => "P", K::Q => "Q", K::R => "R",
        K::S => "S", K::T => "T", K::U => "U", K::V => "V", K::W => "W", K::X => "X",
        K::Y => "Y", K::Z => "Z",
        _ => return KeyCombo::Unsupported,
    };
    let solo_ok = tok == "Insert" || (tok.starts_with('F') && tok.len() <= 3);
    let mut parts: Vec<&str> = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl");
    }
    if mods.shift {
        parts.push("Shift");
    }
    if mods.alt {
        parts.push("Alt");
    }
    if parts.is_empty() && !solo_ok {
        return KeyCombo::NeedModifier;
    }
    parts.push(tok);
    KeyCombo::Ok(parts.join("+"))
}

pub fn run_overlay(models: Arc<Models>, langs: String, start_open: bool, cfg: AppConfig) -> eframe::Result<()> {
    let exe_dir = crate::app_dir();

    let mut viewport = egui::ViewportBuilder::default();
    viewport = viewport
        .with_inner_size(egui::vec2(cfg.width, cfg.max_height))
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let hotkey_spec = cfg.parse_hotkey();

    eframe::run_native(
        "miniskryba-overlay",
        options,
        Box::new(move |cc| {
            theme::load_fonts(&cc.egui_ctx, &cfg);

            let toggle_req = Arc::new(AtomicBool::new(false));
            let edit_flag = Arc::new(AtomicBool::new(false));
            let settings_flag = Arc::new(AtomicBool::new(false));
            let about_flag = Arc::new(AtomicBool::new(false));
            let cfg_initial = cfg.clone();
            let ctx_app = cc.egui_ctx.clone();

            let (key_tx, key_rx) = mpsc::channel::<Option<(u32, u32)>>();
            let initial_mouse = match hotkey_spec {
                HotkeySpec::Mouse(b) => {
                    if b == 1 {
                        0x0001
                    } else {
                        0x0002
                    }
                }
                HotkeySpec::Key { .. } => 0,
            };
            let _ = key_tx.send(match hotkey_spec {
                HotkeySpec::Key { mods, vk } => Some((mods, vk)),
                HotkeySpec::Mouse(_) => None,
            });
            let _ = HOTKEY_RT.set(HotkeyRt {
                toggle: Arc::clone(&toggle_req),
                ctx: ctx_app.clone(),
                mouse_btn: AtomicU16::new(initial_mouse),
                capturing: AtomicBool::new(false),
                captured_mouse: AtomicU16::new(0),
                key_tx: key_tx.clone(),
                key_tid: AtomicU32::new(0),
            });

            // Klawiatura: rejestracja hotkeya w wątku z pętlą komunikatów; zmiana na żywo przez WM_APP+5
            {
                let ctx_hot = cc.egui_ctx.clone();
                let toggle = Arc::clone(&toggle_req);
                thread::spawn(move || unsafe {
                    if let Some(rt) = HOTKEY_RT.get() {
                        rt.key_tid.store(GetCurrentThreadId(), Ordering::SeqCst);
                    }
                    if let Ok(Some((mods, vk))) = key_rx.try_recv() {
                        let ok = register_hotkey(mods, vk);
                        HOTKEY_REG_RESULT.store(if ok { REG_OK } else { REG_FAILED }, Ordering::SeqCst);
                        wake_ui(&ctx_hot);
                    }
                    hotkey_message_loop(&key_rx, &toggle, &ctx_hot);
                });
            }

            // Mysz: hook WH_MOUSE_LL zainstalowany zawsze (reaguje na przycisk z configu; w trybie zmiany przechwytuje)
            thread::spawn(move || unsafe {
                let hook = winmsg::SetWindowsHookExW(
                    winmsg::WH_MOUSE_LL,
                    Some(mouse_hook_proc),
                    GetModuleHandleW(std::ptr::null()),
                    0,
                );
                if hook.is_null() {
                    return;
                }
                dispatch_messages_forever();
            });

            // Ikona w zasobniku: lewy klik = pokaż/ukryj okno, prawy klik = menu
            {
                let flag = Arc::clone(&toggle_req);
                let ctx_tray = cc.egui_ctx.clone();
                let edit = Arc::clone(&edit_flag);
                let ctx_tray2 = cc.egui_ctx.clone();
                let settings = Arc::clone(&settings_flag);
                let exe_dir_tray = exe_dir.clone();
                let ctx_tray3 = cc.egui_ctx.clone();
                tray::set_window_top(cfg_initial.position.trim().to_lowercase().starts_with("top"));
                let about = Arc::clone(&about_flag);
                let ctx_tray4 = cc.egui_ctx.clone();
                tray::set_preview_ui(cfg_initial.low_cpu, cfg_initial.beam_clamped() as u8);
                tray::spawn(
                    "MiniSkryba - klik: pokaż/ukryj",
                    move || {
                        flag.store(true, Ordering::SeqCst);
                        wake_ui(&ctx_tray);
                    },
                    move || {
                        edit.store(true, Ordering::SeqCst);
                        wake_ui(&ctx_tray2);
                    },
                    move || {
                        let (low, beam) = tray::preview_ui();
                        let _ = crate::config::save_ui_settings(&exe_dir_tray, low, beam as usize);
                        let _ = crate::config::save_position(&exe_dir_tray, tray::window_top());
                        settings.store(true, Ordering::SeqCst);
                        wake_ui(&ctx_tray3);
                    },
                    move || {
                        about.store(true, Ordering::SeqCst);
                        wake_ui(&ctx_tray4);
                    },
                    || {
                        mute::restore_blocking();
                        tray::cleanup();
                        std::process::exit(0);
                    },
                );
            }

            Ok(Box::new(DictateApp::new(
                models,
                langs,
                toggle_req,
                edit_flag,
                settings_flag,
                about_flag,
                start_open,
                cfg,
                exe_dir,
            )))
        }),
    )
}

struct DictateApp {
    models: Arc<Models>,
    langs: String,
    cfg: AppConfig,
    exe_dir: PathBuf,
    toggle_req: Arc<AtomicBool>,
    edit_flag: Arc<AtomicBool>,
    settings_flag: Arc<AtomicBool>,
    about_flag: Arc<AtomicBool>,
    about: bool,
    hotkey_edit: bool,
    hotkey_msg: Option<String>,
    /// Zmiana skrótu klawiaturowego czekająca na wynik rejestracji: (stary, nowy).
    /// Udana → zapis nowego do configu; nieudana → powrót do starego (bez martwego skrótu).
    pending_change: Option<(String, String)>,

    visible: bool,
    always_on: bool,
    recording: bool,
    transcribing: bool,

    mic_stream: Option<cpal::Stream>,
    pcm_rx: Option<Receiver<Vec<f32>>>,
    /// Błędy strumienia mikrofonu w trakcie nagrywania (odłączone urządzenie itp.).
    mic_err_rx: Option<Receiver<String>>,
    pcm: Vec<f32>,
    levels: VecDeque<f32>,
    started_at: Option<Instant>,
    last_sound_at: Instant,

    done_rx: Option<Receiver<Result<String, String>>>,
    last_result: Option<String>,

    cur_h: f32,
    reposition: bool,

    // === podgląd tekstu na żywo (UI, etap 2.1) ===
    preview_tx: Option<mpsc::Sender<Vec<f32>>>,
    preview_rx: Option<Receiver<(String, String)>>,
    preview_confirmed: String,
    preview_dim: String,

    // === stan błędu + animacja pojawiania (UI) ===
    error: Option<(String, Instant)>,
    anim_alpha: f32,
    window_hidden: bool,
}

impl DictateApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        models: Arc<Models>,
        langs: String,
        toggle_req: Arc<AtomicBool>,
        edit_flag: Arc<AtomicBool>,
        settings_flag: Arc<AtomicBool>,
        about_flag: Arc<AtomicBool>,
        always_on: bool,
        cfg: AppConfig,
        exe_dir: PathBuf,
    ) -> Self {
        let max_height0 = cfg.max_height;
        let mut app = Self {
            models,
            langs,
            cfg,
            exe_dir,
            toggle_req,
            edit_flag,
            settings_flag,
            about_flag,
            about: false,
            hotkey_edit: false,
            hotkey_msg: None,
            pending_change: None,
            visible: always_on,
            always_on,
            recording: false,
            transcribing: false,
            mic_stream: None,
            pcm_rx: None,
            mic_err_rx: None,
            pcm: Vec::new(),
            levels: VecDeque::with_capacity(BARS),
            started_at: None,
            last_sound_at: Instant::now(),
            done_rx: None,
            last_result: None,
            cur_h: max_height0,
            reposition: true,
            preview_tx: None,
            preview_rx: None,
            preview_confirmed: String::new(),
            preview_dim: String::new(),
            error: None,
            anim_alpha: if always_on { 1.0 } else { 0.0 },
            window_hidden: false,
        };
        if always_on {
            app.start_recording();
        }
        app
    }

    fn start_recording(&mut self) {
        if self.recording || self.transcribing {
            return;
        }
        self.pcm.clear();
        self.levels.clear();
        self.last_result = None;
        self.error = None;
        self.started_at = Some(Instant::now());
        self.last_sound_at = Instant::now();

        // podgląd na żywo: osobna sesja strumieniowa w tle (finał nadal batch)
        self.preview_confirmed.clear();
        self.preview_dim.clear();
        let (prev_tx, prev_rx) = mpsc::channel::<Vec<f32>>();
        let (prev_ui_tx, prev_ui_rx) = mpsc::channel::<(String, String)>();
        let (low_cpu_now, beam_now) = tray::preview_ui();
        preview::spawn_preview(
            self.models.clone(),
            self.langs.clone(),
            prev_rx,
            prev_ui_tx,
            beam_now as usize,
            low_cpu_now,
        );
        self.preview_tx = Some(prev_tx);
        self.preview_rx = Some(prev_ui_rx);

        let (chunk_tx, chunk_rx) = mpsc::channel::<Vec<f32>>();
        let (mic_err_tx, mic_err_rx) = mpsc::channel::<String>();
        match audio::start_mic_stream(chunk_tx, mic_err_tx) {
            Ok(stream) => {
                self.mic_stream = Some(stream);
                self.pcm_rx = Some(chunk_rx);
                self.mic_err_rx = Some(mic_err_rx);
                self.recording = true;
                for _ in 0..BARS {
                    self.levels.push_back(0.0);
                }
                sound::start();
                if self.cfg.mute_others {
                    mute::start();
                }
            }
            Err(e) => self.show_error(format!("Błąd mikrofonu: {}", e)),
        }
    }

    /// Stan błędu w karcie: pokazuje komunikat przez ~3,5 s, potem karta znika.
    fn show_error(&mut self, msg: impl Into<String>) {
        self.recording = false;
        self.transcribing = false;
        self.mic_stream = None;
        self.pcm_rx = None;
        self.mic_err_rx = None;
        self.pcm.clear();
        self.levels.clear();
        self.started_at = None;
        self.done_rx = None;
        self.stop_preview();
        self.error = Some((msg.into(), Instant::now()));
        if !self.visible {
            self.visible = true;
            self.window_hidden = false;
            set_window_visible(true);
        }
    }

    fn poll_mic(&mut self) {
        if let Some(rx) = &self.pcm_rx {
            while let Ok(chunk) = rx.try_recv() {
                if chunk.is_empty() {
                    continue;
                }
                let sum_sq: f32 = chunk.iter().map(|v| v * v).sum();
                let rms = (sum_sq / chunk.len() as f32).sqrt();
                let level = (rms * 14.0).clamp(0.0, 1.0);
                if rms > 0.01 {
                    self.last_sound_at = Instant::now();
                }
                self.levels.push_back(level);
                while self.levels.len() > BARS {
                    self.levels.pop_front();
                }
                if let Some(tx) = &self.preview_tx {
                    let _ = tx.send(chunk.clone());
                }
                self.pcm.extend_from_slice(&chunk);
            }
        }
    }

    fn poll_preview(&mut self) {
        if let Some(rx) = &self.preview_rx {
            while let Ok((confirmed, dim)) = rx.try_recv() {
                self.preview_confirmed = confirmed;
                self.preview_dim = dim;
            }
        }
    }

    /// Błąd strumienia mikrofonu w trakcie nagrywania (odłączone urządzenie itp.) → karta błędu.
    fn poll_mic_error(&mut self) {
        let err = self.mic_err_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(msg) = err {
            self.show_error(msg);
        }
    }

    fn stop_preview(&mut self) {
        self.preview_tx = None;
        self.preview_rx = None;
        self.preview_confirmed.clear();
        self.preview_dim.clear();
    }

    /// Koniec nagrywania: transkrybuj całość i wklej dopiero teraz (tryb „jak w Handy").
    fn finish_recording(&mut self) {
        if !self.recording {
            return;
        }
        self.recording = false;
        self.mic_stream = None;
        // Dociągnij PCM, który przyszedł od ostatniej klatki UI - inaczej ginie ~33 ms ogona nagrania.
        if let Some(rx) = &self.pcm_rx {
            while let Ok(chunk) = rx.try_recv() {
                if !chunk.is_empty() {
                    self.pcm.extend_from_slice(&chunk);
                }
            }
        }
        self.pcm_rx = None;
        self.mic_err_rx = None;
        self.started_at = None;
        self.stop_preview();
        mute::restore();

        let pcm = std::mem::take(&mut self.pcm);
        let secs = pcm.len() as f32 / 16000.0;
        if secs < 0.35 {
            self.levels.clear();
            if !self.always_on {
                self.visible = false; // chowanie z animacją robi update()
            }
            return;
        }

        let lang = self
            .langs
            .split(',')
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_string();
        if lang.is_empty() {
            self.show_error("Brak języka rozpoznawania - ustaw langs w config.toml");
            return;
        }

        self.transcribing = true;
        sound::stop();
        let (done_tx, done_rx) = mpsc::channel();
        self.done_rx = Some(done_rx);

        let models = self.models.clone();
        let (_, beam_now) = tray::preview_ui();
        thread::spawn(move || {
            match models.transcribe_pcm(&pcm, &lang, beam_now as usize) {
                Ok(text) => {
                    let _ = done_tx.send(Ok(text.trim().to_string()));
                }
                Err(e) => {
                    let _ = done_tx.send(Err(e));
                }
            }
        });
    }

    fn poll_transcription(&mut self) {
        let result = match &self.done_rx {
            Some(rx) => match rx.try_recv() {
                Ok(res) => Some(res),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("wątek transkrypcji zniknął".to_string())),
            },
            None => return,
        };
        if let Some(res) = result {
            self.done_rx = None;
            self.transcribing = false;
            match res {
                Ok(text) if !text.is_empty() => {
                    match inject_text_windows(&text) {
                        Ok(()) => {
                            self.last_result = Some(text);
                            if !self.always_on {
                                self.visible = false; // chowanie z animacją robi update()
                            }
                        }
                        // Schowek zajęty / brak Ctrl+V: tekst nie przepada bez śladu - karta pokazuje błąd.
                        Err(e) => self.show_error(e),
                    }
                }
                Ok(_) => {
                    if !self.always_on {
                        self.visible = false;
                    }
                }
                Err(e) => {
                    self.show_error(format!("Błąd rozpoznawania: {}", e));
                }
            }
        }
    }

    /// Wejście w tryb „Zmień hotkey…”: okno na wierzch + fokus (klawiatura), mysz przechwytywana przez hook.
    fn begin_hotkey_edit(&mut self, ctx: &egui::Context) {
        if self.recording || self.transcribing {
            return;
        }
        self.hotkey_edit = true;
        self.hotkey_msg = None;
        self.visible = true;
        self.window_hidden = false;
        set_window_visible(true);
        if let Some(rt) = HOTKEY_RT.get() {
            rt.capturing.store(true, Ordering::SeqCst);
            rt.captured_mouse.store(0, Ordering::SeqCst);
            // na czas nasłuchu wyrejestruj hotkey klawiaturowy (żeby dało się przechwycić tę samą kombinację)
            HOTKEY_REG_RESULT.store(REG_NONE, Ordering::SeqCst);
            self.pending_change = None;
            let _ = rt.key_tx.send(None);
            unsafe {
                winmsg::PostThreadMessageW(rt.key_tid.load(Ordering::SeqCst), winmsg::WM_APP + 5, 0, 0);
            }
        }
        crate::win::focus_overlay();
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    /// Zakończenie trybu zmiany: zapis nowego hotkeya (opcjonalnie) i przełączenie nasłuchu na żywo.
    fn end_hotkey_edit(&mut self, ctx: &egui::Context, new_hotkey: Option<String>) {
        self.hotkey_edit = false;
        self.hotkey_msg = None;
        if let Some(rt) = HOTKEY_RT.get() {
            rt.capturing.store(false, Ordering::SeqCst);
            rt.captured_mouse.store(0, Ordering::SeqCst);
        }
        if let Some(hk) = new_hotkey {
            let old = self.cfg.hotkey.clone();
            self.cfg.hotkey = hk.clone();
            match self.cfg.parse_hotkey() {
                HotkeySpec::Key { .. } => {
                    // Zapis do configu dopiero po udanej rejestracji; przy porażce wracamy do starego.
                    HOTKEY_REG_RESULT.store(REG_NONE, Ordering::SeqCst);
                    self.pending_change = Some((old, hk));
                }
                HotkeySpec::Mouse(_) => {
                    // Mysz nie wymaga rejestracji - od razu do configu.
                    self.pending_change = None;
                    let _ = crate::config::save_hotkey(&self.exe_dir, &hk);
                }
            }
        }
        apply_hotkey(self.cfg.parse_hotkey());
        if !self.always_on {
            self.visible = false; // chowanie z animacją robi update()
        }
        ctx.request_repaint();
    }

    /// Wynik rejestracji skrótu z wątku klawiatury: OK → zapis nowego do configu,
    /// FAILED → powrót do poprzedniego (żadnego wyrejestrowanego, zajętego skrótu).
    fn on_hotkey_reg_result(&mut self, result: u8) {
        match resolve_reg_result(result, &mut self.pending_change) {
            RegOutcome::Nothing => {}
            RegOutcome::SaveNew(new_hk) => {
                let _ = crate::config::save_hotkey(&self.exe_dir, &new_hk);
            }
            RegOutcome::Rollback { old, error } => {
                self.cfg.hotkey = old;
                apply_hotkey(self.cfg.parse_hotkey());
                if !self.recording && !self.transcribing {
                    self.show_error(error);
                }
            }
            RegOutcome::Error(msg) => {
                if !self.recording && !self.transcribing {
                    self.show_error(msg);
                }
            }
        }
    }

    /// Przechwytywanie nowej kombinacji (klawiatura z egui, mysz z hooka).
    fn poll_hotkey_capture(&mut self, ctx: &egui::Context) {
        let mut chosen: Option<String> = None;
        let mut cancel = false;
        let mut msg: Option<String> = None;
        ctx.input(|i| {
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = ev
                {
                    if *key == egui::Key::Escape {
                        cancel = true;
                        continue;
                    }
                    match combo_from_key(*modifiers, *key) {
                        KeyCombo::Ok(combo) => chosen = Some(combo),
                        KeyCombo::NeedModifier => {
                            msg = Some(
                                "Dodaj modyfikator (Ctrl/Alt/Shift) - same litery/cyfry nie mogą być hotkeyem"
                                    .to_string(),
                            )
                        }
                        KeyCombo::Unsupported => {
                            msg = Some(
                                "Tego klawisza nie można ustawić - użyj litery, cyfry, F1-F12, Insert albo Mouse4/Mouse5"
                                    .to_string(),
                            )
                        }
                    }
                }
            }
        });
        if chosen.is_none() && !cancel {
            if let Some(rt) = HOTKEY_RT.get() {
                let mb = rt.captured_mouse.swap(0, Ordering::SeqCst);
                if mb == 0x0001 {
                    chosen = Some("Mouse4".to_string());
                } else if mb == 0x0002 {
                    chosen = Some("Mouse5".to_string());
                }
            }
        }
        if let Some(m) = msg {
            self.hotkey_msg = Some(m);
        }
        if cancel {
            self.end_hotkey_edit(ctx, None);
        } else if let Some(combo) = chosen {
            self.end_hotkey_edit(ctx, Some(combo));
        }
    }

    fn cancel_and_hide(&mut self) {
        mute::restore();
        if self.transcribing {
            return;
        }
        self.recording = false;
        self.mic_stream = None;
        self.pcm_rx = None;
        self.mic_err_rx = None;
        self.pcm.clear();
        self.levels.clear();
        self.started_at = None;
        self.stop_preview();
        self.visible = false; // chowanie z animacją robi update()
    }

    fn apply_window_geometry(&self, ctx: &egui::Context) {
        if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
            let (x, y) = self.cfg.calc_window_pos(monitor.x, monitor.y, self.cur_h);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
        }
    }
}

impl eframe::App for DictateApp {
    /// Poza pigułką okno jest w pełni przezroczyste.
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let reg_result = HOTKEY_REG_RESULT.swap(REG_NONE, Ordering::SeqCst);
        if reg_result != REG_NONE {
            self.on_hotkey_reg_result(reg_result);
        }
        if self.settings_flag.swap(false, Ordering::SeqCst) {
            let (low, beam) = tray::preview_ui();
            self.cfg.low_cpu = low;
            self.cfg.beam = beam as usize;
            let want_top = tray::window_top();
            let is_top_now = self.cfg.position.trim().to_lowercase().starts_with("top");
            if want_top != is_top_now {
                self.cfg.position = if want_top { "top-center" } else { "bottom-center" }.to_string();
                self.reposition = true;
            }
        }
        if self.about_flag.swap(false, Ordering::SeqCst) {
            if !self.recording && !self.transcribing {
                // Wejście w Informacje w trakcie „Zmień skrót”: domknij tamten tryb (zdejmij capturing
                // i przywróć skrót) - inaczej hook połyka mysz, a skrót zostaje wyrejestrowany.
                if self.hotkey_edit {
                    self.end_hotkey_edit(ctx, None);
                }
                self.about = true;
                self.visible = true;
                self.window_hidden = false;
                set_window_visible(true);
            }
        }
        if self.edit_flag.swap(false, Ordering::SeqCst) {
            self.about = false;
            self.begin_hotkey_edit(ctx);
        }
        if self.hotkey_edit {
            self.poll_hotkey_capture(ctx);
            self.toggle_req.store(false, Ordering::SeqCst);
        } else if self.toggle_req.swap(false, Ordering::SeqCst) {
            if self.about {
                self.about = false;
                if !self.always_on {
                    self.visible = false;
                }
            } else if self.transcribing {
                // w trakcie transkrypcji ignoruj
            } else if self.recording {
                self.finish_recording();
            } else {
                if !self.visible {
                    self.visible = true;
                    self.window_hidden = false;
                    set_window_visible(true);
                }
                self.start_recording();
            }
        }

        // błąd znika po ~3,5 s (potem karta sama się chowa)
        if let Some((_, since)) = &self.error {
            if since.elapsed().as_secs_f32() >= ERROR_SHOW_SECS {
                self.error = None;
                if !self.always_on {
                    self.visible = false;
                }
            }
        }

        // animacja pojawiania / znikania karty (~140 ms)
        let dt = ctx.input(|i| i.stable_dt).min(0.05) as f32;
        let target = if self.visible { 1.0 } else { 0.0 };
        let step = dt / ANIM_SECS;
        if (target - self.anim_alpha).abs() <= step {
            self.anim_alpha = target;
        } else if target > self.anim_alpha {
            self.anim_alpha += step;
        } else {
            self.anim_alpha -= step;
        }

        self.poll_mic();
        self.poll_mic_error();
        self.poll_preview();
        self.poll_transcription();

        // auto-zakończenie po ciszy (silence_timeout_sec > 0): kończy nagranie i wkleja
        if self.recording && self.cfg.silence_timeout_sec > 0.0 {
            if self.last_sound_at.elapsed().as_secs_f32() >= self.cfg.silence_timeout_sec {
                self.finish_recording();
            }
        }

        if !self.visible && self.anim_alpha <= 0.001 && self.window_hidden {
            set_window_visible(false);
            return;
        }

        // Pozycja okna: preset z config.toml ("top-center" albo "bottom-center", menu tray: Okno na górze)
        if self.reposition {
            self.apply_window_geometry(ctx);
            self.reposition = false;
        }

        let accent_base = if self.error.is_some() {
            theme::ERR
        } else if self.recording {
            theme::ACCENT
        } else if self.transcribing {
            theme::SECONDARY
        } else {
            theme::DONE
        };
        let anchor = if self.cfg.position.trim().to_lowercase().starts_with("top") {
            egui::Align2::CENTER_TOP
        } else {
            egui::Align2::CENTER_BOTTOM
        };
        let content_w = self.cfg.width - 2.0 * theme::PAD_X;
        let ui_size = self.cfg.ui_font_size.clamp(8.0, 48.0);
        let preview_size = self.cfg.font_size.clamp(8.0, 48.0);

        // zanikanie/powolne pojawianie: wszystkie kolory karty mnożone przez anim_alpha
        let k = self.anim_alpha.clamp(0.0, 1.0);
        let c_bg = fade(theme::BG, k);
        let c_border = fade(theme::BORDER, k);
        let c_text = fade(theme::TEXT_MAIN, k);
        let c_muted = fade(theme::MUTED, k);
        let c_sec = fade(theme::SECONDARY, k);
        let c_wave = fade(theme::WAVE_BAR, k);
        let accent = fade(accent_base, k);

        egui::Area::new(egui::Id::new("skryba_card"))
            .anchor(anchor, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(c_bg)
                    .rounding(theme::PILL_ROUNDING)
                    .stroke(egui::Stroke::new(1.0_f32, c_border))
                    .inner_margin(egui::Margin::symmetric(theme::PAD_X, theme::PAD_Y))
                    .show(ui, |ui| {
                        ui.set_width(content_w);

                        // === nagłówek (A3): wszystko na jednej osi pionowej (środek wiersza 20 px) ===
                        // Ręczny rysunek zamiast ui.horizontal - wiersze egui układają widgety do góry,
                        // przez co kropka, „Nagrywam", timer, „Mouse4" i „×" były na różnych wysokościach.
                        let (row_rect, _) =
                            ui.allocate_exact_size(egui::vec2(content_w, 20.0), egui::Sense::hover());
                        let cy = row_rect.center().y;
                        let painter = ui.painter().clone();
                        let pulse = if self.recording {
                            let t = ctx.input(|i| i.time) as f32;
                            let phase = (t * (std::f32::consts::TAU / 1.3)).sin() * 0.5 + 0.5;
                            1.0 - 0.14 * phase
                        } else {
                            1.0
                        };
                        painter.circle_filled(egui::pos2(row_rect.left() + 3.0, cy), 3.0 * pulse, accent);

                        let (status, timer) = if self.about {
                            ("Informacje".to_string(), None)
                        } else if self.hotkey_edit {
                            ("Zmień skrót".to_string(), None)
                        } else if self.error.is_some() {
                            ("Błąd".to_string(), None)
                        } else if self.recording {
                            let secs = self.started_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                            (
                                "Nagrywam".to_string(),
                                Some(format!("{:02}:{:02}", secs / 60, secs % 60)),
                            )
                        } else if self.transcribing {
                            ("Transkrybuję…".to_string(), None)
                        } else {
                            ("Gotowe".to_string(), None)
                        };

                        // lewa strona: status + timer (wszystko centrowane pionowo w wierszu)
                        let status_font = egui::FontId::new(ui_size + 1.5, theme::semibold_family());
                        let status_galley = painter.layout_no_wrap(status, status_font, c_text);
                        let sx = row_rect.left() + 12.0;
                        let status_w = status_galley.size().x;
                        let sy = cy - status_galley.size().y * 0.5;
                        painter.galley(egui::pos2(sx, sy), status_galley, c_text);
                        if let Some(t) = timer {
                            let timer_font = egui::FontId::new(ui_size, egui::FontFamily::Monospace);
                            let g = painter.layout_no_wrap(t, timer_font, c_muted);
                            let tx = sx + status_w + 6.0;
                            let ty = cy - g.size().y * 0.5 + 1.0; // optycznie: cyfry bez descenderów o 1 px wyżej
                            painter.galley(egui::pos2(tx, ty), g, c_muted);
                        }
                        if self.about {
                            // wersja obok „Informacje” — od razu wiadomo, którą wersję ma zgłaszający
                            let ver = concat!("v", env!("CARGO_PKG_VERSION")).to_string();
                            let vg = painter.layout_no_wrap(ver, egui::FontId::proportional(ui_size), c_muted);
                            let vx = sx + status_w + 6.0;
                            let vy = cy - vg.size().y * 0.5;
                            painter.galley(egui::pos2(vx, vy), vg, c_muted);
                        }

                        // prawa strona: „×" (klikalny, na środku wiersza) + skrót klawiszowy przed nim
                        let x_rect = egui::Rect::from_center_size(
                            egui::pos2(row_rect.right() - 8.0, cy),
                            egui::vec2(18.0, 18.0),
                        );
                        if !self.transcribing {
                            let x_resp = ui.interact(x_rect, egui::Id::new("dictate_close"), egui::Sense::click());
                            let x_col = if x_resp.hovered() { c_text } else { c_muted };
                            painter.text(
                                egui::pos2(x_rect.center().x, cy - 2.0),
                                egui::Align2::CENTER_CENTER,
                                "×",
                                egui::FontId::proportional(15.0),
                                x_col,
                            );
                            if x_resp.clicked() {
                                if self.about {
                                    self.about = false;
                                    if !self.always_on {
                                        self.visible = false;
                                    }
                                } else if self.hotkey_edit {
                                    self.end_hotkey_edit(ctx, None);
                                } else {
                                    self.cancel_and_hide();
                                }
                            }
                        }
                        let hk_font = egui::FontId::proportional(ui_size);
                        let hk_galley = painter.layout_no_wrap(self.cfg.hotkey.trim().to_string(), hk_font, c_muted);
                        let hx = x_rect.left() - 6.0 - hk_galley.size().x;
                        let hy = cy - hk_galley.size().y * 0.5;
                        painter.galley(egui::pos2(hx, hy), hk_galley, c_muted);

                        ui.add_space(4.0);

                        if self.about {
                            // karta „Informacje”: opis opcji + licencje/źródła + nota o lokalności (na samym dole)
                            let local_note = "Wszystko działa lokalnie: nagrania nie wychodzą z komputera, a program nie łączy się z siecią.";
                            let sections: [&str; 4] = [
                                "Pokaż / ukryj okno - pokazuje albo chowa pasek.",
                                "Zmień skrót… - naciśnij nową kombinację klawiszy albo przycisk myszy. Esc anuluje.",
                                "Tryb oszczędny - rzadziej przelicza podgląd na żywo mniej obciążając procesor.",
                                "Szybkie dekodowanie - dekoduje szybciej, ale mniej dokładnie.",
                            ];
                            let scroll_h = (self.cfg.max_height - 60.0).max(80.0);
                            egui::ScrollArea::vertical()
                                .max_height(scroll_h)
                                .min_scrolled_height(scroll_h)
                                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                                .auto_shrink(egui::Vec2b::new(false, false))
                                .show(ui, |ui| {
                                    for t in sections {
                                        ui.add(egui::Label::new(egui::RichText::new(t).size(ui_size).color(c_text)).wrap());
                                        ui.add_space(3.0);
                                    }
                                    ui.add_space(2.0);
                                    let lic = "Licencje i autorzy
• MiniSkryba - Mlecz
• silnik tinyasr - dkaraush (Apache-2.0, wersja z 2026-12-29)
• modele - YODAS v3 (CC BY 3.0) • Silero VAD (MIT) • akapity: tinypar (część tinyasr)

Zachowaj noty o autorach silnika i modeli (Apache-2.0, MIT, CC BY 3.0). Program bez gwarancji.";
                                    ui.add(egui::Label::new(egui::RichText::new(lic).size(ui_size).color(c_muted)).wrap());
                                    ui.add_space(6.0);
                                    ui.add(egui::Label::new(egui::RichText::new(local_note).size(ui_size).color(c_muted)).wrap());
                                });
                        } else if self.hotkey_edit {
                            // tryb zmiany hotkeya: instrukcja + aktualny skrót
                            let (r1, _) = ui.allocate_exact_size(egui::vec2(content_w, 18.0), egui::Sense::hover());
                            ui.painter().text(
                                r1.left_center(),
                                egui::Align2::LEFT_CENTER,
                                format!("Naciśnij nową kombinację (teraz: {})", self.cfg.hotkey),
                                egui::FontId::proportional(preview_size),
                                c_text,
                            );
                            let hint = self.hotkey_msg.clone().unwrap_or_else(|| {
                                "Klawiatura (np. Ctrl+Shift+Space, Alt+Z, F9) lub Mouse4/Mouse5; Esc anuluje".to_string()
                            });
                            let (r2, _) = ui.allocate_exact_size(egui::vec2(content_w, 16.0), egui::Sense::hover());
                            ui.painter().text(
                                r2.left_center(),
                                egui::Align2::LEFT_CENTER,
                                hint,
                                egui::FontId::proportional(ui_size),
                                if self.hotkey_msg.is_some() { fade(theme::ERR, k) } else { c_muted },
                            );
                        } else if let Some((msg, _)) = &self.error {
                            // stan błędu: komunikat w miejscu fali
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(content_w, theme::WAVE_H), egui::Sense::hover());
                            ui.painter().text(
                                rect.left_center(),
                                egui::Align2::LEFT_CENTER,
                                msg.as_str(),
                                egui::FontId::proportional(preview_size),
                                c_text,
                            );
                        } else if self.recording {
                            // Poziom mowy: 34 cienkie słupki 2 px na całą szerokość; głowa (ostatni) = akcent
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(content_w, theme::WAVE_H), egui::Sense::hover());
                            let painter = ui.painter();
                            let step = content_w / BARS as f32;
                            let last = self.levels.len().saturating_sub(1);
                            for (i, lvl) in self.levels.iter().enumerate() {
                                let cx = rect.left() + step * (i as f32 + 0.5);
                                let h = 2.0 + lvl * (rect.height() - 2.0);
                                let bar = egui::Rect::from_center_size(
                                    egui::pos2(cx, rect.center().y),
                                    egui::vec2(theme::BAR_W, h),
                                );
                                let color = if i == last { accent } else { c_wave };
                                painter.rect_filled(bar, 0.0, color);
                            }
                            // podgląd tekstu na żywo pod falą (najnowsza końcówka, 1 linia z wielokropkiem z lewej)
                            if !self.preview_confirmed.is_empty() || !self.preview_dim.is_empty() {
                                ui.add_space(4.0);
                                render::draw_preview(
                                    ui,
                                    &self.preview_confirmed,
                                    &self.preview_dim,
                                    preview_size,
                                    content_w,
                                    c_text,
                                    c_muted,
                                );
                            }
                        } else if self.transcribing {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(content_w, theme::WAVE_H), egui::Sense::hover());
                            let painter = ui.painter();
                            let t = ctx.input(|i| i.time) as f32;
                            let mut x = rect.left() + 2.0;
                            for kk in 0..3 {
                                let p = ((t / 1.1) + kk as f32 * 0.18) % 1.0;
                                let op = if p < 0.4 {
                                    0.25 + 0.75 * (p / 0.4)
                                } else if p < 0.8 {
                                    1.0 - 0.75 * ((p - 0.4) / 0.4)
                                } else {
                                    0.25
                                };
                                let c = egui::Color32::from_rgba_unmultiplied(
                                    163,
                                    169,
                                    184,
                                    (op * 255.0 * k) as u8,
                                );
                                painter.circle_filled(egui::pos2(x, rect.center().y), 2.0, c);
                                x += 8.0;
                            }
                            painter.text(
                                egui::pos2(x + 2.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                "Przetwarzam…",
                                egui::FontId::proportional(ui_size + 1.0),
                                c_sec,
                            );
                        } else if let Some(text) = &self.last_result {
                            egui::ScrollArea::vertical()
                                .max_height((self.cfg.max_height - 100.0).max(40.0))
                                .auto_shrink(egui::Vec2b::new(false, true))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(text)
                                                .font(egui::FontId::proportional(preview_size))
                                                .color(c_text),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        if self.recording && self.cfg.silence_timeout_sec > 0.0 {
                            let elapsed = self.last_sound_at.elapsed().as_secs_f32();
                            let progress = (1.0 - (elapsed / self.cfg.silence_timeout_sec)).clamp(0.0, 1.0);
                            ui.add_space(4.0);
                            ui.add(egui::ProgressBar::new(progress).desired_height(2.0).fill(accent));
                        }
                    });
            });

        // Okno dopasowane do treści
        let used_h = ctx.used_rect().height();
        let want_h = (used_h + 2.0).clamp(48.0, self.cfg.max_height);
        if (want_h - self.cur_h).abs() >= 1.0 {
            self.cur_h = want_h;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(self.cfg.width, want_h)));
            self.apply_window_geometry(ctx);
        }

        // po zakończeniu zanikania: ostatnia narysowana klatka jest w pełni przezroczysta → ukryj okno
        if !self.visible && self.anim_alpha <= 0.001 && !self.window_hidden {
            self.window_hidden = true;
            set_window_visible(false);
            return;
        }

        // animacja słupków/timera + animacja pojawiania/znikania
        let fading = (self.anim_alpha > 0.0 && self.anim_alpha < 1.0)
            || (!self.visible && self.anim_alpha > 0.001);
        let next_ms = if self.hotkey_edit {
            50
        } else if self.recording || self.transcribing {
            33
        } else if fading {
            16
        } else if self.error.is_some() {
            100
        } else {
            200
        };
        repaint_in(ctx, next_ms);
    }

    /// Zamknięcie okna (Alt+F4 / WM_CLOSE): eframe woła to przed wyjściem.
    /// Tray „Zakończ” idzie osobną ścieżką (callback z `mute::restore_blocking` + `process::exit`).
    /// Bez tego wyciszone w tle aplikacje zostają ciche po zamknięciu okna.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        mute::restore_blocking();
        tray::cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_from_key_formats_combos() {
        assert_eq!(combo_from_key(egui::Modifiers::NONE, egui::Key::F9), KeyCombo::Ok("F9".into()));
        assert_eq!(
            combo_from_key(egui::Modifiers::NONE, egui::Key::Insert),
            KeyCombo::Ok("Insert".into())
        );
        assert_eq!(combo_from_key(egui::Modifiers::NONE, egui::Key::A), KeyCombo::NeedModifier);
        assert_eq!(
            combo_from_key(egui::Modifiers::CTRL, egui::Key::Delete),
            KeyCombo::Unsupported
        );
        assert_eq!(
            combo_from_key(egui::Modifiers::CTRL, egui::Key::K),
            KeyCombo::Ok("Ctrl+K".into())
        );
        assert_eq!(
            combo_from_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Space),
            KeyCombo::Ok("Ctrl+Shift+Space".into())
        );
        assert_eq!(
            combo_from_key(egui::Modifiers::ALT, egui::Key::Backtick),
            KeyCombo::Ok("Alt+Tilde".into())
        );
    }

    #[test]
    fn reg_result_rolls_back_occupied_combo() {
        let mut pending = Some(("Mouse4".to_string(), "Ctrl+Alt+J".to_string()));
        match resolve_reg_result(REG_FAILED, &mut pending) {
            RegOutcome::Rollback { old, error } => {
                assert_eq!(old, "Mouse4");
                assert!(error.contains("Mouse4"));
            }
            other => panic!("oczekiwano Rollback, jest {other:?}"),
        }
        assert!(pending.is_none());
        // bez oczekującej zmiany (np. start programu) → tylko komunikat
        let mut none = None;
        assert!(matches!(resolve_reg_result(REG_FAILED, &mut none), RegOutcome::Error(_)));
    }

    #[test]
    fn reg_result_saves_new_combo_only_after_success() {
        let mut pending = Some(("Mouse4".to_string(), "Ctrl+Shift+Space".to_string()));
        assert_eq!(
            resolve_reg_result(REG_OK, &mut pending),
            RegOutcome::SaveNew("Ctrl+Shift+Space".to_string())
        );
        assert!(pending.is_none());
        // kolejne OK bez oczekującej zmiany (np. rollback) nic nie zapisuje
        let mut none = None;
        assert_eq!(resolve_reg_result(REG_OK, &mut none), RegOutcome::Nothing);
    }
}

