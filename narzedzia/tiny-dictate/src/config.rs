//! Konfiguracja aplikacji (`config.toml`): wczytanie z naprawą uszkodzonego pliku,
//! walidacja pól, hotkey (klawiatura albo przycisk myszy) i zapis pojedynczych kluczy.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as keys;

/// Modyfikatory hotkeya: token w configu → stała `MOD_*`.
const MODIFIERS: &[(&str, u32)] = &[
    ("CTRL", keys::MOD_CONTROL),
    ("CONTROL", keys::MOD_CONTROL),
    ("SHIFT", keys::MOD_SHIFT),
    ("ALT", keys::MOD_ALT),
    ("WIN", keys::MOD_WIN),
    ("SUPER", keys::MOD_WIN),
];

/// Klawisze o nazwie (F1–F12 i litery/cyfry liczone osobno).
const NAMED_KEYS: &[(&str, u32)] = &[
    ("SPACE", keys::VK_SPACE as u32),
    ("INSERT", keys::VK_INSERT as u32),
    ("INS", keys::VK_INSERT as u32),
    ("PAUSE", keys::VK_PAUSE as u32),
    ("TILDE", keys::VK_OEM_3 as u32),
    ("`", keys::VK_OEM_3 as u32),
];

/// Przyciski boczne myszy jako hotkey: nazwa → 1 (Mouse4/XButton1) albo 2 (Mouse5/XButton2).
const MOUSE_BUTTONS: &[(&str, u8)] = &[
    ("mouse4", 1),
    ("mb4", 1),
    ("xbutton1", 1),
    ("x1", 1),
    ("mouse5", 2),
    ("mb5", 2),
    ("xbutton2", 2),
    ("x2", 2),
];

fn table_lookup(table: &[(&str, u32)], name: &str) -> Option<u32> {
    table.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// F1–F12 mają kolejne kody wirtualne (0x70…0x7B).
fn vk_of_function_key(token: &str) -> Option<u32> {
    let n: u32 = token.strip_prefix('F')?.parse().ok()?;
    (1..=12).contains(&n).then(|| keys::VK_F1 as u32 + n - 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeySpec {
    /// Klawiatura: modyfikatory Win32 (MOD_*) + kod klawisza (VK_*)
    Key { mods: u32, vk: u32 },
    /// Mysz: 1 = Mouse4 (XButton1), 2 = Mouse5 (XButton2)
    Mouse(u8),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Hotkey: "Ctrl+Shift+Space", "Alt+Z", "F9", "Insert" albo mysz: "Mouse4", "Mouse5"
    pub hotkey: String,
    /// Model ASR (ścieżka względna do katalogu programu albo absolutna)
    pub model: String,
    /// Silero VAD (onnx)
    pub vad: String,
    /// Model akapitów tinypar
    pub para: String,
    /// Kod języka rozpoznawania, np. "pl" (gdy w pliku jest kilka po przecinku — brany pierwszy)
    pub langs: String,
    /// Liczba wątków CPU
    pub threads: usize,
    /// Uruchom z widoczną nakładką i od razu w nasłuchu (bez auto-ukrywania)
    pub always_on: bool,
    /// Po ilu sekundach ciszy zakończyć dyktowanie i schować okno (0 = nie ukrywaj)
    pub silence_timeout_sec: f32,
    /// Pauza między frazami (s), po której w dyktowaniu wstawiany jest nowy akapit
    pub paragraph_pause_sec: f32,
    /// Pozycja okna (preset): "bottom-center", "top-center", "bottom-right", "top-right", "bottom-left", "top-left", "center"
    pub position: String,
    /// Szerokość okna w pikselach
    pub width: f32,
    /// Maksymalna wysokość okna (potem włącza się przewijanie)
    pub max_height: f32,
    /// Odstęp od krawędzi ekranu w poziomie (px)
    pub margin_x: f32,
    /// Odstęp od krawędzi ekranu w pionie (px)
    pub margin_y: f32,
    /// Czcionka UI: alias ("Segoe UI", "Segoe UI Semibold", "Segoe UI Light", "Tahoma", "Arial",
    /// "Calibri", "Consolas"), ścieżka do pliku .ttf/.otf albo "" = domyślna egui
    pub font: String,
    /// Rozmiar czcionki podglądu tekstu (pt)
    pub font_size: f32,
    /// Rozmiar czcionki statusu, timera i podpowiedzi (pt)
    pub ui_font_size: f32,
    /// Wyciszaj inne aplikacje (YouTube itd.) na czas nagrywania; dźwięk wraca po stopie
    pub mute_others: bool,
    /// Dokładność dekodowania (beam 1–4): 1 = najszybciej, 4 = najdokładniej (podgląd i finał)
    pub beam: usize,
    /// Tryb oszczędny sesji na żywo (mniej CPU w podglądzie)
    pub low_cpu: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        // Wartości = wdrożony out/aplikacja/config.toml (etap 2 „Dense 392” + etapy 4/7):
        // po naprawie/usunięciu configu apka ma wyglądać i działać tak samo.
        Self {
            hotkey: "Mouse4".to_string(),
            model: "models/pl-cs-sk.tzf".to_string(),
            vad: "models/silero_vad.onnx".to_string(),
            para: "models/tinypar.tpar".to_string(),
            langs: "pl".to_string(),
            threads: 8,
            always_on: false,
            silence_timeout_sec: 0.0,
            paragraph_pause_sec: 2.5,
            position: "bottom-center".to_string(),
            width: 392.0,
            max_height: 320.0,
            margin_x: 32.0,
            margin_y: 60.0,
            font: "Segoe UI".to_string(),
            font_size: 12.5,
            ui_font_size: 10.5,
            mute_others: true,
            beam: 4,
            low_cpu: true,
        }
    }
}

const HEADER: &str = "# Ustawienia MiniSkryba (zmiany działają po restarcie programu)\n\
# hotkey: \"Ctrl+Shift+Space\", \"Alt+Z\", \"F9\", \"Insert\" albo mysz: \"Mouse4\", \"Mouse5\"\n\
# langs: kod języka (jeden), np. \"pl\"\n\
# position: \"bottom-center\" albo \"top-center\" (menu tray: Okno na górze)\n\
# font: \"Segoe UI\", \"Segoe UI Semibold\", \"Tahoma\", \"Arial\", \"Calibri\", \"Consolas\", ścieżka .ttf albo \"\" (domyślna egui)\n\
# mute_others: true = wyciszaj inne aplikacje na czas nagrywania (dźwięk wraca po stopie)\n\
# beam: dokładność dekodowania 1-4 (menu tray: Szybkie dekodowanie = 1, pełna = 4)\n\
# low_cpu: true = tryb oszczędny podglądu na żywo (menu tray: Tryb oszczędny)\n\
# Modele: models/ w katalogu programu (odtworzenie: python narzedzia/pobierz_modele.py)\n";

/// Wartość ograniczona do zakresu; NaN/inf → zapas.
fn limited(value: f32, range: std::ops::RangeInclusive<f32>, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(*range.start(), *range.end())
    } else {
        fallback
    }
}

impl AppConfig {
    pub fn beam_clamped(&self) -> usize {
        self.beam.clamp(1, 4)
    }

    /// Ogranicza pola z configu do bezpiecznych zakresów — zły wpis nie może wywołać paniki
    /// (np. `max_height < 48` w `f32::clamp`) ani ujemnej szerokości okna.
    pub fn sanitize(&mut self) {
        let d = Self::default();
        self.width = limited(self.width, 200.0..=2000.0, d.width);
        self.max_height = limited(self.max_height, 48.0..=1080.0, d.max_height);
        self.margin_x = limited(self.margin_x, 0.0..=2000.0, d.margin_x);
        self.margin_y = limited(self.margin_y, 0.0..=2000.0, d.margin_y);
        self.font_size = limited(self.font_size, 8.0..=48.0, d.font_size);
        self.ui_font_size = limited(self.ui_font_size, 8.0..=48.0, d.ui_font_size);
        self.silence_timeout_sec = limited(self.silence_timeout_sec, 0.0..=600.0, 0.0);
        self.paragraph_pause_sec = limited(self.paragraph_pause_sec, 0.5..=30.0, d.paragraph_pause_sec);
        self.threads = self.threads.clamp(1, 32);
        self.beam = self.beam.clamp(1, 4);
    }

    pub fn load_or_create(exe_dir: &Path) -> Self {
        let path = exe_dir.join("config.toml");
        let mut was_corrupt = false;
        if let Some(text) = fs::read_to_string(&path).ok() {
            match toml::from_str::<AppConfig>(&text) {
                Ok(mut parsed) => {
                    parsed.sanitize();
                    return parsed;
                }
                Err(_) => was_corrupt = true,
            }
        }
        // Uszkodzony config (np. literówka) nie może przepaść: kopia trafia do config.toml.bad.
        if was_corrupt {
            let _ = fs::copy(&path, exe_dir.join("config.toml.bad"));
        }
        let fresh = Self::default();
        if let Ok(body) = toml::to_string_pretty(&fresh) {
            let _ = fs::write(&path, format!("{HEADER}{body}"));
        }
        fresh
    }

    pub fn calc_window_pos(&self, monitor_w: f32, monitor_h: f32, current_h: f32) -> (f32, f32) {
        let preset = self.position.trim().to_ascii_lowercase();
        let x = if preset.ends_with("-left") {
            self.margin_x
        } else if preset.ends_with("-right") {
            (monitor_w - self.width - self.margin_x).max(0.0)
        } else {
            ((monitor_w - self.width) * 0.5).max(0.0)
        };
        let y = if preset == "center" {
            ((monitor_h - current_h) * 0.5).max(0.0)
        } else if preset.starts_with("top") {
            self.margin_y
        } else {
            (monitor_h - current_h - self.margin_y).max(0.0)
        };
        (x, y)
    }

    /// Mysz w hotkeyu: Mouse4/XButton1 → 1, Mouse5/XButton2 → 2
    pub fn mouse_button(&self) -> Option<u8> {
        let name = self.hotkey.trim().to_ascii_lowercase();
        MOUSE_BUTTONS.iter().find(|(n, _)| *n == name).map(|(_, btn)| *btn)
    }

    pub fn parse_hotkey(&self) -> HotkeySpec {
        match self.mouse_button() {
            Some(btn) => HotkeySpec::Mouse(btn),
            None => {
                let (mods, vk) = self.parse_win32_hotkey();
                HotkeySpec::Key { mods, vk }
            }
        }
    }

    pub fn parse_win32_hotkey(&self) -> (u32, u32) {
        let mut mods = keys::MOD_NOREPEAT;
        let mut vk = keys::VK_SPACE as u32;
        for raw in self.hotkey.split('+') {
            let token = raw.trim().to_ascii_uppercase();
            if let Some(m) = table_lookup(MODIFIERS, &token) {
                mods |= m;
            } else if let Some(k) = table_lookup(NAMED_KEYS, &token).or_else(|| vk_of_function_key(&token)) {
                vk = k;
            } else if token.len() == 1 {
                let byte = token.as_bytes()[0];
                if byte.is_ascii_alphanumeric() {
                    vk = byte as u32;
                }
            }
        }
        (mods, vk)
    }
}

/// Zapis configu serializujemy blokadą: pisze wątek UI (skrót) i wątek tray (podgląd, pozycja).
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Podmienia linie `klucz = wartość` w istniejącym `config.toml` (reszta pliku i komentarze zostają;
/// brakujące klucze dopisuje na końcu). Nieczytelny albo brakujący plik → `false`, nic nie zapisujemy
/// (nie nadpisujemy configu resztką w postaci jednej linii).
fn update_keys(exe_dir: &Path, changes: &[(&str, String)]) -> bool {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = exe_dir.join("config.toml");
    let Ok(current) = fs::read_to_string(&path) else {
        return false;
    };
    let mut lines: Vec<String> = current.lines().map(str::to_owned).collect();
    for (key, replacement) in changes {
        let mut present = false;
        for line in lines.iter_mut() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            if let Some((name, _)) = trimmed.split_once('=') {
                if name.trim() == *key {
                    *line = replacement.clone();
                    present = true;
                }
            }
        }
        if !present {
            lines.push(replacement.clone());
        }
    }
    let mut body = lines.join("\n");
    body.push('\n');
    write_via_tmp(&path, &body)
}

/// Zapis przez plik tymczasowy i podmianę, żeby przy błędzie nie zostać z połówką configu.
fn write_via_tmp(path: &Path, body: &str) -> bool {
    let tmp = path.with_extension("toml.tmp");
    if fs::write(&tmp, body).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Zapisuje pozycję okna (top-center albo bottom-center) do `config.toml`.
pub fn save_position(exe_dir: &Path, top: bool) -> bool {
    let value = if top { "top-center" } else { "bottom-center" };
    update_keys(exe_dir, &[("position", format!("position = \"{value}\""))])
}

/// Zapisuje `hotkey` do `config.toml` w katalogu programu, podmieniając tylko linię `hotkey = ...`
/// (reszta pliku i komentarze zostają). Zwraca true, gdy zapis się udał.
pub fn save_hotkey(exe_dir: &Path, hotkey: &str) -> bool {
    let clean = hotkey.replace('"', "");
    update_keys(exe_dir, &[("hotkey", format!("hotkey = \"{clean}\""))])
}

/// Zapisuje ustawienia podglądu (`low_cpu`, `beam`) do `config.toml` w katalogu programu,
/// podmieniając tylko te dwie linie (reszta pliku i komentarze zostają).
pub fn save_ui_settings(exe_dir: &Path, low_cpu: bool, beam: usize) -> bool {
    let clamped = beam.clamp(1, 4);
    update_keys(
        exe_dir,
        &[
            ("low_cpu", format!("low_cpu = {low_cpu}")),
            ("beam", format!("beam = {clamped}")),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("miniskryba_test_{}_{}_{}", std::process::id(), tag, n));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn parse_hotkey_keyboard_and_mouse() {
        let mut cfg = AppConfig::default();
        cfg.hotkey = "Ctrl+Shift+Space".to_string();
        assert_eq!(cfg.mouse_button(), None);
        let (mods, vk) = cfg.parse_win32_hotkey();
        assert_ne!(mods & keys::MOD_CONTROL, 0);
        assert_ne!(mods & keys::MOD_SHIFT, 0);
        assert_ne!(mods & keys::MOD_NOREPEAT, 0);
        assert_eq!(vk, keys::VK_SPACE as u32);

        cfg.hotkey = "Mouse4".to_string();
        assert_eq!(cfg.mouse_button(), Some(1));
        cfg.hotkey = "mb5".to_string();
        assert_eq!(cfg.mouse_button(), Some(2));

        cfg.hotkey = "F9".to_string();
        let (mods, vk) = cfg.parse_win32_hotkey();
        assert_eq!(vk, keys::VK_F9 as u32);
        assert_eq!(mods & (keys::MOD_CONTROL | keys::MOD_SHIFT | keys::MOD_ALT), 0);
    }

    #[test]
    fn calc_window_pos_bottom_and_top() {
        let mut cfg = AppConfig::default();
        cfg.width = 660.0;
        cfg.margin_x = 32.0;
        cfg.margin_y = 60.0;
        cfg.position = "bottom-center".to_string();
        let (x, y) = cfg.calc_window_pos(1920.0, 1080.0, 100.0);
        assert_eq!(x, (1920.0 - 660.0) * 0.5);
        assert_eq!(y, 1080.0 - 100.0 - 60.0);
        cfg.position = "top-center".to_string();
        assert_eq!(cfg.calc_window_pos(1920.0, 1080.0, 100.0), (x, 60.0));
        cfg.position = "top-right".to_string();
        assert_eq!(cfg.calc_window_pos(1920.0, 1080.0, 100.0), (1920.0 - 660.0 - 32.0, 60.0));
    }

    #[test]
    fn save_functions_roundtrip_and_do_not_touch_comments() {
        let d = temp_dir("save");
        let _ = AppConfig::load_or_create(&d);
        assert!(save_position(&d, true));
        assert!(save_hotkey(&d, "Ctrl+Alt+K"));
        assert!(save_ui_settings(&d, true, 2));
        let text = fs::read_to_string(d.join("config.toml")).unwrap();
        assert!(text.contains("position = \"top-center\""));
        assert!(text.contains("hotkey = \"Ctrl+Alt+K\""));
        assert!(text.contains("low_cpu = true"));
        assert!(text.contains("beam = 2"));
        let parsed: AppConfig = toml::from_str(&text).expect("config parsuje się po zapisach");
        assert_eq!(parsed.position, "top-center");
        assert_eq!(parsed.hotkey, "Ctrl+Alt+K");
        assert!(parsed.low_cpu);
        assert_eq!(parsed.beam, 2);
    }

    #[test]
    fn broken_config_is_backed_up_and_repaired() {
        let d = temp_dir("broken");
        fs::write(d.join("config.toml"), "hotkey = [\nbroken").unwrap();
        let cfg = AppConfig::load_or_create(&d);
        assert_eq!(cfg.hotkey, AppConfig::default().hotkey);
        assert!(d.join("config.toml.bad").exists());
        let text = fs::read_to_string(d.join("config.toml")).unwrap();
        assert!(toml::from_str::<AppConfig>(&text).is_ok());
    }

    #[test]
    fn sanitize_clamps_bad_values() {
        let mut cfg = AppConfig::default();
        cfg.max_height = 30.0;
        cfg.width = -5.0;
        cfg.font_size = f32::NAN;
        cfg.threads = 0;
        cfg.beam = 99;
        cfg.silence_timeout_sec = -1.0;
        cfg.sanitize();
        assert_eq!(cfg.max_height, 48.0);
        assert_eq!(cfg.width, 200.0);
        assert_eq!(cfg.font_size, AppConfig::default().font_size); // NaN → zapas
        assert_eq!(cfg.threads, 1);
        assert_eq!(cfg.beam, 4);
        assert_eq!(cfg.silence_timeout_sec, 0.0);
    }

    #[test]
    fn save_refuses_missing_config_and_keeps_other_lines() {
        let d = temp_dir("crlf");
        assert!(!save_hotkey(&d, "Alt+Z"), "brak pliku: nie tworzymy okrojonego configu");
        assert!(!d.join("config.toml").exists());
        fs::write(d.join("config.toml"), "hotkey = \"Mouse4\"\r\nwidth = 392.0\r\n").unwrap();
        assert!(save_hotkey(&d, "Alt+Z"));
        let text = fs::read_to_string(d.join("config.toml")).unwrap();
        assert!(text.contains("hotkey = \"Alt+Z\""));
        assert!(text.contains("width = 392.0"));
        assert_eq!(text.matches("hotkey").count(), 1);
    }

    #[test]
    fn parse_hotkey_insert_tilde_f12_and_win() {
        let mut cfg = AppConfig::default();
        for (spec, want) in [
            ("Insert", keys::VK_INSERT as u32),
            ("Tilde", keys::VK_OEM_3 as u32),
            ("F12", keys::VK_F12 as u32),
            ("F1", keys::VK_F1 as u32),
            ("Win+Ctrl+Pause", keys::VK_PAUSE as u32),
        ] {
            cfg.hotkey = spec.to_string();
            let (_, vk) = cfg.parse_win32_hotkey();
            assert_eq!(vk, want, "spec {spec}");
        }
        cfg.hotkey = "Win+Ctrl+Pause".to_string();
        let (mods, _) = cfg.parse_win32_hotkey();
        assert_ne!(mods & keys::MOD_WIN, 0);
        assert_ne!(mods & keys::MOD_CONTROL, 0);
    }

    /// Brak/regeneracja configu nie może zmienić zaakceptowanego wyglądu ani wyłączyć trybu oszczędnego
    /// (regresja audytu r2: default() rozjeżdżał się z wdrożonym out/aplikacja/config.toml).
    #[test]
    fn fresh_config_uses_deployed_defaults() {
        let d = temp_dir("fresh");
        let cfg = AppConfig::load_or_create(&d);
        assert_eq!(cfg.width, 392.0);
        assert_eq!(cfg.font_size, 12.5);
        assert_eq!(cfg.ui_font_size, 10.5);
        assert_eq!(cfg.silence_timeout_sec, 0.0);
        assert_eq!(cfg.hotkey, "Mouse4");
        assert_eq!(cfg.threads, 8);
        assert!(cfg.low_cpu);
        let text = fs::read_to_string(d.join("config.toml")).unwrap();
        assert!(text.starts_with("# Ustawienia MiniSkryba"));
        assert!(text.contains("Modele: models/"));
    }
}
