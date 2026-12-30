//! Krótkie dźwięki start/stop nagrywania: syntezowane WAV-y wbudowane w exe,
//! odtwarzane asynchronicznie przez `PlaySoundW` (winmm) — bez plików i bez nowych crate'ów.

const START_WAV: &[u8] = include_bytes!("../assets/dzwiek_start.wav");
const STOP_WAV: &[u8] = include_bytes!("../assets/dzwiek_stop.wav");

#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(psz_sound: *const u16, hmod: *mut core::ffi::c_void, fdw_sound: u32) -> i32;
}

const SND_ASYNC: u32 = 0x0001;
const SND_NODEFAULT: u32 = 0x0002;
const SND_MEMORY: u32 = 0x0004;

fn play(wav: &'static [u8]) {
    unsafe {
        PlaySoundW(
            wav.as_ptr() as *const u16,
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// Krótki dwuton w górę — start nagrywania.
pub fn start() {
    play(START_WAV);
}

/// Krótki dwuton w dół — koniec nagrywania (start transkrypcji).
pub fn stop() {
    play(STOP_WAV);
}
