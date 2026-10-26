#!/usr/bin/env node
// Fuente única de la versión: src-tauri/Cargo.toml.
// Sincroniza tauri.conf.json, los package.json (raíz y frontend), el
// Cargo.toml del motor y los archivos de lock (package-lock.json y Cargo.lock).
//
//   node scripts/sync-version.mjs          # propaga la del Cargo.toml
//   node scripts/sync-version.mjs 0.2.0    # fija la del Cargo.toml y propaga
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const cargoPath = join(root, "src-tauri/Cargo.toml");

let cargo = readFileSync(cargoPath, "utf8");
const found = cargo.match(/\[package\][\s\S]*?\nversion\s*=\s*"([^"]+)"/);
if (!found) {
  console.error("No se encontró la versión en src-tauri/Cargo.toml");
  process.exit(1);
}

let version = found[1];

// El nombre del crate, para encontrar su entrada en los Cargo.lock.
const crateName = cargo.match(/\[package\][\s\S]*?\nname\s*=\s*"([^"]+)"/)?.[1];

const arg = process.argv[2];
if (arg) {
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(arg)) {
    console.error(`Versión inválida: ${arg}`);
    process.exit(1);
  }
  version = arg;
  const updated = cargo.replace(
    /(\[package\][\s\S]*?\nversion\s*=\s*")[^"]+(")/,
    `$1${version}$2`,
  );
  if (updated !== cargo) writeFileSync(cargoPath, updated);
}

// El motor lleva la misma versión que la app.
const enginePath = join(root, "crates/engine/Cargo.toml");
let engineName;
try {
  const engine = readFileSync(enginePath, "utf8");
  engineName = engine.match(/\[package\][\s\S]*?\nname\s*=\s*"([^"]+)"/)?.[1];
  const updated = engine.replace(
    /(\[package\][\s\S]*?\nversion\s*=\s*")[^"]+(")/,
    `$1${version}$2`,
  );
  if (updated !== engine) writeFileSync(enginePath, updated);
} catch {
  // Sin motor no hay nada que sincronizar.
}

function syncField(path) {
  let text;
  try {
    text = readFileSync(path, "utf8");
  } catch {
    return;
  }
  const updated = text.replace(/("version"\s*:\s*")[^"]*(")/, `$1${version}$2`);
  if (updated !== text) writeFileSync(path, updated);
}

// Los package-lock.json repiten la versión del paquete raíz en dos sitios.
// Se reescriben como JSON (mismo formato que npm) para no depender del orden.
function syncNpmLock(path) {
  let text;
  try {
    text = readFileSync(path, "utf8");
  } catch {
    return;
  }
  const lock = JSON.parse(text);
  lock.version = version;
  if (lock.packages?.[""]) lock.packages[""].version = version;
  const updated = JSON.stringify(lock, null, 2) + "\n";
  if (updated !== text) writeFileSync(path, updated);
}

// Los Cargo.lock llevan la versión de los crates propios (app y motor). Si
// quedara vieja, los builds con el lock congelado (el paquete de Nix) fallarían.
function syncCargoLock(path) {
  let text;
  try {
    text = readFileSync(path, "utf8");
  } catch {
    return;
  }
  let updated = text;
  for (const name of [crateName, engineName]) {
    if (!name) continue;
    const entry = new RegExp(`(name = "${name}"\\nversion = ")[^"]+(")`);
    updated = updated.replace(entry, `$1${version}$2`);
  }
  if (updated !== text) writeFileSync(path, updated);
}

syncField(join(root, "src-tauri/tauri.conf.json"));
syncField(join(root, "package.json"));
syncField(join(root, "frontend/package.json"));

syncNpmLock(join(root, "package-lock.json"));
syncNpmLock(join(root, "frontend/package-lock.json"));
syncCargoLock(join(root, "Cargo.lock"));
syncCargoLock(join(root, "src-tauri/Cargo.lock"));

console.log(`versión: ${version}`);
