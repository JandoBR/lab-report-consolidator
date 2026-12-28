# Implementation log

Chronological record of what has been implemented. The architecture is in
[docs/diseno.md](./diseno.md); pending work in [docs/backlog.md](./backlog.md);
and the decisions in [docs/decisiones/](./decisiones/).

Summary: desktop app (Rust/Tauri + React) that extracts the results tables from
PDF reports and consolidates them by type. The engine
(`crates/engine`) is deterministic and testable without an interface; the profiles
(`default`, `pivote`, `bc_wqi`) define the shape of each sheet; and
**projects** accumulate reports over time and regenerate a read-only
Excel workbook. A second program in the same repository (`annual-app`, §13 of
the design document) builds the ANLA tables of the annual report from the same
engine. The rest of the document is the chronological detail.

## 2026-09-28 — Migration to Rust + Tauri

- `a6cd1c0` Consucaribe desktop app to extract tables from PDF.
- `acffd7f` extraction engine reimplemented in Rust (`crates/engine`,
  `pdfsink-rs` + `rust_xlsxwriter`). The Python sidecar is archived in
  the archived Python sidecar as a reference.
- `980f020` the app runs the engine directly through Tauri commands.
- `000f707` merging of tables with the same header within a document.

## 2026-09-28 — Interface and review

- `8501119` responsive analysis with explicit progress and confirmation.
- `aa4c2e7` a single export action in the final step.
- `ce7e5b8` inline options instead of a hidden panel.
- `0c8b211` / `297ef3f` hide tables and columns, globally, respected
  on export.
- `3907b3e` collapsing of merged cells, hiding by index and contained
  scroll.
- `c120143` dropping of repeated header rows; hiding any column, including the
  metadata one.
- `c25496e` always-visible column checks; clearer current table.
- `84b49ae` hiding individual rows.
- `c8c68fa` appending sheets when the destination workbook already exists.

## 2026-09-28 — Engine: headers and sections

- `9f587a3` cautious handling of multi-row headers and cleaning of
  sections.
- `a0d7d4a` `Sección` column to distinguish sections of a table.
- `39c3058` sub-header below the header and count rows per section.

## 2026-09-28 — Export and settings

- `8b07133` renaming and reordering columns per table type.
- `66d10a1` remembering the last settings and export mode.
- `9b09a06` export per table is removed.
- `96d4f6d` cancelling an analysis in progress.

## 2026-09-28 / 2026-09-29 — CI and packaging

- `329d116` Forgejo workflow for the Windows cross-build and Flatpak.
- `efd7884` the evaluation of the Windows cross is fixed and the Nix
  package is added; **Flatpak is discarded**.
- `2e47a83`…`b1482af` runner adjustments without `nixbld`: Nix config,
  PATH of the existing Nix, `upload-artifact@v3`.
- `bf922ee` standard nixpkgs mingw cross, without a custom `winpthreads`.
- `9f77a67` installing the root deps to have the Tauri CLI available.
- `643b822` `icon.ico` for the Windows resource.
- `d5ef568` `-L` for winpthreads at link time.
- `aecbcb5` → `f80fc55` going from a loose `.exe` to an **NSIS installer**
  (it includes WebView2Loader.dll and can bootstrap the WebView2 runtime).
- `cbba8df` `src-tauri/Cargo.toml` as the single source of the version
  (`scripts/sync-version.mjs` propagates it to `tauri.conf.json` and to the
  `package.json` files; the flake reads it with `lib.importTOML`).

## 2026-09-29 — Columns and persistence

- `c22bf33` responsive cancellation and hiding/renaming/reordering columns in
  place.
- `2059d8a` drag-to-reorder with `ref` (not state) and renaming of columns without
  a name.
- `5cc9138` columns without header or data are skipped.
- `27a6639` column configuration persisted per header signature;
  unique keys for duplicated names.
- `e47864b` / `053f4ee` cap on persisting column configs (5 MB).

## 2026-09-29 — Review: usability

- "Analizar los archivos" button moved to a sticky side panel, so that
  it is not lost when scrolling with many files.
- Double clicking a file, table or consolidated group opens the source PDF
  with the default application (Rust command `open_file`, without plugins). On
  NixOS `NIXOS_XDG_OPEN_USE_PORTAL` is removed to avoid depending on the portal
  (which did not launch OnlyOffice), with `gio open` as a fallback. The engine only
  exposes the file name, so the app resolves the full path from the selected PDFs.
  There is also an "Abrir PDF" button in each row.
- Selection and preview states **independent** for "Por archivo" and
  "Consolidado": switching views keeps the table chosen in each one.
- When appending to an existing workbook with `Indice`, the index is **extended**
  with the new rows (rewriting the sheet names if there was a collision) instead
  of dropping the generated index.

## 2026-09-29 — Documentation

- `docs/backlog.md` and `docs/implementation-log.md` are created. There was no
  previous design documentation.

## 2026-10-02 — Consolidation profiles (Phase 1: mechanism)

**Hybrid (C)** approach: predefined profiles in the engine, with two ways of
defining them and with a lifecycle (active/archived). The app only assigns them.

- New `crates/engine/src/profiles.rs`:
  - `TableConfig`/`TableConfigs` (previously `ColumnConfig`/`ColumnConfigs`) with
    `profile` and `params`; `serde(default)` → compatible with what is already
    stored.
  - `ProfileInfo` + `ProfileStatus` (active/archived) and a `registry()` registry;
    `list_profiles()` publishes active and archived ones.
  - `ProfileImpl::Native(fn)` (Rust, for calculations) and `ProfileImpl::Steps(Vec<Step>)`
    (declarative DSL: `Emit`/`Keep`/`Drop`/`Rename`/`Order`) as the seam for
    Phase 2.
  - `ProfileBlock { title, columns, data_start, rows }`: the consolidated sheet is
    a sequence of blocks stacked in the **same sheet**.
  - `default` = `excel::default_group_profile` (current behaviour untouched).
- The export of groups goes through `build_profile`; if the `id` does not exist,
  it falls back to the default profile.
- Tauri: `profiles()` command; the IPC argument `columns` → `configs`.
- Frontend: `TableConfig` type; `getProfiles()`; "Perfil" selector in the
  configuration strip per signature; persistence migrated to `consucaribe.tables.v1`
  (it reads the old key `consucaribe.columns.v1` and adds `profile:"default"`).
- Tests: `eval_steps`, `list_profiles` and the unknown-profile fallback. The
  rest of the suite (7 lib + 13 corpus) stays green.

Note (updated): with only the `default` profile the result does not change. The
profile-aware preview, the pivot and the indices were implemented later (see the
following sections of this log).

## 2026-10-02 — Startup fix: `EGL_BAD_PARAMETER` (nixpkgs mismatch)

The app stopped opening with `Could not create default EGL display:
EGL_BAD_PARAMETER. Aborting...` after a system `nixos-rebuild`.

- **It was not the app**: the previous commit (the one that worked) was checked
  and it also aborted after the update. It was neither the profiles nor any recent
  change.
- **Cause**: the system moved its `nixpkgs` forward (`8ce4ef6` → `c59305b`, Mesa
  26.2.3 and WebKitGTK 2.54) while the app's `flake.lock` stayed on `7a0f122`
  (Mesa/`mesa-libgbm` 26.1.3). The devShell's WebProcess used the old `libgbm`
  with the new system's EGL driver → `EGL_BAD_PARAMETER`.
- **Fix**: `nix flake update nixpkgs` in this repo to match the system revision
  (`c59305b`). With WebKitGTK 2.54 the app starts without aborting
  (verified in default, `GDK_BACKEND=wayland` and `GDK_BACKEND=x11`).
- The original workaround that prefers X11 on Wayland is kept (because of the DPI
  bug), and `applyScale` is hardened in the frontend to tolerate an invalid
  `devicePixelRatio`.
- Rule for the future: when updating the system, also update the app flake's
  `nixpkgs` pin (see backlog).

## 2026-10-02 — Profiles Phase 2.1: `pivote` profile (matrix) and preview

First real profile: it turns the consolidated group (long format) into a
**matrix** (rows = variable, columns = sample).

- `ProfileBlock` gains `extra_header_rows: Vec<Vec<String>>` (multi-level
  header); `write_group_blocks` writes them above `columns`. The
  `default` profile leaves it empty (no changes).
- New `pivote` profile (Native) in `profiles.rs`:
  - `params` (all optional and overridable): `row_key`, `value`,
    `column_key`, `header_levels`, `row_header_label`, `on_duplicate`
    (`first|last|join|sum|average`), `column_order`.
  - `FieldSource`: `meta` / `column` / `filename_date` / `filename_part` /
    `const`; the columns and their header come from **metadata** or from the
    **file name**.
  - **Automatic detection** without configuring anything: row = column with
    "variable/parámetro/descripción"; value = "resultado/valor"; columns by
    `Código Muestra` (or `Archivo`); header = date from the file name + metadata.
- Profile-aware preview: `get_group` returns `blocks` (with
  `header_rows`); the frontend shows the read-only matrix (`MatrixTable`)
  when the profile is not `default`, and hides the column controls (which do not
  apply to the pivot).
- Read-only diagnostic tools: `examples/inspect.rs` (dump of real
  headers/metadata) and `examples/pivot_demo.rs`.
- Validated with the 3 laboratory PDFs (group of 148 rows): the matrix comes out
  with `FECHA`/`SITIO`/`ID MUESTRA`/`PARÁMETROS` and the variables (`DQO`, `DBO5`, …)
  as rows — same shape as `BC_WQI`.

Current scope: only `BC_WQI` (groundwater/laboratory). Reports for the other
programs are missing. Parameter/limit basis: **Decreto 1076 de 2015, págs.
241-242** (the highlighted part) for Phase 2.2.

## 2026-10-02 — Grouping by program (do not mix programs)

- `consolidate` grouped **only by header**, so the surface-water point
  (surface water) and the wells (groundwater) —whose headers differ only in the
  accent of `TÉCNICA`/`TECNICA`— were merged into one group of 148 rows.
  Incorrect: they are different programs.
- `ExtractionSettings.group_rules`: keyword rules that assign a
  **program** to each sample, applied to `Referencia Cliente` and to the file
  name (ignoring upper case and accents). By default:
  `pozo` → `agua_subterranea`; the surface-water keywords → `agua_superficial`.
- The group signature becomes **header + program** (`group_signature`), and
  each table's signature too (`table_signature`), so that the configuration
  (columns/profile) is per program and "Por archivo"/"Consolidado" still
  share a key.
- Verified with the 3 laboratory PDFs: **2 groups** (surface water 36 rows /
  wells 112 rows); the wells of the same program stay merged.

## 2026-10-02 — Cumulative projects (Phase 1: engine)

First phase of the [ADR 0001](./decisiones/0001-proyectos-acumulativos.md) decision.

- `models::Table` now derives `Deserialize` (before only `Serialize`), so that
  the extraction can be persisted in the project cache.
- `pivote` profile: new `params` keys
  - `column_sort`: list of `header_levels` labels (e.g. `["SITIO","FECHA"]`)
    with **natural** comparison (`P2` before `P11`).
  - `column_order`: explicit manual order by column id, wins over the
    automatic one.
- Tests: natural order by site and manual override.

## 2026-10-02 — Cumulative projects (Phase 2: backend)

- New `src-tauri/src/project.rs`: store in `<app_data>/projects/<id>/` with
  `project.json` (name, output, dates), `sources/` (copy of the PDFs) and
  `cache.json` (tables + settings fingerprint + hash per source).
- On adding a batch: copies the PDFs, re-extracts **only what is new or changed**
  and deduplicates by `Código Muestra` (the last one wins). Re-analysing is
  idempotent.
- Tauri commands: `list_projects`, `create_project`, `delete_project`,
  `open_project`, `add_sources`, `remove_source`. The open project is loaded
  as a `Job` (id `project-<id>`), so `get_group`/`get_table`/`set_visibility`
  do not change.
- `export_all` in a project writes to its output path, **regenerates** the
  workbook (`append_if_exists = false`) and marks the `.xlsx` as **read-only**.
- `apply_settings` in a project re-extracts from the copies (`raw` is not kept
  in memory for projects).
- Tests: accumulation with dedup by `Código Muestra` and cache reuse.

## 2026-10-02 — Cumulative projects (Phase 3: frontend)

- Project screen (`ProjectPicker`): list, create (name + `.xlsx` path) and
  delete.
- The main flow happens inside a project: the header shows the
  name and "Cambiar de proyecto". In step 1 the accumulated reports are listed
  (with a button to remove them from the project) and the button becomes
  **"Añadir lote"**.
- `lib/api.ts`: `listProjects`/`createProject`/`deleteProject`/`openProject`/
  `addSources`/`removeSource`; `exportAll` accepts a fixed path (the
  project's) and skips the dialog.
- Cancellation re-wired: `project::rebuild` checks the cancellation flag
  between sources.

## 2026-10-02 — Column order UI (matrix)

- In matrix mode, the configuration strip allows choosing up to two sort
  keys (`column_sort`, e.g. `SITIO` and then `FECHA`) and warns when a manual
  order is active.
- Dragging the column headers in the preview fixes the **manual order**
  (`column_order`); "Restablecer orden" goes back to the automatic one.
- Changing the automatic order discards the previous manual order.

## 2026-10-02 — Review: group by program and export with checkboxes

- **OS error 13 fix on re-export**: the project's `.xlsx` stays read-only;
  before regenerating it, write permission is restored and it is marked again
  when done.
- **Review**: the consolidated list is grouped by **program** (e.g.
  "Agua subterránea", "Agua superficial") with `GroupInfo.program`
  (`engine::program_of_signature`). The button shows up to 3 columns of the
  header and the full header in the tooltip.
- **Export**: the 3 options are replaced by **two checkboxes** ("Una hoja
  por informe" and "Hojas consolidadas"); a single file is generated with what
  is checked (always at least one).
- With both checked, **"Generar en archivos separados"** appears: it writes
  `<salida>_por_informe.xlsx` and `<salida>_consolidado.xlsx` instead of one file.
  The `export_all` command now respects the path the client asks for.

## 2026-10-02 — BC WQI report closer to the reference

- The report now chains **five blocks**: *Todos los parámetros* (without
  prefilter, at the top), *Parámetros con restricción*, *Parámetros con
  incumplimiento*, *Resumen de excedencias* and *Cálculo del índice*.
- The matrices add the **Excesos** and **Máximo** columns per parameter.
- **Highlighting**: the cells that exceed the limit are painted (red) both in
  Excel (`ProfileBlock.highlights`) and in the preview; so it is visible **which
  wells/samples** exceeded.
- **Dragging** of columns stays only in the matrix tables and reorders using
  the sample columns (not the Excesos/Máximo ones).
- The **«Límite»** column (the maximum allowed by law) is added in all
  the matrices, highlighted in **yellow** (`ProfileBlock.limit_columns`), as
  in the reference. The rest of the value columns that exceed the limit remain
  red.

## 2026-10-02 — BC WQI report and Excel adjustments

- **Open source PDF** in projects: new `open_source` command; since the
  file is the copy inside the project folder, the app resolves the path
  from the job sources (before it failed looking in the selected PDFs).
- The `bc_wqi` profile also supports **column order** (keys + dragging),
  just like the comparative table.
- The parameter matrix with restriction adds the **Excesos** and
  **Máximo** columns per parameter; the exceeded table adds **Excesos**.
- **More legible Excel**: the block sheets have top and left margins,
  headers in **bold with a light background** and the first column (labels) in
  bold.

## 2026-10-02 — `bc_wqi` profile (BC WQI index)

- New native `bc_wqi` profile ("Índice BC WQI"): it reuses the pivot for the
  base matrix and emits three blocks — matrix of **parameters with restriction**,
  table of **parameters that exceeded** and **index calculation**.
- Built-in limits from **Decreto 1076 (págs. 241-242)** (23 parameters, with
  a range for Boron and pH), overridable via `params.limits`.
- Formula reconstructed from the workbook and validated with real data:
  `F1 = ONA/OM × 100`, `F2 = m/M × 100`, `F3 = máx(1 − límite/valor_máximo)`,
  `IBCWQI = √(F1² + F2² + (F3/3)²)`, index `= IBCWQI/1.45` and classification
  EXCELENTE / BUENO / ACEPTABLE / EN EL LÍMITE / POBRE.
- In the UI the column order (keys/drag) stays only for `pivote`; the
  BC WQI report does not need it.
- Diagnostic example: `examples/bc_wqi_demo.rs`.

## 2026-10-02 — Cleanup and robustness of the project cache

- **Removing a report**: deletes its copy in `sources/` and rebuilds the cache,
  so its tables disappear from the project.
- **Deleting the project**: removes the whole folder (PDF copies + cache +
  metadata). The output `.xlsx` is not touched (it is where the user chose).
- The confirmation message now tells the truth: **the copies are deleted**.
- The cache stores a `version`; if the format changes (or the cache is old) it is
  re-extracted on its own.
- `load` also checks that the list of PDFs on disk **matches** the one in the
  cache: if you add or remove a file outside the app, it is regenerated.
- The project `id` is validated (no path separators or `..`).

## 2026-10-02 — Usability: size on the first view and duplicates

- The **Tamaño** selector also appears on the project screen, to
  enlarge the interface from the first step.
- On "Añadir lote", the reports that **are already in the project** (same file
  name) are marked with "Ya estaba agregado" and **are not analysed again**;
  the counter and the button use only the new files. If all of them are
  duplicates, a warning is shown and the button stays disabled.
- Clarification: when adding a batch the app **copies** the PDFs into the project
  (`<app_data>/projects/<id>/sources/`), it does not just store the path.

## 2026-10-02 — Fix: do not collapse reports without `Código Muestra`

The project sample dedup used the file name as identity when `Código Muestra`
was missing, so a report with several tables (e.g. `Monitoreo Biogas`) was
reduced to a single one. Now the dedup is per file/sample: it only collapses
files with the same `Código Muestra` (the last one wins) and always keeps those
without a code. The engine was not affected (biogas is extracted into 14 tables
→ 9 groups).

## 2026-10-03 — Bug review, limits, hand-written values and app settings

Branch `revision-octubre`.

**Projects**

- An unreadable PDF no longer blocks the project: it stays in the list with its
  reason and can be removed. Before, every opening failed.
- The cache stores the tables of all sources and deduplicates on read: removing
  the report that "won" no longer makes the sample disappear. `CACHE_VERSION` 3
  (projects are re-extracted once).
- The report list includes duplicates, PDFs without tables and unreadable ones.
- The cache fingerprint ignores view settings.
- The export writes to a temporary file and replaces the Excel at the end.
- Progress bar when adding a batch.
- What is unchecked (tables, consolidated groups, rows) is stored in
  `selection.json` and survives reopening the project and adding or removing
  reports.

**Review**

- What is unchecked is preserved when a view setting changes.
- The hidden rows of a group are identified by their position among all the
  entries: hiding another table no longer shifts them.
- Column keys identical in all views (`resultado#2` per occurrence,
  provenance with `@`). The stored column configuration was reset.
- Checkbox per table type for **numbers with decimal point**.

**BC WQI**

- Tolerant limit matching, alternative names and suggestions one
  letter apart that the user confirms (see `diseno.md` §6).
- `**pH` now counts (before it was not recognised because of the asterisks).
  Molybdenum does not come in the reports: it is measured by another laboratory
  and written by hand.
- Boron: it only fails above 4.0, like the reference workbook.
- Failure below the minimum: `1 − value/minimum` (before it gave a negative
  number).
- Values calculated with a decimal comma; limit and maximum unrounded.
- The preview shows the exceeded values in red and the limit column.

**Hand-written values** (`pivote` and `bc_wqi`)

- Double clicking a matrix cell corrects it; the correction is applied to
  the report tables, so it reaches all the sheets.
- "Llenar toda la fila" for a parameter without data; it applies to the samples
  present at that moment.
- They are stored in the project (`manual.json`). In Excel they are not
  distinguished.

**Application**

- Shared settings in `<app_data>/settings.json` instead of `localStorage`.
- The flow without a project was removed (`extract` command, `open_file`, etc.).
- More separation between tables in Excel.

**Discarded for now**: the annual report (it was built and withdrawn; see
backlog).

## 2026-10-04 — `ccme_wqi` profile and archived comparative table

- New **Índice CCME WQI** profile over the same matrix as BC WQI: table
  of parameters with restriction (tests that exceed, performed, maximum and
  average), table of **excursions** of the failing ones and index calculation
  with the standard formula. It shares limit matching, hand-written values and
  warnings with `bc_wqi` (`wqi_compute`).
- Its limits are those of BC WQI plus faecal coliforms (1000), total
  coliforms (5000), permanganate consumption (3000) and nitrate (0.2).
- Counts in scientific notation (`2,0E1`) are now read as a number.
- The excursions match those of the reference workbook for sample 100008;
  the final index does not, because the workbook departs from the formula (see
  `diseno.md`).
- **Comparative table** (`pivote`) becomes *archived*.

## 2026-10-05 — Molybdenum from another laboratory, flagged "less than" results and accents

With 53 new reports in `tests/fixtures/` (21 April wells, 15 March wells
from the second well set and 21 molybdenum reports from a second laboratory):

- **Molybdenum comes in on its own.** The report from the second laboratory titles
  the result column with the sample; when extracted it becomes `Resultado` and
  the sample moves to the metadata. The matrices (`bc_wqi`, `ccme_wqi`,
  `pivote`) are completed with the measurements of the same sample found in
  other table types (`supplement_values`), only in empty cells.
- Project deduplication compares sample **and table type**: before, the
  molybdenum report would have replaced the main one (same `Código
  Muestra`). `CACHE_VERSION` is bumped to re-extract.
- **"Less than" above the limit** (`<0,50` with limit 0.2): it still
  counts as non-compliance and now it is flagged in orange (app and Excel), with
  a footnote and a row in the calculation.
- **Accents in column detection**: `DESCRIPCIÓN` and `Parámetro` were not
  recognised as a parameter column; the reports from the second well set gave an
  empty index ("EXCELENTE" with 0 measurements).
- With the 21 April reports: BC WQI 34.12 (before 35.67 without molybdenum) and
  CCME WQI 45.12 (before 44.32); 12 of the 135 CCME failures are
  nitrates `<0,50`.

## 2026-10-05 — Second well set in the same matrix, like the reference workbook

The reference workbook (`BC_WQI`, `CCME WQI`, `SUBT_2026_1`) calculates a single
index with the landfill wells and the second well set together.

- The laboratory's two sets of column names are treated as the same
  table type (`canonical_header`): a single group, a single matrix.
- Parameters of the index matrices in **alphabetical order**.
- Columns of the second well set in **light green** (app and Excel) and, by
  default, after the others.
- With the 36 sample well reports: BC WQI 35.60 and CCME WQI 45.75.
  Molybdenum only comes for the 21 April samples.

## 2026-10-07 — Several sheets per table type

- The same consolidated group can produce **several outputs**, each in its
  own sheet, reusing the same extracted tables (for example, BC WQI and
  CCME WQI). The blocks of each index stay stacked in their sheet.
- Outputs can be enabled/disabled per table type. The preview
  allows switching between the selected sheets.
- The interface presents readable names and explanations, with large checkboxes,
  and keeps at least one sheet active.
- Old single-profile configurations are migrated automatically to
  one output. The output that is disabled keeps its parameters in case it is
  enabled again.
- The exported workbook adds an index entry for each generated sheet; the
  sheet names keep the profile within the Excel limit.
- Hiding the molybdenum consolidated sheet no longer removes its values from the
  indices; reports or rows hidden individually are still respected.

## 2026-10-08 — Inconclusive "less than" results out of the calculation

- A result reported as `<X` whose **detection limit exceeds the legal
  limit** (e.g. `<0,50` with limit 0.2) **no longer enters the index
  calculation**: it counts neither as a test performed (M) nor as non-compliance
  (m), nor as maximum, nor in the excursions. Before it counted as
  non-compliance.
- It is still flagged in **orange** in the app and in Excel, with the footnote.
- The index adds a block **«Resultados no concluyentes (no cuentan en el
  índice)»** with parameter, detection limit, legal limit, number of
  measurements and samples. It goes before the calculation (BC WQI and CCME WQI);
  the title and the footnote explain the criterion.
- An `<X` with `X` below the legal limit is conclusive: it complies and
  counts as a normal test.
- The app stops showing these limits as «sin dato» when the only thing there is
  are inconclusive results.

## 2026-10-08 — Scrolling the tables with the arrow keys

- In the review (step 2), the arrow keys scroll the preview table with smooth
  motion: ↑/↓ vertically, ←/→ horizontally.
- It moves the container under the cursor (so it also works with the
  matrices, where each block has its own horizontal scroll); if there is no
  cursor, the active table's.
- It is not triggered while typing in a field (renaming, correcting a cell,
  choosing the order).

## 2026-10-08 — ICOMO and ICOSUS profiles (surface waters)

- Two new profiles, **Índice ICOMO** and **Índice ICOSUS**, from the aquatic
  pollution indices of Ramírez & Viña (1998). They are **one value per
  sample** (not per period like BC/CCME WQI): they reuse the pivot's matrix and
  add the sub-indices and the classification as rows.
- ICOMO uses BOD5, total coliforms and dissolved oxygen; ICOSUS uses total
  suspended solids. The formulas were taken from the cells of the reference
  workbook (sheet `9.1.A_…_3`), not from Annex 4, which has some of them badly
  transcribed.
- Validated against the surface-water sample 100006: ICOMO 0.7697 (MALA) and
  ICOSUS 0.265 (BUENA).
- The indices and sub-indices are **clamped to 0–1** (the index scale); when
  the raw value falls outside the range, the cell says so with «(recortado)». So
  no negative "pollutions" appear, nor any greater than 1.
- The **IDEAM ICA** (the stream / runoff) is still pending, as it has no
  calculation example in the reference workbook.

## 2026-10-08 — ICA profile (IDEAM, surface waters)

- Third one-value-per-sample profile: **Índice ICA (IDEAM)**, for runoff
  waters. Five variables with weight 0.20: dissolved oxygen, total suspended
  solids, COD, electrical conductivity and pH.
- The formulas were taken from the **official IDEAM methodology sheet** (ICA
  v1.4), not from Annex 4, which had the 8–11 pH branch wrong and used −3.24
  instead of −3.26 for conductivity.
- **Cp** (saturation oxygen) is not defined by IDEAM; the constant **8 mg/L** is
  used, as in ICOMO, pending a better source.
- The sub-indices and the index are clamped to 0–1 with the «(recortado)» mark.
- No example in the reference workbook to validate against; it is tested with the
  field data from the stream (100015): ICA 0.5941 (REGULAR).
- **Field information**: in runoff reports, dissolved oxygen, conductivity and
  pH come in the "información de campo" text line, not as table rows. The
  extractor (`field_measurements`) reads them from that line and adds them as
  rows to the first results table if they are not already a variable. With that,
  the ICA computes at the three points of the stream (0.4059 · 0.4201 · 0.4174,
  MALO).
- **Program rule**: a keyword rule for the stream (`agua_escorrentia`), so that
  the stream ends up in its own group (different from the wells and from the
  surface-water points). The interface stops storing/sending `group_rules`, so
  the built-in rules apply without being frozen in old settings.
  (The keyword is generic now; see `crates/engine/assets/rules.default.json`.)

## 2026-10-08 — Bug fixes (engine and app review)

- **Inequalities against the limit**: a result with «>» was not evaluated
  correctly. `>0,2` with a maximum of 0.2 did not count as non-compliance (it was
  read as if it were equal to 0.2), and `<4,5`/`>9` with the pH range were not
  flagged as inconclusive. Now `read_measurement` resolves each case: `>X`
  against a maximum or `<X` against a minimum fail if the value reaches the bound,
  and they are "inconclusive" (counted separately, outside the index) when they do
  not allow knowing it. The opposite direction resolves as compliance (`<0,10`
  with maximum 0.2).
- **Field information**: the value must not drag the comma that separates the
  fields (`pH 8,16,`), which prevented reading it as a number. And the short name
  `pH` is no longer confused with a variable that starts the same way.
- **Result column named after the sample**: if the report does not title the
  column «Resultado» (it names it like the sample), the field measurements are
  added anyway: the last column is used, as the pivot does.
- **`CACHE_VERSION` to 5**: the stored tables already include the field
  measurements, so existing projects are regenerated once.
- **Corpus and project tests** reoriented to the new the private corpus structure
  (subfolders per water type); they run again (15 + 11).

## 2026-10-10 — Matrices: row renames and composed sheet

To bring the output closer to the reference workbook (e.g. the surface-water
sheet `9.1.A_…_3`), which stacks the matrix and its indices in a single sheet and
uses curated parameter names:

- **`params.row_renames`** (matrix profile): renames the **rows** (the
  parameters), `{"ALUMINIO TOTAL": "Aluminio"}`. The key is compared without
  accents or upper case. It is applied **at the end** of building the blocks, so
  that the index profiles (ICOMO/ICOSUS/ICA) keep matching their variables by the
  original name. Different from `TableConfig.renames`, which renames columns of
  the report.
- **Alphabetical order** of the rows (by the renamed label), like the reference
  workbook. It started as the `sort_rows` parameter; it was withdrawn and now it
  is always on (see below).
- **`TableConfig.compose`**: stacks **all** the enabled outputs of a table
  type in **a single sheet** (matrix + ICOMO + ICOSUS…), separated by blank
  rows, instead of one sheet per output. The preview shows the same.
- In the interface: **«Una sola hoja (matriz + índices)»** checkbox and **double click
  on a parameter name** to rename it; the renames are stored in
  all the outputs of the group, so that the composed sheet stays consistent.
- Verified with surface-water sample 100006: a single sheet with the matrix sorted
  and renamed (Alcalinidad Total, Aluminio…), plus the ICOMO (0.7697 MALA)
  and ICOSUS (0.265 BUENA) blocks. New tests: `pivot_renames_rows_and_sorts_them`
  and `compose_stacks_outputs_in_one_sheet` (corpus, 17 in total).
- **`pivote` profile reactivated** (it was archived): since it could not be checked
  in «Hojas incluidas», the full parameter matrix was never generated for
  surface waters. Now it appears as «Tabla comparativa» and can be checked
  together with the indices to build the reference workbook's sheet.
- **Self-contained indices + deduplication**: the `icomo`/`icosus`/`ica` profiles
  now carry the **full matrix** up front, like `bc_wqi`/`ccme_wqi`, so that
  checking an index is enough (before, the pivot had to be put together by hand).
  The matrix block carries `dedup_key = "matriz"`; when composing several outputs
  into one sheet it is written **only once**, so checking ICOMO + ICOSUS gives
  matrix + ICOMO + ICOSUS without repeating it (verified: `TURBIDEZ` appears
  once). This avoids creating a profile for every possible combination as the
  indices grow. New test: `index_profile_includes_the_matrix`.

## 2026-10-10 — Standard selector (quality criteria by use)

- New **standards** registry in the engine (`list_norms`): **agricultural/irrigation**
  (Decreto 1076, art. 2.2.3.3.9.5, pág. 241) and **livestock** (art. 2.2.3.3.9.6,
  pág. 242). The agricultural one is the one that was in the code (`default_limits`)
  and the one used by the reference workbook; the livestock one is added with its
  values.
- `BcWqiParams.norm` chooses the standard; `effective_limits` uses it as a base and
  CCME WQI adds its four parameters on top.
- The manual overrides become **per standard** (`limits: {norma: [...]}`): a
  change only affects that standard in that table; changing standard does not mix
  them. The old shape (a flat list) is accepted as overrides for the agricultural
  one.
- Interface: a **Norma** panel in the index outputs, with the selector and an
  editable table (min/max per parameter); clearing both bounds brings back the
  decree value. Everything is recalculated when the standard or a value changes.
- Tests: `norms_change_the_limits_used`, `norm_overrides_only_apply_to_their_norm`,
  `legacy_flat_limits_apply_to_the_agricola_norm` (45 in the engine).

## 2026-10-10 — Shared limits and «Límite» column in the pivot

- The standard and limit configuration (`norm`, `limits`, `aliases`, `rejected`)
  is extracted into **`LimitParams`**, shared by the pivot and the WQI indices. The
  machinery (`active_norm`, `effective_limits`, `match_limit`) now takes
  `LimitParams`, and the matching/counting is factored into `limit_statuses` and
  `apply_limit_column`.
- `BcWqiParams`/`BcWqiSummary` are renamed to **`WqiParams`/`WqiSummary`** (BC and
  CCME use them the same way) and the preview exposes **`limits`** (generic) and
  **`wqi`** instead of `bc_wqi`.
- The **pivote** profile can show the **«Límite»** column of Decreto 1076
  (`params.show_limits`) with the highlighting of the values that do not comply,
  and its own standard selector (same list as the indices).
- Fix: when cloning the base matrix, the tables derived from BC/CCME
  (restriction, non-compliance, excursions) inherited `dedup_key = "matriz"`;
  when composing BC + CCME the deduplication dropped the intermediate ones of the
  second. Only the matrix block carries the mark.
- Interface: the **Revisar** step becomes a **sliding panel** of options
  (Hojas / Vista / Formato) with the global settings collapsible.
- Tests: `pivot_can_show_the_legal_limit_column`,
  `limit_summary_is_shared_by_pivot_and_wqi`,
  `composed_wqi_keeps_the_intermediate_tables`, `limits_are_listed_alphabetically`
  (47 in the engine + 21 in the corpus).

## 2026-10-10 — Alphabetical variables in the matrices

- The **`pivote`** profile (and therefore all the indices, which reuse its
  matrix) sorts the variables alphabetically, like the reference workbook. The
  `sort_rows` parameter is withdrawn: it is now always on (by the renamed label
  if there is one).
- The index block (sub-indices and classification) is kept in its **logical
  order**, like the reference workbook.
- Tests: `index_profiles_sort_the_variables_alphabetically`,
  `pivot_renames_rows_and_sorts_them` (22 in the corpus).

## 2026-10-10 — The index value in gold (like the reference workbook)

- New `ProfileBlock.accent_rows` field: rows painted with an accent
  colour. The `icomo`, `icosus` and `ica` profiles mark the **index value** row
  (`Indice ICOMO`/`Indice ICOSUS`/`Indice ICA`); in Excel it comes out in
  gold `FFFF66`, like the reference, and in the preview in yellow.
- Tests: `index_profiles_accent_the_index_row` (23 in the corpus).

## 2026-10-10 — Cleanup: the profile DSL is withdrawn

- The declarative DSL that was never used is removed (`Step`, `eval_steps`,
  `ProfileImpl::Steps`, the `Working` table): all the profiles in the registry are
  native functions. `ProfileDef.imp` becomes a `NativeFn` directly.
- No behaviour change; one test less (46 in the engine).

## 2026-10-10 — Splitting `profiles.rs` into modules

- The 4,100-line file becomes `profiles/` with five modules by
  responsibility: `mod` (shared types, registry, `build_profile`),
  `pivot`, `limits`, `wqi` and `indices`. No behaviour change: the public
  API is kept through re-exports.
- Tests: 46 (engine) + 23 (corpus) + 11 (project).

## 2026-10-10 — Splitting `App.tsx`

- The pure helpers (`asObject`, `programLabel`, `enabledOutputs`,
  `preferredOutputId`, `modeFromFlags`, `withSuffix`) move to
  `frontend/src/lib/appUtils.ts`.
- The Revisar sliding options panel moves to
  `components/ReviewOptions.tsx`; `OutputChoices` and `ViewButton` to their own
  files. `App.tsx` goes from 2,307 to 1,953 lines.
- No behaviour change. Pending (separate pass): extracting the **hooks**
  from `App.tsx` (`useReview`, `useProject`, `useExtraction`), which is where
  most of the state lives.

## 2026-10-10 — Classified release notes

- `scripts/release-notes` generates a release body from the
  commits of a range, in conventional-commits notation: a **summary** of
  counts per type and the **classified list** (Features, Fixes,
  Refactoring, Documentation, Chores…).
- `scripts/publish-release` uses those notes for the release `body`, with the
  range from the previous release's commit (queried through the API).
- The build workflow moves to `fetch-depth: 0` to be able to walk the history.

## 2026-10-10 — Fixes: persistent composition, editable indices and more

- **`compose` is persisted.** When normalising the stored configuration the
  `compose` field was omitted, so the «Una sola hoja (matriz + índices)» option
  came back off when reopening the app. Now it is kept.
- **The ICOMO/ICOSUS/ICA indices accept hand-written values.** The interface
  already allowed editing their cells, but `is_matrix_profile` (which decides
  to which profiles the hand-written values are injected and read) only included
  pivot, BC and CCME. Now it includes the three indices, which reuse the same
  pivot matrix. Tests: `manual_reaches_the_index_profiles_too` (project),
  `index_profiles_take_manual_values` (engine).
- **`merge_by_signature` respects the program.** When recomposing a table split
  across pages only the header was compared, so two tables with the same
  header but from different programs (another `Referencia Cliente`) were merged.
  Now it uses `group_signature` (header + program), like `consolidate`.
- **The standard editor no longer loses the comma.** The min/max fields applied
  each keystroke against the backend, which rewrote the value while it was being
  typed. Now they keep what is typed in local state and apply it on leaving the
  field (or with Enter).
- Tests: 47 (engine) + 23 (corpus) + 12 (project).

## 2026-10-11 — Leachate: program, discharge/reuse standards and pivot with two limits

The client provided a treated-leachate report (output of the osmosis plant,
`2026-04-16 Salida Planta de Osmosis 100011.pdf`) and its restrictions table
(`RESTRICCIONES LIXIVIADOS.xlsx`). The regulations were reviewed:

- **Res. 631 de 2015, art. 14** («Tratamiento y disposición de residuos») is the
  one that applies to the leachate discharge of a sanitary landfill. The client's
  file used it correctly, except for cyanide (it had 0.5; the standard requires
  1.00).
- **Res. 631 de 2015, art. 15** («Otros» category) is the table that the file
  had wrongly labelled as «reúso en riego».
- **Agricultural reuse** is defined by **Res. 1256 de 2021, art. 5**: the
  agricultural standard of Decreto 1076 art. 2.2.3.3.9.5 **plus** twelve
  additional criteria (conductivity, sodium, chlorides, sulphates, fluorides,
  mercury, TPH, free cyanide, antimony, phenols, nitrates and residual chlorine).

Changes:

- **`agua_lixiviado` program**: the `osmosis` rule assigns it to the output of the
  osmosis plant. Label «Lixiviado (osmosis inversa)» in the interface.
- **Three new standards** in `list_norms`/`norm_limits`: `vertimiento_art14`,
  `vertimiento_art15` and `reuso_riego` (the last one = `default_limits` + the
  Res. 1256 criteria, with mercury at the strictest). Names and legal sources
  visible in the selector.
- **Pivot with several «Límite» columns**: `PivotParams.limit_norms` (list of
  standards); each one adds a column after the label. The highlight is set if
  the cell fails **any** of the standards. The «Vista» interface replaces the
  single switch with a list of checkboxes (one column per standard). `show_limits`
  is kept for old configurations.
- Samples moved to the private corpus and the restrictions table to
  the private corpus.
- **Options panel**: collapsible sections with the header always visible and a
  summary of the state (`PanelSection`). The standards go in their own section: the
  list enables the pivot's «Límite» columns (or the index standard) and the
  editor adjusts **only those**, without a separate selector (`limit_summary`
  returns the limits of all the active ones, labelled with their standard). So the
  panel does not jump when changing profile or data, and it withstands growth.
- **Left list** (Por archivo / Consolidado): the files collapse
  (closed by default; the selected one opens, and those that match the
  search), with a fixed header, search by file/table/group, «Expandir / Contraer
  todo» buttons and more compact rows. Virtualisation is noted in the backlog
  (it loses Ctrl+F).
- **`agua_colector` program**: the landfill collectors (`Referencia Cliente`
  «Colector …») have the same format as the stream but are catalogued separately;
  the `colector` rule separates them from `agua_escorrentia`. Label «Colector».
  Samples in the private corpus.

Tests: 50 (engine) + 25 (corpus) + 12 (project). The corpus includes
`osmosis_sample_is_classified_as_lixiviado` (program + the two columns) and a
test that collectors and the stream are separate programs (later rewritten with
generic names).

Still to confirm with the client: the «reúso» column of the file is in fact the
art. 15 table, and its «vertimiento» column omits barium, aluminium, tin, silver
and selenium from art. 14 (they were added in the standard).

## 2026-10-18 — Biogas: program, matrix per stack and GHG emissions calculation

The client provided the biogas monitoring reports from ALS
(`Monitoreo Biogas Junio 2026.pdf`, 64 stacks; `BIOGÁS_…_TRIM II.pdf`, 9 stacks
from the security cells) and its spreadsheet
(`EJEMPLO CACULO GEI.xlsx`: TABLE 4.4 of measurements + TABLE 2.5 of emissions).
Biogas reports have the table the **other way round** than water reports: the
monitoring points in the rows and the parameters in the columns, in mg/m³ and in
%.

Emissions calculation (client's instructions, replicated from their sheet):

```text
CARGA CO2 (Kg/h)    = CO2 (mg/m3) × Caudal (m3/h) / 1e6
CO2 (Kg/d)          = CARGA CO2 × 24
CO2 (Ton/año)       = CO2 (Kg/d) × 365 / 1000
(lo mismo para CH4)
GEI (Ton CO2eq/año) = CO2 (Ton/año) + 28 × CH4 (Ton/año)
```

The **28** is the global warming potential of methane relative to CO2.

Changes:

- **`biogas` program**: the `biogas` rule assigns it to the biogas reports
  (the file name is enough; with accents and upper case too). Label
  «Biogás» in the interface.
- **`biogas` profile** (`profiles/biogas.rs`): it writes in **a single sheet** the
  measurement matrix (one row per stack) and, when the report carries the
  concentrations in mass, the GHG emissions block with one row per monitoring
  point plus a **TOTAL** row (highlighted). The percentage table carries no
  mass, so in that sheet only the matrix is written.
- **Tolerant header matching**: the PDF separates the subscript
  (`CH mg/m3 4`, `H S % 2`); `parameter_key` joins symbol and subscript
  (`ch4`, `h2s`) ignoring the unit, in order to find CH4, CO2 and flow rate.
- The calculation is done **only** if the header is in mass (`mg/m³`); the %
  table is left as a matrix. Rows without a monitoring point (the
  unit row of a report) do not enter.

Tests: 53 (engine) + 26 (corpus) + 12 (project). The corpus includes
`biogas_profile_writes_the_matrix_and_the_gei_calculation` (profile over the real
report: 64 stacks + TOTAL, and the composed sheet) and
`biogas_reports_are_their_own_program`.

Notes: the 9-stack report (second well set) carries its table in mg/m³ classified
as non-result by the extraction (header with merged cells), so
for now the calculation is only seen in the big report. The % table stays in its
own sheet (same header, different type); to have everything together the two
groups would have to be joined.

## 2026-10-18 — Extraction: unit row and biogas recognition

Table 5 (mg/m³) of the 9-stack biogas report (second well set) came out as a
**non-result** table with misaligned columns: it has a three-line header with
merged cells, and the unit row (`mg/m3`, `(m/s)`, `%`) stayed as a data row,
which prevented collapsing the merged columns (the datum fell in one column and
the header in the next one).

- `is_result_table` recognises `mg/m` in addition to `mg/m3`: the PDF splits the
  unit (`O mg/m 2 3`), so the table is no longer confused with a non-result one.
- `is_units_row`: drops the unit row that follows a multi-line header.
  With that `collapse_merged_columns` collapses and the header stays
  aligned with the data (no phantom columns).

Tests: 54 (engine) + 27 (corpus) + 12 (project). The corpus includes a test that
the second well set's biogas mass table is a result and aligns, and the engine,
`units_row_is_not_data`.

## 2026-10-18 — Biogas: sample audit and units by shape

Review of the two real biogas reports before closing the profile.

- **Complete data**: the 64 and the 9 stacks carry CH4, CO2 and flow rate without
  gaps or bounds (`<`/`>`), so the GHG calculation does not run into empty cells.
  Decision: a missing cell still counts as 0 (it is neither flagged nor
  dropped); the case has not been seen.
- **Unit rows**: the 9-stack one carries a separate unit row
  (`mg/m3`, `(m/s)`, `%`) that `is_units_row` drops correctly; the 64-stack one
  carries them inside the header itself (`CH mg/m3 4`). None falls through as
  data and no real row is lost: there are no uncovered atypical headers in the
  samples.
- **Units by shape, not by list** (`profiles/biogas.rs`): `parameter_key` and
  `is_mass_table` recognised only a closed list of units. Now they recognise
  the shape (`mg/Nm3`, `mg/m³` —with the superscript—, `mg/m 3`, `mg/l`, `m3/h`,
  `m/s`, `%`), so a report in normal cubic metre no longer leaves the GHG
  calculation blank silently.

Test: `biogas_mass_units_in_normal_cubic_metres_still_measure` (engine). Total:
55 (engine) + 27 (corpus) + 12 (project).

Note on the client's sheet: `EJEMPLO CACULO GEI.xlsx` carries **two** calculation
blocks. The formula one (`L:S`) uses the factor **28** and the measured flow rate
of its TABLE 4.4; the fixed-values one (`AA:AH`, the published TABLE 2.5) uses
**25** (AR4) and data from another campaign. The correct one is the **28** one,
which is what the profile implements.

## 2026-10-18 — Automatic profile activation by program

Before, every table type started with the default sheet and the indices had to be
checked by hand in «Hojas incluidas» (e.g. «Biogás»). Now the engine declares,
per profile, the programs in which it activates by itself (`ProfileInfo.programs`),
and the interface checks those profiles when it sees a new group.

Map (derived from the reference workbook `CONSOLIDADO … 2026.xlsx`, one sheet per
section of the report):

| Program | Profiles that activate by themselves |
|---|---|
| `agua_subterranea` | `bc_wqi`, `ccme_wqi` |
| `agua_superficial` | `icomo`, `icosus` |
| `agua_escorrentia` | `icomo`, `icosus`, `ica` |
| `agua_lixiviado` | `pivote` |
| `agua_colector` | `pivote` |
| `biogas` | `biogas` |

The indices are self-contained (they carry the matrix), so the `pivote` is not
checked separately. If the program has no profiles of its own, the group stays on
`default`. Assumptions pending confirmation: the wells do not carry ICOMO/ICOSUS
and the collector only the matrix (no indices).

Changes: `ProfileInfo` gains `programs` (with `#[serde(default)]`), `info()`
receives it; in the frontend, `profilesForProgram` (`appUtils.ts`) and a
`useEffect` in `App.tsx` seed the group's configuration when it appears and had
none stored.

## 2026-10-25 — Names of the water programs

- `agua_colector` was displayed as **«Agua de escorrentía»** (previously «Colector»).
- `agua_escorrentia` used the stream's name as its label (previously «Agua de
  escorrentía»).

The internal identifiers **do not change**: they are part of the group signature
(header + program), so renaming them would invalidate the already stored
configurations and visibility state. Only the label of `PROGRAM_LABELS`
(`frontend/src/lib/appUtils.ts`) changes.

## 2026-10-28 — Order of the samples along the stream

The pivot columns are ordered by distance and, at the same distance, upstream
before downstream: `100m Aguas Arriba`, `100m Aguas Abajo`, `500m Aguas Arriba`,
`500m Aguas Abajo`. Before, the order was the natural one of the file names,
which left every "Aguas Abajo" report before its "Aguas Arriba" counterpart.

Samples whose label names no direction keep the natural file order (`Pozo 2`
before `Pozo 11`), and the tinted ("Reference") samples stay last. The key is read
from `Referencia Cliente` and the file name (`sample_point_key`), so it needs no
configuration; an explicit `column_sort` still wins.

## 2026-10-28 — The saved settings no longer keep the program rules

The shared settings file stored `group_rules`, and the app merged them over the
current ones on every start. A machine that changed its `rules.json` kept the old
classification (e.g. the stream reports stayed "Sin clasificar") until the file
was deleted. The rules are now ignored on load and left out when saving: they
always come from `rules.json` (or the bundled defaults), while the labels were
already read on each start.

## 2026-10-28 — The «Límite» header is merged in the Excel

With a multi-level header the limit column left empty cells above its title. The
header cells of that column are now merged into a single one, with the title
centered vertically and horizontally (Excel's "merge and center"). The column
keeps its yellow format.

## 2026-10-28 — Leachate efficiency profile

New `lixiviado` profile: it takes the matrix of the leachate group, finds the
influent and the effluent by their labels (`crudo|entrada|afluente` and
`tratado|salida|efluente|osmosis|permeado`) and emits `Parámetro | Lixiviado
crudo | Lixiviado tratado | % remoción`, with `(1 − tratado/crudo) × 100`. With
only one of the two samples the missing side and the percentage stay empty; if
neither is recognised it shows the matrix.

First table of the leachate-treatment guide; the reuse and discharge tables come
next.

## 2026-10-28 — Effluent compliance in the leachate profile

With standards marked in «Normas», the `lixiviado` profile adds a second block:
parameter, treated value, evaluation criterion, state (`CUMPLE` / `NO CUMPLE`)
and observation. It uses the same limits as the pivot; with several standards it
takes the strictest one (lowest maximum, highest minimum). Without a treated
sample, or without standards, only the efficiency block is written.

## 2026-10-28 — Analysis-and-report list and RAS

With a discharge standard selected, the `lixiviado` profile adds the list of
parameters that Res. 631 de 2015 only requires to analyse and report. With the
reuse standard it adds a RAS row (`Na / √((Ca + Mg) / 2)`, in meq/L, criterion
below 20 per CRA 103 de 2008) with its own `CUMPLE` / `NO CUMPLE`. The sodium
usually comes in µg/L while calcium and magnesium come in mg/L, so the row
normalises the units from the report's `UNIDADES` column (mg/L, µg/L or meq/L)
before converting to meq/L; the reference values of the model workbook (42,98
for the treated sample) are checked in the tests. The «Normas»
panel now also lists the limits for the leachate profile, so they can be
adjusted there.

## 2026-10-28 — Limits are compared in the unit of the report

The reports write each parameter in its own unit (`mg/L`, `µg/L`, `µS/cm`, …)
while the limits are in mg/L, but the comparisons used the raw numbers. The
pivot's «Límite» columns, the WQI indices and the leachate compliance now read
the `UNIDADES` column and convert the value (`µg/L` → ×0,001, `ng/L` → ×0,000001,
`g/L` → ×1000) before comparing. The matrix still shows the value as reported.

## 2026-10-28 — Drop the «other activities» standard

`vertimiento_art15` is not used here: the landfill is activity «9.2 Tratamiento
y disposición de residuos», inside art. 14. Keeping it only made the list
confusing. The discharge standard is now art. 14 alone (4 standards in total).

## 2026-10-28 — One column per criterion in the leachate compliance table

`vertimiento_art14`: the cyanide limit is 0,50 (checked in the resolution's
table; the 1,00 was wrong). New `reuso_1256` standard with the twelve criteria
of Res. 1256 art. 5, separate from `reuso_riego` (1076 + 1256 together). The
leachate compliance block now writes one column per selected standard, adds the
`RAS` column when a reuse standard is chosen and a «Más restrictivo» column when
there is more than one criterion, and lists only the parameters that some
criterion restricts.

## 2026-10-28 — The combined reuse standard is hidden

`reuso_riego` (1076 + 1256 together) is no longer offered: with the two
components as separate standards it only duplicated the list. It is kept as an
archived entry so configurations that still select it keep their limits and the
interface only shows it when it is in use.

## 2026-10-28 — The leachate profile writes its own tables

The `lixiviado` profile no longer depends on the standards selected in «Normas»:
it writes the efficiency table, the reuse table (a: Decreto 1076, b: RAS, c:
Res. 1256, with the most restrictive value), the discharge table (Res. 631 art.
14) and the analysis-and-report list. The `reuse`, `discharge` and `analysis`
parameters (all on by default) can drop each one. The profile activates by
itself for `agua_lixiviado` and the «Normas» panel is no longer shown for it.

## 2026-10-28 — Colours in the leachate tables

The value and the verdict are painted when the effluent does not comply, in both
the reuse and the discharge tables. In the efficiency table, a negative removal
(the treatment increased the parameter) is painted too.

The criteria columns (1076, 1256, RAS and the most restrictive value, or the
single discharge criterion) keep the yellow of the pivot's «Límite» column, so
the reader tells the standard from the measured value at a glance.

## 2026-10-29 — The agricultural standard follows the decree

`default_limits` (used by «Uso agrícola (riego)», by `reuso_riego` and by the
BC/CCME indices) now matches Decreto 1076 art. 2.2.3.3.9.5: lead 5,0 (it was
0,1, taken from a discharge table) and no mercury, nitrates/nitrites or total
dissolved solids, which the agricultural table does not list. The coliform
criteria (5.000 / 1.000 NMP) are still not modelled. This changes the BC/CCME
indices of the wells; the client has yet to confirm the lead value.

## 2026-10-29 — Names in the consolidated list

The groups of the consolidated list no longer show their raw header. They are
named after their outputs («Matriz de resultados», «Matriz e índices», «Índice
ICOMO», «Biogás», «Eficiencia de lixiviado», …) and the reports of the
subcontracted series (`R 200001 …`) are called «Contratado». The header stays in
the tooltip and the search matches the new name too.

The same names are used for the sheets of the consolidated Excel file: the tab
of a group is «Contratado» (subcontracted series), «Matriz de resultados»,
«Matriz e índices», «Índice ICOMO»…, and with several outputs each sheet takes
its profile's name instead of the header columns.

## 2026-11-03 — The discharge tables are off by default

The client confirmed that Res. 631 does not apply to this site (the leachate is
reused, not discharged) and that lead is 5,0 under Decreto 1076. The leachate
profile now writes only the efficiency and reuse tables by default; the
discharge table (631 art. 14) and the analysis-and-report list stay available
from a «Lixiviado» section in the options panel.

## 2026-11-03 — The raw leachate joins the treated one

The leachate corpus now has the raw sample (`Lixiviado Crudo`) next to the
osmosis outlet. The bundled rules only classified `lixiviado`, so a report
labelled `Salida Planta de Osmosis` stayed unclassified and could not share a
group with the raw one; `osmosis` now maps to `agua_lixiviado` too. The client
rules get the mirrored rule (`lixiviado`), and the program label drops the
«(osmosis inversa)» suffix because the group holds both ends of the treatment.
With both reports in the same group, the efficiency table fills its two columns
and computes the removal.


## 2026-11-04 — Material particulado and the air ICA

The client delivered the first air-quality report (PM10/PM2.5, March 2026).
It has no `Referencia Cliente` and its file name says nothing about air, so the
classification now also reads the table header and the caption above the table
(`_tabla`, e.g. «Tabla 11. Resultados diarios – PM10»). The captions tell the
four tables apart even when they share the `Fecha / Estación 1…` header.

The four tables are joined into one `material_particulado` table (date, PM10 by
station, PM2.5 by station); the report's own ICA tables are not copied because
the profile recalculates the index from the concentrations with the Res. 2254
cut points. The profile writes, on one sheet, the PM10 and PM2.5 daily matrices,
the two ICA matrices and a summary of maximum, average, norm compliance and
category. The automatic profiles are also registered in the backend job (and
`get_group` uses them as a fallback), so the preview and the Excel export do not
stay on the previous configuration when the interface has already selected the
profile.


## 2026-11-04 — Missing reports when a project is opened

The project screen now shows the programs that have no reports yet. The list is
fixed per report type (`expected_programs` in `rules.json`; all quarterly
projects share it for now), and the warning uses the site labels. It disappears
as the missing PDFs are added. The warning can be hidden for the session; a
small «Faltan N» chip stays in the header, and the list returns when the project
is reopened. A future annual project type can carry its own list without
changing this one.


## 2026-11-04 — Removing PDFs with confirmation and in bulk

The project's report list now has a checkbox per file, «Seleccionar todos» and a
single «Quitar seleccionados» action. Removing one or several reports asks for
confirmation first; the PDF copies are deleted in one backend pass and the
project is re-read once.

The list is grouped by program (with a count and a checkbox per group) and can
be filtered by file name. The groups collapse, so a project with dozens of PDFs
no longer turns step 1 into an endless page; there is also a bounded scroll area
for an expanded group.

A source note such as «No se encontraron tablas» has its own dismiss button, and
the top error banner can be closed too. The source note returns when the project
is reopened; the file itself stays in the project.


## 2026-11-05 — Stability annexes

The project can now ingest the stability `.xlsx` annexes as well as the PDFs.
`calamine` reads the topographic-mesh and piezometer sheets and flattens them
into one `estabilidad` table, so the same project/list/export machinery applies.
The profile calculates the first and last reading against the baseline, the
maximum weekly difference for each month (tables 3A–3C) and the piezometer
readings (table 4). Points are compared by their row in the mesh grid, not by
their name, because the names change with the `B`/`'` convention. Tables 5–7
remain pending: the previous-quarter readings and the inclinometers are not in
the workbook. A difference above 20 mm marks the point red.

## 2026-11-07 — Group names, defaults and index

Groups are named by their content instead of by the profile alone: the table
caption (without «Tabla N.»), the program label for plain lists, and for the
subcontracted `R …` series «ID Muestras» or the parameter («Molibdeno»,
«Mercurio · Colector uno»). Excel sheets start with a short category
(`Subt - …`, `Bio - …`). The comparison table is no longer activated by
itself and the indices are not preselected for the subcontracted or non-result
tables. The index sheet has a styled header, links to each sheet and no
«Archivos» column. Step 1 of the project shows the new files and the ones
already in the project in two columns.

## 2026-11-10 — Review fixes

A code review found and fixed: sheet names that collided only in case, or
ended in an apostrophe, made the whole export fail; provenance columns were
turned into numbers when the columns were reordered; the "merge tables with
the same headers" option (removed, tables always merge) lost the program and
the per-type configuration; subcontracted `R …` reports of different
parameters shared one sheet (now one group per parameter, sharing the
type's configuration). Stability: campaigns follow the sheet order even when
a point skips one, text dates are read day-first, a missing coordinate only
empties its component, and the mesh sheet is streamed (1.3 GB → 14 MB).
Project: files with the same name in one batch, cancelled batches, an
unreadable file, re-checking a hidden group or table, and stale exports after
switching projects. Engine: one-day air tables, placeholder rows taken as
units, and inclusive `≤`/`≥` bounds.

## 2026-11-10 — Extraction and preview cost

Opening a project extracts its reports with at most two workers (never more
than half the cores, one on a two-core machine), so the first open of a big
project takes about half as long on the same machine; the cache is still
assembled in file order, so it is byte-for-byte the same as before. Cancelling
no longer throws the work away: the files that finished are saved in a partial
cache (`"partial": true`, never served as a complete project) that the next
open reuses. A cancelled batch still leaves the project as it was: its files
go back to the pending list, and adding them again reuses what was extracted. The preview of a table no longer clones the other groups of the
project unless the output is a matrix profile, which is the only one that reads
them.

Confirmations (removing reports, deleting a project) used `window.confirm`,
which the dialog plugin replaces with an asynchronous call to a command that
does not exist in this version: the promise always counted as "yes", so the
deletion ran without asking. They now use the app's own dialog
(`ConfirmDialog.tsx`), with "Cancelar" focused by default. Large tables
(150 rows or more) render only the visible rows, with column widths pinned to
a full render.

## 2026-12-02 — Management plan cards from Word

`.docx` documents are accepted. `pma.rs` reads the tables headed «MANEJO DEL
COMPONENTE … PMA-n», one row per action, including the measures written as a
reference to another card. The `pma` profile stacks them with one action per
row, and `pma_sheet.rs` merges the card and measure cells and writes the colours.
PDF input is pending: a PDF exported from Word is needed to build it against.
The group is recognised by its header, so site `rules.json` files need no rule.

## 2026-12-10 — Stability tables 5, 6 and 7

The stability profile now calculates the tables that were pending. The KLION
inclinometer exports (`ICP 02 ENE 2026.xlsx` …) are read by content, not by
sheet name: any sheet whose first rows say `KLION` or `Inclinometer survey of`
gives the point (`Nombre:`), the survey date (`Fecha/hora:`, written
`dd/mm/yyyy`) and the `Resultados` block (depth and the absolute north, east and
resultant movements). A recognised KLION sheet without the point, the date or
the results block fails with a source error that names the missing field,
instead of an empty table. Those rows join the same flattened `estabilidad`
table as the mesh and the piezometers, with four new columns at the end
(`Profundidad (m)`, `Mov. Norte (mm)`, `Mov. Este (mm)`, `Mov. Resultante
(mm)`), so the inclinometer files merge into the existing group.
`CACHE_VERSION` goes to 9 so cached projects re-extract, and the saved
selection of an existing project is migrated from the 11-column signature to
the 15-column one when it is read, so hidden tables and rows keep applying.

The piezometer dates are sorted chronologically; table 4 keeps the quarter of
the latest reading and table 5 only the calendar quarter right before it, with
the year rollover. If that quarter has no readings, 5 and 6 stay as a pending
note. Table 6 compares each piezometer's own last reading of both quarters, so a
point read only in the first month of a quarter is not shown as missing; names
are compared as token lists (`PZ-6 S1` = `PZ-6-S1`, but `PZ-13` ≠ `PZ1-3`) and
the spelling of the first annex of the group is the one shown, one row per
point, difference with sign. A point without a reading in one of the two
quarters shows `Sin lectura` in that column and in the difference. Dates
written as text (`dd/mm/yyyy` or ISO) are normalised; a date that cannot be
parsed is left out of tables 4–6 and the notes say how many there are and which
values. Table 7 is a plain listing: one block per inclinometer, one row per
depth and three columns (north, east, resultant) per survey date, in
chronological order, with the date in a single header row over each group of
three columns. The pending notes only stay when the preceding quarter or the
inclinometers are missing, and the 20 mm criterion for the mesh is unchanged.

This entry also covers the fix of `3b84428`, which had no log line: a mesh point
without a reading in a campaign is no longer dropped from tables 1, 2 and
3A–3C. It appears with `Sin lectura` in the compared values and, in tables 1
and 2, the campaign that has no reading; the notes say so instead of warning
that such points disappear. No alert is painted for those rows.

## 2026-12-12 — Second program: the annual report app and the ANLA tables

The repository now holds a **second program** next to the consolidator:
`annual-app/` (package `consucaribe-annual-app`, window «Consucaribe Informe
Anual»), a Tauri app for the **annual reports**. It is a separate binary, not a
mode of the main one. It shares `crates/engine` (PDF extraction) and a few
frontend components through a relative import of `../../frontend/src`
(`frontend/node_modules` is a symlink to the main one and Vite dedupes React).
It runs with `npm run dev:annual`. The first section it covers is the **ANLA**
deliverable, and only **groundwater** for now; surface water comes later.

The new crate `crates/anla` (`consucaribe-anla`) builds the three ANLA
groundwater tables — `PuntoMuestreoAguaSubter`,
`MuestreoFisicoquimSubterTB` and `ParamFisicoquimSubterTB` — from the lab-report
PDFs, validates them and writes **one `.xlsx` per table** (sheet named after the
table, header in row 1). The layouts are not in the code: `crates/anla/schema/*.json`
comes from the ANLA data dictionary (2022), transposed by
`scripts/gen_anla_schema.py DICCIONARIO.xlsx crates/anla/schema` (fields, types,
sizes, domains and obligations, plus the domains the tables use), so no field
list is hard-coded.

Parameter mapping is data too (`crates/anla/rules/parametros_subterranea.json`).
A rule applies only when the report name **and** the unit match; the exact
stoichiometric conversions carry a `factor` (nitrate as mg N-NO3/L ×4.4268,
nitrite ×3.28454, ammonia as mg NH3/L ×0.82245, bicarbonate as mg CaCO3/L
×1.21928, carbonate ×0.59957). Everything without an exact code goes to
`1081 Otro` with the name and the unit in `OT_PARAM`; it is never mapped to the
"nearest" code. `Dom_Parametro` repeats the code of ammoniacal nitrogen
(1052/1053): 1052 is used and noted. Reactive phosphorus (the report gives
mg P-PO4/L, the domain says «Ortofosfatos en mg/L») stays in `1081` until the
basis is confirmed. A second, independent mapping check agreed on the rest.

What the reports do not carry stays empty and is listed as **pending** (operator,
project, expediente, levels, coordinates, cota, `LIM_DETECC`…); `ND` results
stay empty and pending as well. A sample is identified by `Código Muestra`, and
several reports with the same code are merged (the one with the sampling date is
the sample and the others only add their missing parameters, e.g. the
subcontracted molybdenum report). Two readings of the same analyte keep the
unconverted one; `MET_DETERM` falls back to the reference method when the
technique exceeds the 50-char field; `ID_PUNTO_M` is derived from the printed
point name unless the project form gives one; `MUNICIPIO` is looked up in
`Dom_Municipio` from the printed city; `FEC_TOM` is the sampling date plus the
time and `FEC_ANALIS` the first day of the test period. Issues carry a severity
(error, pending, info) and the export is refused while there are errors.

The screen (Spanish) holds the report list (drop or pick PDFs and folders), the
project data form saved as `proyecto.json` in the app data directory, the
per-point blocks, a preview of the three tables, the issues panel and
«Exportar tablas ANLA». Tested on the 57 groundwater sample PDFs of the private
data repository: 36 samples, 8 points, 0 errors and 56 pending. The crate has 11
unit tests.

### 2026-12-22: optional fields, carbonates and history per well

`LIM_DETECC`, `VEREDA`, `NIV_ESTAT`, `NIV_DINAM`, `MET_ME_NIV` and `ERRO_ANALI`
may stay empty and are no longer listed as pending. Carbonates reported as `ND`
without a number leave no row (`LEAME.txt` counts them); other `ND` results
still stay empty and pending. `ID_RELACIO` repeats `ID_PUNTO_M` unless the
project gives another one. Readings without a unit conversion keep every digit;
only converted ones are rounded to six significant digits.

`build_history` (`crates/anla/src/history.rs`) and `write_history`
(`history_write.rs`, CLI example `historico_pozos`) write the results as
printed: a sheet per year, the Respel wells in their own, parameters in rows
(with unit and method) and, per calendar quarter, the wells side by side with
their report numbers and sampling dates. ICOMO and ICOSUS go below, with the
average of each well and of the quarter (the mean of the wells, so a well with
one sample weighs the same as one with five). BC WQI has its own sheet per
year, one calculation per quarter with the default agricultural limits. The
formulas are the ones of the engine (`profiles/indices.rs`, `bc_wqi`).

The annual app exports it as `Historico_pozos.xlsx` with the ANLA files: same
reports, same button, and the same staging, so a failure leaves none of them
half written. «Exportar» shows how many wells and samples it holds and which
reports it leaves out (e.g. without a sampling date).

### 2026-12-28: management plan and a single flow

The annual app also reads the management plan `.docx` with the engine's
`extract_pma_docx`, copies it to `plan-de-manejo/` inside the project (one file;
a new one replaces it only if it can be read) and exports `Plan_de_manejo.xlsx`
with `write_pma_workbook`, the same sheet the main app wrote with its `pma`
profile. The main app no longer reads it: the profile and its label are gone,
and a plan that an older project holds stays listed with a notice that points to
the annual app (cache v11).

Every topic shares the same four steps (`sections/Informe.tsx`): PDFs and the
Word are added together and listed by topic, «Revisar» has a side list of tables
with search and sections (`TableList.tsx`, after the «Consolidado» view of the
main app), and one button exports everything (`api/export.rs`). A topic that
cannot be written is reported and does not stop the others. Errors in the ANLA
tables no longer refuse the export: the screens warn, a value that cannot be
read stays empty, and `LEAME.txt` lists them in «7. Datos por corregir», a
section that only appears when there are any.
