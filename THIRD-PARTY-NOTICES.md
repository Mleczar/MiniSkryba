# Składniki zewnętrzne

MiniSkryba (kod w `narzedzia/tiny-dictate/`) jest programem własnym, licencjonowanym na MIT (patrz `LICENSE`).
Korzysta z poniższych komponentów i modeli — przy kopiowaniu/dystrybucji zachowaj ich noty:

## Silnik: tinyasr (Apache-2.0)

- Autor: dkaraush — https://github.com/dkaraush/tinyasr (commit `c2e03f2`, 2026-12-29)
- Licencja: Apache License 2.0 — pełny tekst w `narzedzia/tinyasr/LICENSE`
- Źródła skompilowane w exe (`narzedzia/tinyasr/`)

## Modele

- **pl-cs-sk.tzf** — model ASR (Zipformer/Zapformer INT4); wytrenowany m.in. na **YODAS v3** (ESPnet, CC BY 3.0 — https://huggingface.co/datasets/espnet/yodas3); pochodzi z repozytorium tinyasr. Modele nie są częścią tego repo — pobiera je `narzedzia/pobierz_modele.py`.
- **Silero VAD** (`silero_vad.onnx`, MIT) — https://github.com/snakers4/silero-vad
- **tinypar** (`tinypar.tpar`) — część tinyasr (Apache-2.0)

## Biblioteki Rust

`eframe`/`egui` (MIT/Apache-2.0), `cpal` (Apache-2.0), `windows`/`windows-sys` (MIT/Apache-2.0), `enigo` (MIT), `arboard` (MIT/Apache-2.0), `serde` (MIT/Apache-2.0), `toml` (MIT/Apache-2.0), `anyhow` (MIT/Apache-2.0) — pełna lista wersji w `narzedzia/tiny-dictate/Cargo.lock`.
