# Consucaribe

Desktop app that extracts the results tables from PDF reports
(laboratory test reports, biogas monitoring) and consolidates them into
Excel. Tables that share the same headers are combined.

A single Rust binary + Tauri v2 desktop shell (no Python sidecar).

## Continuous integration (Forgejo)

`.forgejo/workflows/build.yml` has a **windows** job: it cross-compiles
`x86_64-pc-windows-gnu` with the `.#windows` devShell (mingw + fenix), packages
an **NSIS installer** and publishes it as a **release**
(`v<version>-<run number>`, on the repository's Releases page);
the 10 newest are kept.

```bash
nix develop .#windows --command bash scripts/build-windows.sh
```

The flake also exposes a Linux package (`packages.consucaribe`) for declarative
installation on NixOS:

```bash
nix build .#default
```

Note: CI may require runner adjustments (Nix version, available actions).

## Structure

```
crates/engine/   Rust engine (pdfsink-rs + rust_xlsxwriter)
src-tauri/       desktop shell; commands that expose the engine
frontend/        React + TypeScript + Tailwind interface
tests/fixtures/  synthetic PDF fixtures for the integration tests
```

## Desktop app (development)

```bash
npm install                      # Tauri CLI (root)
npm --prefix frontend install    # frontend dependencies
nix develop -c npm run dev       # builds and opens the window
```

The interface has a **Tamaño** selector (Normal / Grande / Muy grande / Máximo)
that scales the whole UI and is remembered between sessions.

### Note for Linux / Wayland

WebKitGTK (GTK3) can receive an invalid DPI on Wayland
(`gdk_screen_get_resolution()` returns -1), which yields
`devicePixelRatio = -1/96` and collapses the interface. The shell detects it and
uses XWayland automatically when available. To force Wayland:

```bash
GDK_BACKEND=wayland nix develop -c npm run dev
```

## Engine (Rust)

```bash
cargo test -p consucaribe-engine
```

The engine replicates the behaviour of the archived Python project and is
validated against `muestras/Muestras/` (28 tables per laboratory report, a
consolidated group of 148 rows, 14 biogas tables, filtering of results tables,
etc.).

## Layout of the exported workbook

- `Indice`: list of the workbook sheets.
- `por_archivo`: one sheet per PDF, with all its tables stacked and labelled.
- `por_tipo`: one sheet per table type (same header), combining files.
- `ambos` (default): the two above.
- By default only results tables are included; this can be turned off.

## Archived Python

`archive/python-sidecar/` keeps the original implementation (engine + FastAPI
API + CLI). It can be run as a reference:

```bash
uv run --project archive/python-sidecar pytest
uv run --project archive/python-sidecar consucaribe -o salida.xlsx muestras/Muestras
```

## Where things are stored

- `<app data>/settings.json`: settings shared by all
  projects (options, size, per-table-type configuration).
- `<app data>/projects/<id>/`: each project, with a copy of its PDFs, the
  table cache, hand-written values and what was unchecked.

The Excel workbook is fully regenerated on every export and left read-only.

## Current limitations

- Multi-row headers (merged cells) are kept only in their
  top row; sub-header rows may end up as data rows.
- Available consolidation profiles: measurement list, comparative table
  and BC WQI index. The ones for the other report types in the
  reference workbook (`muestras/attachments/CONSOLIDADO … 2026.xlsx`) and
  the annual report are still missing; see `docs/backlog.md`.
