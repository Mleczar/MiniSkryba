//! Styl nakładki (etap 2, wariant A3 „Dense 392" po unslop) + ładowanie czcionek systemowych.
//! Tylko wygląd — logika (sesje, tray, hotkey) zostaje w `ui.rs` / `tray.rs`.

use crate::config::AppConfig;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Fala: 34 cienkie słupki 2 px na całą szerokość (głowa = ostatni, akcentowy).
pub const BARS: usize = 34;

/// Tło pigułki: rampa ink #11141c.
pub const BG: egui::Color32 = egui::Color32::from_rgb(17, 20, 28);
/// Ramka: **nieprzezroczysty** ciemny odcień (#1c202c). Biała półprzezroczysta ramka dawała
/// jasne piksele w rogach (mieszanie na krawędzi zaokrąglenia).
pub const BORDER: egui::Color32 = egui::Color32::from_rgb(28, 32, 44);

/// Akcent „ember" — kropka stanu i głowa fali (jedyne kolorowe miejsca).
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(229, 96, 76);
/// Gotowe: tonowana zieleń.
pub const DONE: egui::Color32 = egui::Color32::from_rgb(76, 195, 138);
/// Błąd: tonowana czerwień.
pub const ERR: egui::Color32 = egui::Color32::from_rgb(229, 72, 77);
/// Tekst drugiego planu (status transkrypcji).
pub const SECONDARY: egui::Color32 = egui::Color32::from_rgb(163, 169, 184);
/// Meta: timer, podpowiedź, otwarta część podglądu.
pub const MUTED: egui::Color32 = egui::Color32::from_rgb(122, 130, 150);
/// Tekst główny (potwierdzony podgląd, wynik).
pub const TEXT_MAIN: egui::Color32 = egui::Color32::from_rgb(238, 240, 245);
/// Słupek fali poza głową: tekst główny @ 78% (premultiplied).
pub const WAVE_BAR: egui::Color32 = egui::Color32::from_rgba_premultiplied(186, 187, 191, 199);

pub const PILL_ROUNDING: f32 = 14.0;
pub const PAD_X: f32 = 12.0;
pub const PAD_Y: f32 = 8.0;
pub const WAVE_H: f32 = 18.0;
pub const BAR_W: f32 = 2.0;

/// Rodzina „semibold" (Segoe UI Semibold, gdy jest w systemie).
pub fn semibold_family() -> egui::FontFamily {
    egui::FontFamily::Name(Arc::from("semibold"))
}

/// Aliasy czcionek systemowych → pliki w C:/Windows/Fonts.
const FONT_ALIASES: &[(&str, &str)] = &[
    ("segoe ui", "segoeui.ttf"),
    ("segoe ui semibold", "seguisb.ttf"),
    ("segoe ui light", "segoeuil.ttf"),
    ("segoe ui bold", "segoeuib.ttf"),
    ("tahoma", "tahoma.ttf"),
    ("arial", "arial.ttf"),
    ("calibri", "calibri.ttf"),
    ("consolas", "consola.ttf"),
    ("verdana", "verdana.ttf"),
];

fn windows_fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows"))
        .join("Fonts")
}

/// Rozwiązuje wpis `font` z configu: alias, nazwa pliku w C:/Windows/Fonts albo ścieżka .ttf/.otf.
pub fn resolve_font(spec: &str) -> Option<PathBuf> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    let compact: String = lower.chars().filter(|c| *c != ' ' && *c != '_' && *c != '-').collect();
    for (alias, file) in FONT_ALIASES {
        let alias_compact: String = alias.chars().filter(|c| *c != ' ').collect();
        if lower == *alias || compact == alias_compact {
            let p = windows_fonts_dir().join(file);
            if p.exists() {
                return Some(p);
            }
        }
    }
    let direct = Path::new(s);
    match direct.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()) {
        Some(ext) if ext == "ttf" || ext == "otf" => {
            if direct.exists() {
                return Some(direct.to_path_buf());
            }
            // ścieżka względna / sama nazwa pliku → spróbuj w katalogu czcionek systemowych
            let in_sys = windows_fonts_dir().join(s);
            if in_sys.exists() {
                return Some(in_sys);
            }
        }
        _ => {
            let in_sys = windows_fonts_dir().join(format!("{}.ttf", s));
            if in_sys.exists() {
                return Some(in_sys);
            }
        }
    }
    None
}

/// Ładuje czcionki raz przy starcie (systemowe, zero pobrań):
/// 1. `cfg.font` (albo fallback Segoe UI → domyślna egui gdy brak),
/// 2. Segoe UI Semibold jako rodzina „semibold" (status),
/// 3. Consolas do rodziny Monospace (timer).
pub fn load_fonts(ctx: &egui::Context, cfg: &AppConfig) {
    let mut fonts = egui::FontDefinitions::default();

    let user_path = resolve_font(&cfg.font).or_else(|| resolve_font("Segoe UI"));
    let mut user_loaded = false;
    if let Some(path) = user_path {
        if let Ok(bytes) = std::fs::read(&path) {
            fonts
                .font_data
                .insert("user_font".to_string(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "user_font".to_string());
            user_loaded = true;
        }
    }

    // rodzina „semibold": Segoe UI Semibold, potem wybrana czcionka, potem domyślna egui
    let mut semi_chain: Vec<String> = Vec::new();
    if let Some(path) = resolve_font("Segoe UI Semibold") {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("semibold".to_string(), egui::FontData::from_owned(bytes));
            semi_chain.push("semibold".to_string());
        }
    }
    if user_loaded {
        semi_chain.push("user_font".to_string());
    }
    semi_chain.push("Ubuntu-Light".to_string());
    fonts.families.insert(semibold_family(), semi_chain);

    // Consolas do timera (monospace)
    if let Some(path) = resolve_font("Consolas") {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("consolas".to_string(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "consolas".to_string());
        }
    }

    ctx.set_fonts(fonts);
}
