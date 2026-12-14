#!/usr/bin/env bash
# Compila la app del informe anual para Windows (x86_64-pc-windows-gnu) desde
# Linux. Pensado para correr dentro de `nix develop .#windows`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TARGET="x86_64-pc-windows-gnu"
OUT="$ROOT/dist-windows-annual"
# La app anual no tiene package.json propio: su frontend resuelve las
# dependencias desde el frontend principal con este symlink.
LINK="annual-app/frontend/node_modules"

echo "== Dependencias (CLI de Tauri) =="
npm ci

echo "== Frontend =="
npm --prefix frontend ci
[ -e "$LINK" ] || ln -sfn ../../frontend/node_modules "$LINK"
npm --prefix annual-app/frontend run build

echo "== Tauri (Windows, instalador NSIS) =="
# Las dos apps comparten el target del workspace, así que se limpia su bundle
# para no recoger el instalador de la app principal.
rm -rf "target/$TARGET/release/bundle/nsis" \
	"annual-app/src-tauri/target/$TARGET/release/bundle/nsis"
# `npm run build:annual` entra en annual-app y llama al CLI, igual que en
# desarrollo; aquí solo se le pasan el target y el bundle.
npm run build:annual -- --target "$TARGET" --bundles nsis

echo "== Empaquetando instalador =="
# El instalador NSIS incluye WebView2Loader.dll (tauri-bundler >= 2.2.2), así
# que es un único .exe para el usuario.
SETUP="$(find "$ROOT"/target "$ROOT"/annual-app/src-tauri/target \
	-path '*bundle/nsis/*.exe' 2>/dev/null | head -1 || true)"
[ -n "$SETUP" ] || {
	echo "No se encontró el instalador .exe"; exit 1
}

rm -rf "$OUT"
mkdir -p "$OUT"
cp "$SETUP" "$OUT/"
ls -la "$OUT"
