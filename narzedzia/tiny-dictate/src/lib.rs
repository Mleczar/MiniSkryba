pub mod audio;
pub mod config;
pub mod ffi;
pub mod mute;
pub mod preview;
pub mod render;
pub mod win;
pub mod sound;
pub mod theme;
pub mod tray;
pub mod ui;

use std::path::PathBuf;

/// Katalog programu (tam leżą `config.toml` i `models/`); `"."`, gdy nie da się ustalić.
pub fn app_dir() -> PathBuf {
    match std::env::current_exe() {
        Ok(path) => match path.parent() {
            Some(dir) => dir.to_path_buf(),
            None => PathBuf::from("."),
        },
        Err(_) => PathBuf::from("."),
    }
}

// Świadome stuby symboli, których wymaga runtime MinGW GCC (target GNU, nie MSVC).
#[cfg(all(windows, target_env = "gnu"))]
mod mingw_abi_stubs {
    use std::ptr;

    // Fortify: kopiuje dokładnie `len` bajtów; rozmiar docelowy (ochrona przed przepełnieniem) jest ignorowany.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn __memcpy_chk(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        _dst_len: usize,
    ) -> *mut u8 {
        unsafe { ptr::copy(src, dst, len) }
        dst
    }

    // Fortify: wypełnia `len` bajtów wartością `value` (rzutowaną do bajtu); rozmiar docelowy ignorowany.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn __memset_chk(
        dst: *mut u8,
        value: i32,
        len: usize,
        _dst_len: usize,
    ) -> *mut u8 {
        unsafe { ptr::write_bytes(dst, value as u8, len) }
        dst
    }

    // Stack protector GCC czyta stałą wartość guarda (bez randomizacji — świadomie, stub linkera).
    #[unsafe(no_mangle)]
    pub static __stack_chk_guard: usize = 0x9e37_79b9_7f4a_7c15;

    // Wykrycie uszkodzenia stosu kończy proces (nie ma konsoli, żeby cokolwiek wypisać).
    #[unsafe(no_mangle)]
    pub extern "C" fn __stack_chk_fail() -> ! {
        std::process::abort()
    }
}
