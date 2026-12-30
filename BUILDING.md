# Budowa ze źródeł

Kod aplikacji jest własny (Rust, eframe/egui 0.29, Win32). Silnik: vendored `tinyasr` (Apache-2.0).
Skrypt: `narzedzia/zbuduj.sh` — uruchamia testy jednostkowe, buduje release i kopiuje exe do `out/aplikacja/`.

## Wymagania

- Rust (rustup) z targetem `x86_64-pc-windows-gnu` (profile minimalny wystarczy).
- MinGW-w64 GCC (windres) w PATH — do zasobów exe (ikona + wersja); bez `windres` build przejdzie bez zasobów.
- Windows 10/11 x64, CPU z AVX2 (rustflags `target-cpu=x86-64-v3`).
- Modele (`pl-cs-sk.tzf` 39,7 MB, `silero_vad.onnx` 2,2 MB, `tinypar.tpar` 0,8 MB) — `python narzedzia/pobierz_modele.py` (pobiera z repo tinyasr, sprawdza sha256, zapisuje do `out/aplikacja/models/`).

## Układ źródeł (`narzedzia/tiny-dictate/`)

| plik | rola |
|---|---|
| `src/main.rs` | wejście GUI: muteks jednej instancji, ścieżki modeli, `Models::load`, `ui::run_overlay`, okno błędu (`MessageBoxW`) |
| `src/lib.rs` | moduły, `app_dir()`, stuby MinGW (`__memcpy_chk`, `__memset_chk`, `__stack_chk_guard`, `__stack_chk_fail`) |
| `src/ui.rs` | nakładka, wątek hotkeya i hook myszy, tray, stan nagrywania/transkrypcji, karta Informacje, zmiana skrótu |
| `src/config.rs` | `AppConfig` (serde), `default()` = wdrożony config, `sanitize()`, `load_or_create` (kopia `.bad` + naprawa), hotkey, `calc_window_pos`, zapis kluczy z blokadą |
| `src/ffi.rs` | nakładka na tinyasr: `Models::{load, new_session, transcribe_pcm}`, `Session` → `StreamEvent`, sklejanie słów/akapitów |
| `src/audio.rs` | cpal: mikrofon → mono → 16 kHz, typ próbek z `sample_format()`, błędy strumienia na kanał |
| `src/mute.rs` | wyciszanie innych aplikacji na czas nagrywania (WASAPI per-sesja, ticker 0,6 s) |
| `src/tray.rs` | ikona w zasobniku i menu |
| `src/preview.rs` | wątek podglądu tekstu na żywo (`Session::push`) |
| `src/render.rs` | rysowanie podglądu (2 linie, wielokropek z lewej) |
| `src/win.rs` | `wake_ui` (wybudzanie pętli UI z innego wątku), widoczność okna, wklejanie (schowek + Ctrl+V) |
| `src/theme.rs` | kolory/stałe stylu, czcionki systemowe |
| `src/sound.rs` | dźwięki start/stop (WAV w exe, `PlaySoundW`) |
| `examples/stream_bench.rs` | benchmark batch vs strumień (WAV 16 kHz mono s16; katalog modeli: `MINISKRYBA_MODELS` lub `out/aplikacja/models/`) |
| `examples/audio_sessions.rs` | lista sesji audio (pid/stan/mute) — do testów wyciszania |
| `build.rs` + `assets/` | zasoby Windows (`windres`: ikona, VERSIONINFO), WAV, ikona |

Zależności: `tinyasr` (path `../tinyasr`), `serde`, `toml`, `anyhow`, `cpal 0.15`, `eframe 0.29` (glow), `enigo 0.2`, `arboard 3.4`, `windows 0.59` (Media_Audio, System_Com + StructuredStorage + Variant), `windows-sys 0.59` (Foundation, Security, Console, LibraryLoader, Gdi, Threading, KeyboardAndMouse, Shell, WindowsAndMessaging).

## Budowa i wdrożenie

```bash
bash narzedzia/zbuduj.sh
# cargo test --release --lib (19) → cargo build --release → backup exe do out/stare/<stamp> → kopia do out/aplikacja/
```

Przed deployem aplikacja musi być zamknięta (tray → Zakończ) — `zbuduj.sh` sam odmawia, gdy `miniskryba*` działa (wystarczy jedna instancja — muteks).
Exe trafia do `out/aplikacja/miniskryba.exe` (≈13,45 MB, `strip = true`; wersja w `Cargo.toml` i `assets/miniskryba.rc`).
Uruchomienie: `out/aplikacja/miniskryba.exe` (working dir = `out/aplikacja`, obok niego `config.toml` i `models/`).

## Testy

- `cargo test --release --lib` — 19 testów (spacje/akapity, downsampling, hotkey/pozycja/zapis/uszkodzony config/sanitize/defaulty, `combo_from_key`, `resolve_reg_result`, podgląd).
- `narzedzia/testy/smoke.ps1` — 9 asercji (start ukryty, tray, klik→nagrywa, brak przeciągania okna, Mouse4 stop/start) + zrzut nakładki.
- `narzedzia/testy/mute_test.ps1` — 8 asercji (wyciszanie innych aplikacji; wymaga `ffplay` w PATH i zbudowanego `examples/audio_sessions`).
- `narzedzia/testy/hotkey_test.ps1` — 7 asercji (przechwycenie skrótu, zapis do configu, działanie na żywo, Esc anuluje).
- `narzedzia/testy/tray_settings_test.ps1` — 12 asercji (Tryb oszczędny, Szybkie dekodowanie, Okno na górze, nagrywanie, Informacje).
- `narzedzia/testy/p1_fixes_test.ps1` — 5 asercji (uszkodzony config → kopia `.bad` + naprawa; zajęty skrót → karta błędu).
- `narzedzia/testy/audyt_r2_test.ps1` — 8 asercji (jedna instancja, zmiana skrótu po rejestracji, powrót na Mouse4, Informacje w trybie edycji).

Testy PowerShell uruchamiaj z katalogu projektu: `powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia\testy\smoke.ps1` (aplikacja musi być zbudowana i wdrożona; skrypty startują/zabijają własną instancję i przywracają `config.toml`).

## Konfiguracja (`out/aplikacja/config.toml`)

Wszystkie opcje (restart po zmianie): `hotkey` (`"Ctrl+Shift+Space"`, `"Alt+Z"`, `"F9"`, `"Insert"`, `"Mouse4"`, `"Mouse5"`), `model`, `vad`, `para`, `langs`, `threads`, `always_on`, `silence_timeout_sec`, `paragraph_pause_sec`, `position` (`bottom-center`/`top-center`), `width`, `max_height`, `margin_x`, `margin_y`, `font` (alias/ścieżka `.ttf`/`""`), `font_size`, `ui_font_size`, `mute_others`, `beam` (1–4), `low_cpu`.
Wartości `default()` = wdrożony `config.toml`; po uszkodzeniu/usunięciu pliku aplikacja odtwarza go z kopią `.bad`.

## Pułapki

- **Ukryte okno nie dostaje WM_PAINT/RedrawRequested** — `ctx.request_repaint()` z obcego wątku nie wybudza pętli eframe przy `SW_HIDE`. Wybudzanie robi wyłącznie `win::wake_ui` (wątek `ui-wake`: `ShowWindow(SW_SHOWNOACTIVATE)`, potem `request_repaint`). Hook myszy i callback tray tylko wysyłają na kanał (żadnych blokujących wywołań Win32 w hooku).
- `ShowWindow` w hooku/tray jest zakazany (Windows zdejmuje hook po `LowLevelHooksTimeout`).
- Zmiana skrótu na żywo jest transakcyjna: config zapisywany po `REG_OK` z wątku hotkeya, przy `REG_FAILED` powrót do starego skrótu (`resolve_reg_result`).
- Zamknięcie okna (Alt+F4) sprząta w `eframe::App::on_exit` (glow: `on_exit(&mut self, _gl: Option<&eframe::glow::Context>)`); tray „Zakończ” sprząta przed `process::exit(0)`.
- `windows-sys` musi mieć `Win32_Security` (dla `CreateMutexW`) i `Win32_Graphics_Gdi`; `windows` musi mieć `Win32_System_Com_StructuredStorage` + `Win32_System_Variant`.
- `windres` nieobecny w PATH → exe bez ikony/wersji (ostrzeżenie `cargo:warning=`).
- Smoke: `drag does not move window` porównuje L/R/B (okno zakotwiczone dolną krawędzią rośnie w górę, gdy dojdzie linia podglądu — T zmienia się legalnie).
