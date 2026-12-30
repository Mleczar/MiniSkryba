# MiniSkryba

Dyktowanie na Windows bez chmury. Wciskasz skrót, mówisz, a tekst ląduje w tym oknie, w którym masz kursor. Nagranie nigdzie nie wychodzi z komputera.

Silnik: [tinyasr](https://github.com/dkaraush/tinyasr) (INT4, Apache-2.0) plus Silero VAD i tinypar. Interfejs: Rust i eframe/egui.

## Pobranie

Nie chcesz budować ze źródeł? Gotowy zip (exe + config + modele) leży w [Releases](https://github.com/Mleczar/MiniSkryba/releases/latest): rozpakuj i uruchom `miniskryba.exe`.

## Jak to działa

- `Mouse4` (albo ikona w zasobniku, albo własny skrót z klawiatury) zaczyna nagrywanie. Na pasku widać falę, timer i podgląd tekstu na żywo.
- Drugi klik kończy nagrywanie i puszcza rozpoznawanie. Tekst wkleja się jeden raz (Ctrl+V) do aktywnego okna, a pełna wersja zostaje w schowku. `×` anuluje.
- Podczas nagrywania inne aplikacje grające w tle są wyciszane; dźwięk wraca, gdy skończysz (opcja `mute_others`).
- Prawy klik na ikonie otwiera menu: Pokaż / ukryj okno, Zmień skrót…, Tryb oszczędny (`low_cpu`), Szybkie dekodowanie (`beam` 1 ↔ 4), Okno na górze, Informacje…, Zakończ. Karta Informacje opisuje każdą opcję i wymienia licencje.
- Ustawienia mieszczą się w `config.toml` obok exe: hotkey, ścieżki modeli, język, wątki, czasy ciszy i akapitów, pozycja i rozmiar okna, czcionka, wyciszanie, beam, low_cpu. Zmiany działają po restarcie.

## Czego nie robi

- Nie czyta plików audio (mp3, wav, ogg…). To dyktafon z mikrofonu i nic więcej.
- Nie łączy się z siecią. Nic nie jest wysyłane ani sprawdzane.
- Nie ma instalatora. Jeden exe, config i modele w jednym katalogu.

## Wymagania

Windows 10/11 x64 i procesor z AVX2. Modele (42,7 MB) pobierze `python narzedzia/pobierz_modele.py`.

## Budowa

Szczegóły w [BUILDING.md](BUILDING.md). Szybka droga: `bash narzedzia/zbuduj.sh` (testy, build i kopia exe do `out/aplikacja/`). Testy PowerShell leżą w `narzedzia/testy/`.

## Licencja

Kod aplikacji jest na [MIT](LICENSE). Silnik tinyasr: Apache-2.0 (dkaraush). Modele: YODAS v3 (CC BY 3.0) i Silero VAD (MIT). Pełne noty w [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
