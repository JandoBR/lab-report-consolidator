#!/usr/bin/env bash
# Compila la app para Windows (x86_64-pc-windows-gnu) desde Linux.
# Pensado para correr dentro de `nix develop .#windows`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TARGET="x86_64-pc-windows-gnu"
OUT="$ROOT/dist-windows"

echo "== Dependencias (CLI de Tauri) =="
npm ci

echo "== Frontend =="
npm --prefix frontend ci
npm --prefix frontend run build

echo "== Tauri (Windows, instalador NSIS) =="
# `npm run build` dispara prebuild -> sync-version.mjs (versión desde Cargo.toml).
npm run build -- --target "$TARGET" --bundles nsis

echo "== Empaquetando instalador =="
# El instalador NSIS incluye WebView2Loader.dll (tauri-bundler >= 2.2.2), así
# que es un único .exe para el usuario.
SETUP="$(find "$ROOT"/target "$ROOT"/src-tauri/target \
  -path '*bundle/nsis/*.exe' 2>/dev/null | head -1 || true)"
[ -n "$SETUP" ] || { echo "No se encontró el instalador .exe"; exit 1; }

rm -rf "$OUT"
mkdir -p "$OUT"
cp "$SETUP" "$OUT/"
ls -la "$OUT"
