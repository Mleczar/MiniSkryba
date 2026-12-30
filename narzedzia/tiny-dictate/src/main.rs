#![windows_subsystem = "windows"]

use anyhow::Result;
use std::path::Path;
use std::sync::Arc;
use miniskryba::config::AppConfig;
use miniskryba::ffi::Models;
use miniskryba::ui;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

/// Muteks jednej instancji: druga kopia to druga ikona tray, drugi hook myszy (podwójne
/// nagrania/wklejanie) i nieudana rejestracja skrótu.
const SINGLE_INSTANCE_MUTEX: &str = "Local\\miniskryba-single-instance";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// True, gdy w systemie nie działa już inna kopia programu. Uchwyt muteksu zostaje do końca procesu.
fn single_instance() -> bool {
    let name = wide(SINGLE_INSTANCE_MUTEX);
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if handle.is_null() {
            return true; // nie da się sprawdzić — nie blokuj startu
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Błąd startu w binie `windows_subsystem` nie ma gdzie się pokazać (brak konsoli) — okno komunikatu.
fn fatal_box(msg: &str) {
    let text = wide(msg);
    let caption = wide("MiniSkryba");
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_ICONERROR);
    }
}

/// Ścieżka z configu: absolutna albo istniejąca zostaje, względna idzie do katalogu programu.
fn asset(dir: &Path, value: &str) -> String {
    let path = Path::new(value);
    if path.is_absolute() || path.exists() {
        value.to_string()
    } else {
        dir.join(path).to_string_lossy().into_owned()
    }
}

fn run() -> Result<()> {
    let dir = miniskryba::app_dir();
    let config = AppConfig::load_or_create(&dir);
    let para = asset(&dir, &config.para);
    let models = Arc::new(Models::load(
        &asset(&dir, &config.model),
        &asset(&dir, &config.vad),
        Some(para.as_str()),
        config.threads,
    )?);
    ui::run_overlay(models, config.langs.clone(), config.always_on, config)
        .map_err(|e| anyhow::anyhow!("Błąd okna GUI: {}", e))
}

fn main() {
    if !single_instance() {
        return;
    }
    if let Err(e) = run() {
        fatal_box(&format!("Nie udało się uruchomić tinySkryby:\n\n{:#}", e));
        std::process::exit(1);
    }
}
