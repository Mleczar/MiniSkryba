#!/usr/bin/env bash
# Build + wdrożenie MiniSkryby: cargo test + cargo build -> out/aplikacja/ (z backupem poprzedniego exe).
# Wymagania: Rust (target x86_64-pc-windows-gnu) + MinGW-w64 GCC (windres) w PATH.
# Użycie: bash narzedzia/zbuduj.sh [dodatkowe argumenty cargo]   (z dowolnego katalogu)
set -euo pipefail

SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJ="$(dirname "$SCRIPTS")"
SRC="$SCRIPTS/tiny-dictate"
APP="$PROJ/out/aplikacja"
TARGET="$SRC/target/release"
STARE="$PROJ/out/stare"

if tasklist 2>/dev/null | grep -qi 'miniskryba'; then
  echo "STOP: miniskryba.exe działa - zamknij go (tray -> Zakończ) przed podmianą exe." >&2
  exit 1
fi

cd "$SRC"
cargo test --release --lib
cargo build --release "$@"
mkdir -p "$APP"

STAMP=$(date +%Y%m%d-%H%M%S)
mkdir -p "$STARE/$STAMP"
# stary exe (także nazwy sprzed zmiany nazwy) trafia do out/stare/<stamp>/
cp -f "$APP/miniskryba.exe" "$STARE/$STAMP/" 2>/dev/null || true
cp -f "$APP/tinyskryba.exe" "$STARE/$STAMP/" 2>/dev/null || true
cp -f "$TARGET/miniskryba.exe" "$APP/"
rm -f "$APP/tiny-dictate.exe" "$APP/tiny-dictatew.exe" "$APP/tinyskrybaw.exe" "$APP/tinyskryba.exe"
echo "ok: skopiowano miniskryba.exe do $APP (poprzednie w $STARE/$STAMP)"
