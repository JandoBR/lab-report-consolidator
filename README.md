# Lab Report Consolidator

**Consucaribe** is a desktop app that turns laboratory and environmental
monitoring PDFs into a consolidated Excel workbook. It extracts the results
tables, groups them by monitoring program, and computes the quality indices and
legal-limit checks used in Colombian environmental reporting.

![Consolidated matrix with the legal limits and the monitoring programs](docs/screenshot.png)

## What it does

- Extracts results tables from PDF lab reports and the stability `.xlsx`
  annexes — deterministic, no LLM.
- Groups tables by monitoring program (groundwater, surface water, runoff,
  leachate, collectors, biogas, particulate matter, stability), keyed by
  **header + program**.
- Computes water-quality indices (BC WQI, CCME WQI, ICOMO, ICOSUS, ICA), the
  air-quality index of PM10/PM2.5 (Res. 2254), the biogas greenhouse-gas
  calculation and the stability tables (mesh differences and piezometers).
- Checks values against the applicable norms (Decreto 1076, Res. 631/2015,
  Res. 1256/2021), with per-site overridable limits.
- Exports to Excel: one sheet per file or per table type, with provenance
  (source file and page) and optional numeric cells.

## Stack

- **Rust engine** (`crates/engine`): PDF tables → groups → profiles, and
  `rust_xlsxwriter` for the workbook.
- **Tauri v2** desktop shell (`src-tauri`).
- **React + TypeScript + Tailwind** interface (`frontend`).

## How to run

Requires Nix (toolchain) and Node.

```bash
nix develop
npm ci
npm --prefix frontend ci
npm run tauri dev
```

Tests and build:

```bash
nix develop -c cargo test
npm --prefix frontend run build
```

The integration tests run over small **synthetic** PDFs and an `.xlsx` stability
annex in `tests/fixtures` (regenerate them with
`uv run --with reportlab --with openpyxl python tests/fixtures/generate.py`
and `uv run --with openpyxl python tests/fixtures/generate_stability.py`).

## How it works

1. `pdfsink-rs` reads the tables on each PDF page; the stability `.xlsx`
   annexes are read with `calamine` and flattened to one table.
2. The engine applies the extraction settings and merges tables that continue
   across pages of the same document.
3. Tables are grouped by **header + program** (plus the parameter for the
   subcontracted `R …` reports); the program is classified from
   the client reference, the file name, the table header and the table caption
   with ordered keyword rules (first match wins, so order matters).
4. A **profile** turns a group into one or more sheets: plain list, pivot
   matrix, water-quality indices, the PM10/PM2.5 air index, the stability
   tables, or the biogas emissions block.
5. The workbook is written with provenance and, optionally, numeric cells.

![Reviewing an extracted table, with its source file and page](docs/review.png)

## Rules and profiles as data

- `crates/engine/assets/rules.default.json` ships the default program rules and
  display labels.
- A `rules.json` next to the app data (`<app_data>/rules.json`) overrides them
  for a site:

  ```json
  {
    "rules": [{ "contains": "superficial", "program": "agua_superficial" }],
    "labels": { "agua_superficial": "Agua superficial" },
    "expected_programs": ["agua_subterranea", "agua_superficial", "agua_lixiviado", "estabilidad"]
  }
  ```

  `expected_programs` is the checklist shown when a project is opened: the
  application lists the programs with no reports yet.

  An invalid or unreadable file falls back to the bundled defaults.
- Program ids and profile ids are stable; only labels are display strings.

## Annual report app

A second program in the same repository, for the **annual** reports. It is a
separate binary (not a mode of the consolidator). One set of steps serves every
topic; for now, the **ANLA** groundwater deliverable and the management plan.

```bash
nix develop
npm --prefix frontend ci
npm run dev:annual
```

The annual app resolves its dependencies from the main `frontend` through the
`node_modules` symlink, so the install above covers both.

- `annual-app/` — the Tauri app (`consucaribe-annual-app`). Its
  `frontend/node_modules` is a symlink to the main one; Vite dedupes React, and
  a few components are imported from `../../frontend/src`.
- `crates/anla` (`consucaribe-anla`) — builds the three ANLA groundwater tables,
  validates them and writes **one `.xlsx` per table**. The layouts come from the
  ANLA data dictionary: `scripts/gen_anla_schema.py DICCIONARIO.xlsx
  crates/anla/schema` fills `crates/anla/schema/*.json` (no field list in the
  code).
- The same export writes `Historico_pozos.xlsx`: every result of the loaded
  reports, a sheet per year with the wells side by side per quarter, plus the
  ICOMO, ICOSUS and BC WQI indices (`crates/anla/src/history*.rs`).
- The management plan `.docx` is added together with the PDFs; a copy stays in
  the project and `Plan_de_manejo.xlsx` comes out of the same export
  (`annual-app/src-tauri/src/api/plan_manejo.rs`).
- `crates/anla/rules/parametros_subterranea.json` — the parameter mapping as
  data (name + unit must match; no exact code means `1081 Otro`).
- The interface is Spanish: projects (one per annual report), report list,
  project data form saved as `proyecto.json` inside each project folder
  (`<app data>/projects/<id>/`), a searchable list of tables by topic with their
  preview, issues panel and a single «Exportar a Excel». Missing data is left
  empty and listed as pending. Errors warn but do not stop the export: a value
  that cannot be read stays empty and `LEAME.txt` lists it.

### Windows installer

The annual app is cross-compiled from Linux in the `windows` dev shell:

```bash
nix develop .#windows -c bash scripts/build-windows-annual.sh
```

The script installs the main `frontend` dependencies (which the annual frontend
resolves through the `node_modules` symlink), builds the annual frontend, and
leaves the NSIS `.exe` in `dist-windows-annual/`. Building for the client,
`consucaribe-data/scripts/build-client.sh` copies the private project seed over
`annual-app/src-tauri/proyecto.seed.json` before running this script, so the
installer ships that seed as a resource.

## License

MIT — see [LICENSE](./LICENSE).
