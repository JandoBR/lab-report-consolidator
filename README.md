# Lab Report Consolidator

**Consucaribe** is a desktop app that turns laboratory and environmental
monitoring PDFs into a consolidated Excel workbook. It extracts the results
tables, groups them by monitoring program, and computes the quality indices and
legal-limit checks used in Colombian environmental reporting.

![Consolidated matrix with the legal limits and the monitoring programs](docs/screenshot.png)

## What it does

- Extracts management plan cards (PMA) from `.docx` documents.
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
3. Tables are grouped by **header + program**; the program is classified from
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

## License

MIT — see [LICENSE](./LICENSE).
