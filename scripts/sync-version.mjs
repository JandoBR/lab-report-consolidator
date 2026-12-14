#!/usr/bin/env node
// Fuente única de la versión de cada app: su Cargo.toml.
// Sincroniza tauri.conf.json, los package.json (raíz y frontend), el
// Cargo.toml de sus crates propios y los archivos de lock
// (package-lock.json y Cargo.lock).
//
//   node scripts/sync-version.mjs                  # propaga la de la app principal
//   node scripts/sync-version.mjs 0.2.0            # fija su versión y propaga
//   node scripts/sync-version.mjs --annual [0.1.1] # igual, para la app anual
//   node scripts/sync-version.mjs --annual --check # comprueba sin escribir nada
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

const apps = {
  main: {
    cargo: "src-tauri/Cargo.toml",
    crates: ["crates/engine/Cargo.toml"],
    fields: [
      "src-tauri/tauri.conf.json",
      "package.json",
      "frontend/package.json",
    ],
    npmLocks: ["package-lock.json", "frontend/package-lock.json"],
    cargoLocks: ["Cargo.lock", "src-tauri/Cargo.lock"],
  },
  annual: {
    cargo: "annual-app/src-tauri/Cargo.toml",
    crates: ["crates/anla/Cargo.toml"],
    fields: [
      "annual-app/src-tauri/tauri.conf.json",
      "annual-app/frontend/package.json",
    ],
    npmLocks: [],
    cargoLocks: ["Cargo.lock"],
  },
};

const args = process.argv.slice(2);
const check = args.includes("--check");
const app = apps[args.includes("--annual") ? "annual" : "main"];
const arg = args.find((a) => !a.startsWith("--"));

const cargoPath = join(root, app.cargo);

let cargo = readFileSync(cargoPath, "utf8");
const found = cargo.match(/\[package\][\s\S]*?\nversion\s*=\s*"([^"]+)"/);
if (!found) {
  console.error(`No se encontró la versión en ${app.cargo}`);
  process.exit(1);
}

let version = found[1];

if (arg) {
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(arg)) {
    console.error(`Versión inválida: ${arg}`);
    process.exit(1);
  }
  version = arg;
}

function read(path) {
  try {
    return readFileSync(join(root, path), "utf8");
  } catch {
    return null;
  }
}

function crateField(text, field) {
  return text?.match(
    new RegExp(`\\[package\\][\\s\\S]*?\\n${field}\\s*=\\s*"([^"]+)"`),
  )?.[1];
}

// Los package.json y tauri.conf.json repiten la versión en un campo.
function syncField(path) {
  const text = read(path);
  if (text === null) return;
  const updated = text.replace(/("version"\s*:\s*")[^"]*(")/, `$1${version}$2`);
  if (check) {
    const current = text.match(/"version"\s*:\s*"([^"]*)"/)?.[1];
    if (current !== version) mismatch(path, current);
    return;
  }
  if (updated !== text) writeFileSync(join(root, path), updated);
}

// Los package-lock.json repiten la versión del paquete raíz en dos sitios.
// Se reescriben como JSON (mismo formato que npm) para no depender del orden.
function syncNpmLock(path) {
  const text = read(path);
  if (text === null) return;
  const lock = JSON.parse(text);
  if (check) {
    if (lock.version !== version) mismatch(path, lock.version);
    const pkg = lock.packages?.[""];
    if (pkg && pkg.version !== version) mismatch(path, pkg.version);
    return;
  }
  lock.version = version;
  if (lock.packages?.[""]) lock.packages[""].version = version;
  const updated = JSON.stringify(lock, null, 2) + "\n";
  if (updated !== text) writeFileSync(join(root, path), updated);
}

// Los Cargo.lock llevan la versión de los crates propios. Si quedara vieja,
// los builds con el lock congelado (el paquete de Nix) fallarían.
function syncCargoLock(path) {
  const text = read(path);
  if (text === null) return;
  let updated = text;
  for (const name of crateNames) {
    if (check) {
      const current = text.match(
        new RegExp(`name = "${name}"\\nversion = "([^"]+)"`),
      )?.[1];
      if (current !== undefined && current !== version) {
        mismatch(`${path} [${name}]`, current);
      }
      continue;
    }
    const entry = new RegExp(`(name = "${name}"\\nversion = ")[^"]+(")`);
    updated = updated.replace(entry, `$1${version}$2`);
  }
  if (!check && updated !== text) writeFileSync(join(root, path), updated);
}

const mismatches = [];

function mismatch(path, current) {
  mismatches.push(`${path}: tiene ${current}, debería ser ${version}`);
}

// Los crates propios de la app llevan su misma versión.
const crates = [{ path: app.cargo, text: cargo }];
for (const path of app.crates) {
  const text = read(path);
  if (text !== null) crates.push({ path, text });
}
const crateNames = crates.map((c) => crateField(c.text, "name")).filter(Boolean);

for (const { path, text } of crates) {
  const current = crateField(text, "version");
  if (check) {
    if (current !== version) mismatch(path, current);
    continue;
  }
  const updated = text.replace(
    /(\[package\][\s\S]*?\nversion\s*=\s*")[^"]+(")/,
    `$1${version}$2`,
  );
  if (updated !== text) writeFileSync(join(root, path), updated);
}

for (const path of app.fields) syncField(path);
for (const path of app.npmLocks) syncNpmLock(path);
for (const path of app.cargoLocks) syncCargoLock(path);

if (check) {
  if (mismatches.length) {
    for (const line of mismatches) console.log(line);
    process.exit(1);
  }
  console.log(`versión: ${version} (sincronizada)`);
} else {
  console.log(`versión: ${version}`);
}
