#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Pobiera modele tinyasr (ASR pl-cs-sk + Silero VAD + tinypar) do out/aplikacja/models (lokalnie przy aplikacji).

Użycie:  python narzedzia/pobierz_modele.py
Sprawdza sha256 pobranych plików (jeśli upstream zmieni plik pod tym samym URL-em — skrypt to zgłosi).
"""
import gzip
import hashlib
import shutil
import urllib.request
from pathlib import Path

BASE = "https://raw.githubusercontent.com/dkaraush/tinyasr/main/models/"
DEST = Path(__file__).resolve().parent.parent / "out" / "aplikacja" / "models"
FILES = {
    # nazwa docelowa: (nazwa w repo, sha256 po gunzip)
    "pl-cs-sk.tzf": ("pl-cs-sk.tzf.gz", "85fe86f3c4dd21c290d8e564def1b3c0b45c92590a39f17baf3205d16189ca84"),
    "silero_vad.onnx": ("silero_vad.onnx.gz", "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31"),
    "tinypar.tpar": ("tinypar.tpar.gz", "0a1d94dd4580a67ba3a38946ff66681e2640bf02e411604410a12b6103896ac9"),
}


def sha256(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    DEST.mkdir(parents=True, exist_ok=True)
    for name, (remote, want) in FILES.items():
        dst = DEST / name
        if dst.exists() and sha256(dst) == want:
            print(f"ok   {name}")
            continue
        url = BASE + remote
        tmp = DEST / (name + ".gz")
        print(f"pobieram {url}")
        with urllib.request.urlopen(url, timeout=120) as r, open(tmp, "wb") as f:
            shutil.copyfileobj(r, f)
        with gzip.open(tmp, "rb") as src, open(dst, "wb") as out:
            shutil.copyfileobj(src, out)
        tmp.unlink()
        got = sha256(dst)
        if got != want:
            print(f"BŁĄD: {name} sha256 {got} != oczekiwane {want} (upstream zmienił model?)")
            return 1
        print(f"ok   {name}")
    print("modele gotowe w", DEST)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
