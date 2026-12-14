# Design — Consucaribe

Design/architecture document. The chronological detail of what has been
implemented is in [implementation-log.md](./implementation-log.md); pending work
in [backlog.md](./backlog.md); and the architecture decisions in
[decisiones/](./decisiones/).

## 1. Vision

Desktop application that **extracts the results tables** from PDF reports
(laboratory and environmental monitoring) and **consolidates them by table type**
to export them to Excel. The end user is a non-technical person at a small
company; the app must be straightforward and remember the configuration.

Main platform target: **Windows** (NSIS installer). Linux is used
for development (Nix flake).

## 2. Design principles

- **Deterministic**: no models/AI. The same input produces the same output.
- **General**: the rules are not tailored to the sample PDFs; they must work for
  future reports and new types.
- **Lossless**: what is not used is **hidden**, not deleted.
- **Predefined profiles**: the engine ships the profiles; the user only assigns
  them per table type.
- **Cumulative**: reports arrive over time; a *project* accumulates them.

## 3. Architecture

Three layers, in a Cargo workspace + frontend:

| Component | Technology | Role |
|---|---|---|
| `crates/engine` | Rust (library) | Extraction, consolidation, profiles, Excel. No Tauri. |
| `src-tauri` | Rust + Tauri v2 | Commands, state, projects, filesystem. |
| `frontend` | React + TypeScript + Tailwind | Interface. |

Flow: `frontend` → (IPC / `invoke`) → Tauri commands → `engine`.

In the frontend, `App.tsx` orchestrates the steps; the panels and interface
pieces live in `frontend/src/components/` (e.g. `ReviewOptions`,
`MatrixTable`, `NormLimits`) and the helpers and auxiliary state in
`frontend/src/lib/`.

The engine stays testable without an interface (`cargo test -p consucaribe-engine`),
with a corpus of real PDFs in `tests/fixtures/`.

## 4. Data model (engine)

- **`Table`**: an extracted table. `source` (file name), `page`,
  `pages_end`, `header`, `rows`, `metadata` (key/value pairs), `is_result`,
  `title`.
- **`TableGroup`**: tables of the same type stacked. `signature` (key =
  normalised header **+ program**), `header`, `metadata_keys`,
  `is_result`, `entries` (`metadata` + `row`).
- **`TableConfig` / `TableConfigs`**: configuration per signature. `hidden`,
  `order`, `renames`, `outputs` (one or more outputs with `profile`, `params` and
  `enabled`), `decimal_point` (the reports of that type carry `0.5` instead of
  `0,5`) and `compose` (stacks all enabled outputs in **a single sheet**).
  Outputs reuse the same `TableGroup`; each one creates its sheet and keeps its
  blocks stacked, except with `compose`, which joins them in one sheet.
- **`PivotParams`** (matrix profile): besides the row/column keys and the
  header levels, `row_renames` (renames the **parameters**, not the
  columns). Rows always go in alphabetical order (by the renamed label), like
  the reference workbook.
- **`ProfileBlock`**: a block of the consolidated sheet. `title`, `columns`,
  `data_start`, `rows`, `extra_header_rows` (multi-level header), `highlights`
  (grid of highlighted cells), `limit_columns` (columns in yellow),
  `tinted_columns` (samples in green), `accent_rows` (rows in gold, e.g.
  the index value) and `manual` (hand-written cells; preview
  only).
- **`ManualEntry`**: hand-written values for a parameter. `samples`
  corrects a specific sample; `all` + `filled` fills the samples that had no
  data when it was written.
- **`ExtractionSettings`**: extraction/consolidation settings, including the
  `group_rules` (program rules).

## 5. Extraction and grouping

1. `pdfsink-rs` reads the tables of each PDF page (`extract_raw`); the
   stability `.xlsx` annexes take a separate path (`stability.rs`, with
   `calamine`) that flattens the mesh and piezometer sheets into one table.
2. `process_raw` applies the settings (minimums, repeated headers, etc.).
3. `merge_by_signature` merges, within a document, the tables that share a
   signature (**header + program**, plus the parameter of the subcontracted
   `R …` reports; e.g. a table split across several pages, without merging two
   different programs).
4. `consolidate` groups all the tables by **signature**.

**Program**: `program_for_table(source, metadata, header, group_rules)`
classifies the sample by `Referencia Cliente`, file name, table header and table
caption (`_tabla`): `agua_subterranea`, `agua_superficial`,
`agua_escorrentia`, `agua_lixiviado` (raw and treated leachate), `agua_colector`,
`biogas` (biogas reports from the stacks), `material_particulado` (PM10/PM2.5
air reports) or `estabilidad` (stability `.xlsx` annexes). The group signature is **header + program**
(and the parameter for the subcontracted series), so two tables with
the same header but from different programs **are not mixed** (and the
column/profile configuration is per program).

## 6. Consolidation profiles

Registry in `engine::profiles`, split into modules by responsibility:

- `mod.rs`: shared types (config, `ProfileBlock`, `LimitEntry`…), the
  registry and `build_profile`.
- `pivot.rs`: the `pivote` profile and its utilities (matrix assembly).
- `limits.rs`: quality standards and the limit machinery.
- `wqi.rs`: the BC WQI and CCME WQI indices.
- `indices.rs`: the ICOMO, ICOSUS and ICA indices.
- `material_particulado.rs`: the PM10/PM2.5 air report and its ICA.
- `estabilidad.rs`: the topographic mesh against the baseline, the monthly
  maximum weekly difference, the piezometers of the latest quarter and of the
  calendar quarter right before it with their difference, and the inclinometer
  listing. Tables 5–6 are only written when that preceding quarter is in the
  workbook; table 7 only when the KLION exports are.
- `air.rs` (outside `profiles`): joins the daily PM10/PM2.5 tables of an air
  report and computes the ICA with the Res. 2254 cut points.

- `ProfileInfo` + `ProfileStatus` (active/archived).
- Each profile is a native Rust function (`ProfileDef.imp: NativeFn`).
- `build_profile(group, config, settings)` builds the blocks; if the `id` does
  not exist, it falls back to the default profile.

Current profiles:

| id | Name | What it generates |
|---|---|---|
| `default` | Lista de mediciones | Long format: one row per measurement with provenance. |
| `pivote` | Tabla comparativa | Variable × sample matrix, multi-level header; ordered by keys or manually. Basis of `bc_wqi` and of the indices; in surface waters it is the parameter matrix. With `show_limits` it adds the «Límite» column of Decreto 1076 and highlights what does not comply. |
| `bc_wqi` | Índice BC WQI | Report: matrices (all/restriction/non-compliance) + summary + index calculation. |
| `ccme_wqi` | Índice CCME WQI | Report: matrices (all/restriction) + excursions + index calculation (standard formula). |
| `icomo` | Índice ICOMO | Self-contained report: the matrix + organic matter pollution (Ramírez & Viña): BOD5, total coliforms and dissolved oxygen sub-indices, the index and its classification. One value per sample. |
| `icosus` | Índice ICOSUS | Self-contained report: the matrix + suspended solids pollution (Ramírez & Viña): TSS, the index and its classification. One value per sample. |
| `ica` | Índice ICA (IDEAM) | Self-contained report: the matrix + water quality in surface streams (IDEAM): DO, TSS, COD, EC and pH sub-indices, the index and its classification. One value per sample. |
| `biogas` | Biogás: matriz y emisiones GEI | Biogas report: the table by monitoring point (stack) in the rows and, when it carries mass concentrations (mg/m³), the GHG emissions calculation (`CARGA = gas × caudal / 1e6` in Kg/h → Kg/d → Ton/year; `GEI = CO2(Ton/year) + 28 × CH4(Ton/year)`), with a TOTAL row. The table in % only writes the matrix. |
| `material_particulado` | Material particulado (ICA IDEAM) | Air report: PM10 and PM2.5 daily by station, the ICA calculated from each concentration (Res. 2254 de 2017), and the summary of compliance and categories. |
| `pma` | Plan de manejo | Management plan cards from a `.docx` (`pma.rs`): one row per action, cards stacked, the card and the measure merged over their actions, with its own Excel layout (`pma_sheet.rs`). PDF input is not supported yet. |
| `estabilidad` | Estabilidad de la masa de residuos | Stability annex (`.xlsx`): the mesh points against the baseline, the maximum weekly difference per month (3A–3C), the piezometer readings of the latest quarter and of the immediately preceding one with their difference (4–6) and the inclinometer listing (7). The `.xlsx` reader flattens the mesh sheet, the piezometer sheet and any KLION inclinometer export into one table; tables 5–6 only appear when the workbook has that preceding quarter and table 7 when the inclinometers do, and the notes name what is missing. |

All the reports (`bc_wqi`, `ccme_wqi`, `icomo`, `icosus`, `ica`) are
**self-contained**: they carry the parameter matrix up front. When **composing**
several outputs into one sheet, the matrix block (marked with
`dedup_key = "matriz"`) is written **only once**, so checking ICOMO and ICOSUS
gives matrix + ICOMO + ICOSUS without repeating it, like the reference workbook.

Each profile declares the **programs** (`ProfileInfo.programs`) in which it
**activates by itself** when it sees a new group (e.g. `biogas` → `biogas`,
`bc_wqi` → `agua_subterranea`); the interface marks those profiles without the
user having to choose them. If the program has no profiles of its own, the group
stays on `default`.

`params` overrides the behaviour; if missing, there is **automatic detection**
(row = `VARIABLE/PARÁMETRO`, value = `RESULTADO`, columns by `Código Muestra`,
header = date from the file name + metadata).

### Legal limits (`pivote`, `bc_wqi` and `ccme_wqi`)

The standard and its overrides live in **`LimitParams`**, shared configuration:
the pivot and the WQI indices use it the same way.

Limits come from two kinds of standards. The registry (`list_norms`) has:

- **Water use** (Decreto 1076): **agricultural/irrigation** (art. 2.2.3.3.9.5,
  pág. 241; it is the one in the reference workbook and the one in the code as
  `default_limits`) and **livestock** (art. 2.2.3.3.9.6, pág. 242).
- **Leachate**: **discharge to a water body — sanitary landfill** (Res. 631
  de 2015, art. 14, column «Tratamiento y disposición de residuos»),
  **discharge to a water body — other activities** (Res. 631, art. 15,
  «Otros» category) and **reuse in agricultural irrigation** (Decreto 1076 art.
  2.2.3.3.9.5 + the additional criteria of Res. 1256 de 2021, art. 5).

The standard is chosen per output (`params.norm`). The pivot can show **several
«Límite» columns** at once (`params.limit_norms`, one per standard, e.g.
discharge and reuse). The CCME WQI adds faecal and total coliforms, permanganate
consumption and nitrate to the agricultural standard, like the reference
workbook.

Each standard can be **adjusted by hand** (`params.limits`, a map **per
standard**): a change only affects that standard and that table; clearing both
bounds brings back the decree value. Changing standard does not mix the
overrides. Each row of the matrix is matched with its limit like this:

- **Regardless of what does not change the meaning**: accents, upper case,
  footnote marks (`**pH`), text in parentheses, punctuation and word order.
- **Alternative names** per limit (`ALUMINIO` for `ALUMINIO TOTAL`, etc.).
- **Similar, only suggested**: if a limit has no data and there is a name one
  letter apart, the app asks "¿Es «X»?". It never matches on its own:
  NITRATE and NITRITE are one letter apart. The answer is remembered (`aliases` /
  `rejected` in `params`).

In the agricultural standard boron fails only above 4.0 (the decree gives a
range of maximums, 0.3 to 4.0). Below a minimum (pH), the exceedance is
`1 − value/minimum`.

### CCME WQI

Standard formula: `F1 = failing parameters / measured × 100` (scope),
`F2 = failing tests / performed × 100` (frequency), excursion of each
failing test `= value/maximum − 1` (or `minimum/value − 1`),
`NSE = Σ excursions / tests performed`, `F3 = NSE / (0.01·NSE + 0.01)`
(amplitude) and `index = 100 − √(F1² + F2² + F3²) / 1.732`. Classification:
≥95 excellent, ≥80 good, ≥65 fair, ≥45 borderline, lower: poor.

The reference workbook (`SUBT_2026_1`) departs from the formula in two points,
which the app does **not** reproduce: in the final calculation it uses F2 without
multiplying by 100, and in F3 it adds the *averages* of the excursion of each
parameter instead of all the excursions. With its data it gives 71.49; the
standard formula gives 45.96.

### ICOMO and ICOSUS (Ramírez & Viña, 1998)

Aquatic pollution indices for **surface waters**, with **one value per sample**
(not one per period like the WQIs). They reuse the pivot's matrix
and take the variables they need from it:

- **ICOMO** (organic matter) `= (IDBO + ICT + IOx) / 3`, with
  `IDBO = −0.05 + 0.7·log10(DBO5)`,
  `ICT = 0 if CT<500; 1 if CT>20000; otherwise −1.44 + 0.56·log10(CT)` (total
  coliforms) and
  `IOx = 1 − 0.01·OD%` (if `OD%>100`, `0.01·OD% − 1`), with
  `OD% = OD·100/8` (saturation with Cp = 8 mg/L, as in the reference workbook).
- **ICOSUS** (suspended solids) `= −0.02 + 0.003·SST`.
- All indices and sub-indices are **clamped to 0–1** (the index scale):
  if the raw value falls outside, the extreme is shown and «(recortado)» is
  added. Within range the workbook is reproduced as is (e.g. ICOSUS 0.265 with
  TSS 95).
- **Classification** (higher = worse): 0–0.2 very good, 0.2–0.4 good,
  0.4–0.6 fair, 0.6–0.8 poor, 0.8–1 very poor.

Validated against the `9.1.A_…_3` surface-water sheet of the reference workbook.
The workbook clamps ICOSUS to 0–1 in the runoff sheet but not in the
surface-water one; the app always clamps (see above).

### ICA (IDEAM)

Water quality index for **surface streams** (runoff water from the landfill),
with **one value per sample**. Five variables, weight 0.20 each,
`ICA = 0.20·(IOD + ISST + IDQO + ICE + IpH)`:

- **IOD** `= 0.01·PSOD` (if `PSOD ≤ 100`; otherwise `2 − 0.01·PSOD`), with
  `PSOD = OD·100/Cp`.
- **ISST** `= 1 − (−0.02 + 0.003·SST)`; `SST ≤ 4.5 → 1`; `SST ≥ 320 → 0`.
- **IDQO**: ≤20 → 0.91; ≤25 → 0.71; ≤40 → 0.51; ≤80 → 0.26; >80 → 0.125.
- **ICE** `= 1 − 10^(−3.26 + 1.34·log10(CE))`.
- **IpH**: <4 → 0.1; 4–7 → `0.02628419·e^(0.520025·pH)`; 7–8 → 1;
  8–11 → `e^((pH−8)·(−0.5187742))`; >11 → 0.1.
- **Classification** (higher = better): 0.91–1 good, 0.71–0.90 acceptable,
  0.51–0.70 fair, 0.26–0.50 bad, 0–0.25 very bad.

Formulas from the **official IDEAM methodology sheet** (ICA v1.4); Annex 4 had
them wrong for pH and for conductivity (−3.24 instead of −3.26). The **Cp**
(saturation oxygen) is not defined by IDEAM; for now the constant **8 mg/L** is
used, as in ICOMO. The sub-indices are also clamped to 0–1 with the
«(recortado)» mark.

In runoff reports, **dissolved oxygen, conductivity and pH come as "field
information"** in the text, not as table rows. The extractor
(`field_measurements`) reads them from that line and adds them as rows if they
are not already a variable, so that ICA (and any profile) sees them.

### Like the reference workbook: one group, order and colour

- **Header variants**: the laboratory delivers the same table type
  with two sets of names (`VARIABLE`/`MÉTODO`/`TECNICA` and
  `DESCRIPCIÓN`/`MÉTODO REFERENCIA`/`MÉTODO ANALÍTICO`, the latter in the second
  well set). `canonical_header` treats them as the same type, so the landfill
  wells and the second well set go into **a single matrix and a single index**,
  as in the `BC_WQI` and `CCME WQI` sheets of the workbook. Only the full header
  counts; each report's sheet keeps its original names.
- **Parameters in alphabetical order** in the index matrices (not counting
  `**`, accents or upper case).
- **Second well set in light green** and, by default, after the others. They are
  recognised by a marker text in `Referencia Cliente` or in the file name
  (`TINTED_SAMPLES`).

### "Less than" results above the limit

A `<0,50` against a limit of 0.2 does not say whether the water complies: the
laboratory does not measure that low. It is **inconclusive**: it **does not enter
the index calculation** (neither as a test performed nor as non-compliance) and
**it is flagged**: the cell is orange in the app and in Excel, with a footnote
below the table. In addition, the index adds a block **«Resultados no
concluyentes (no cuentan en el índice)»** with the parameter, the reported
detection limit, the legal limit, how many measurements there are and in which
samples. The title and the footnote explain the criterion. An `<X` with `X`
**below** the legal limit is conclusive (it complies) and counts as a normal
test.

### Measurements from another report for the same sample

Some parameters are measured by another laboratory in a separate report
(molybdenum). That report titles the result column with the sample
(`…Pozo 1/Código: 441542`): when extracted, the column becomes `Resultado` and
the sample moves to the metadata (`Referencia Cliente`, `Código Muestra`), so
that all those reports form a single table type.

When building a matrix, `supplement_values` looks in the other table types for
rows with the same `Código Muestra` and the app passes them to the profile
(`params.supplement`). They only **fill empty cells**: they never replace a value
from the main report, and a hand-corrected value wins over them. Hiding the
molybdenum group only prevents its own sheet from being generated; its
measurements remain available for the indices. Reports and rows hidden
individually as input data are respected.

### Hand-written values

The matrix profiles (the `pivote`, the two WQIs and the ICOMO, ICOSUS and
ICA indices) accept values that do not come from the PDF. They are stored **in
the project** and are of two kinds:

- **Correction of a cell** (double click): fixes a badly read value. It is
  applied to the report tables when the project is opened, so the report sheet,
  the list, the matrix and the index show the same number.
- **Filling a row** with no data (e.g. Molybdenum, measured by another
  laboratory): it applies to the samples that existed when it was written. Those
  that arrive later stay empty and the app warns about it. It does not go to the
  report sheet: it is not in that PDF.

Limits without data are listed at the end of the first table **in the app
only**; in Excel hand-written values are not distinguished.

## 7. Projects (accumulation over time)

Each project lives in `<app_data>/projects/<id>/`:

- `project.json`: id, name, path of the output `.xlsx`, dates.
- `sources/`: **copy** of the PDFs (the originals are not relied on).
- `cache.json`: `version` + settings fingerprint + hash per source + tables of
  **all** the sources. Deduplication is applied on read, and a source that could
  not be read is recorded with its reason instead of blocking the project.
- `manual.json`: hand-written values, per table type.
- `selection.json`: what was unchecked (tables, consolidated groups and rows),
  with keys that do not depend on position.

Operations:

- **Añadir lote**: copies the PDFs, re-extracts only what is new or changed,
  deduplicates by `Código Muestra` **and table type** (the last one wins; the
  report from another laboratory for the same sample is not a duplicate) and
  saves the cache. Those that contribute no tables (unreadable, duplicates, no
  tables) stay in the list with their reason.
- **Quitar informe**: deletes the copy and rebuilds the cache.
- **Borrar proyecto**: removes the whole folder; the `.xlsx` is not touched.
- **Export**: regenerates the whole workbook from the accumulated data (into a
  temporary file that replaces the previous one) and leaves the `.xlsx`
  **read-only** (editing forces saving a copy).

The cache fingerprint only includes the settings that change the extracted
tables; the view ones (numbers, metadata, results filter) do not force a
re-extraction.

The configuration (columns, profiles, settings) is **global**, shared between
projects; see §10. Today each report (e.g. a quarter) is a project; the annual
report is pending (see backlog).

## 8. Export to Excel

- Modes: **one sheet per report** and/or **consolidated sheets** (or a file with
  both, or **two separate files**).
- A consolidated group can produce several sheets (e.g. BC WQI and CCME WQI).
  The user chooses which ones to include and can preview each output.
- With **a single sheet** (`compose`), the group's outputs are stacked in the
  same sheet (matrix + indices), like the reference workbook; in the interface
  it is the «Una sola hoja (matriz + índices)» checkbox. The matrix block shared
  by the outputs is written **only once** (`dedup_key`).
- `Indice` sheet with the list of sheets.
- Three blank rows between one table and the next within a sheet.
- Format of the block sheets: top/left margin, headers in
  bold with a background, first column (labels) in bold, **yellow** for
  the limit column, **red** for values above the limit and
  **orange** for the inconclusive "less than" (outside the calculation) and
  **light green** for the columns of the second well set.

## 9. Interface

- **Proyectos**: list, create (name + `.xlsx` path), open, delete.
- **Añadir lote**: choose/drag PDFs; it warns about the ones that were already
  there (they are not re-analysed).
- **Revisión**: two views —*Por archivo* and *Consolidado*— with independent
  selection state. The consolidated list is grouped by **program**.
- **Vista previa**: long table (`default` profile) or matrix/report
  (`MatrixTable`) with key ordering and dragging. In matrices, double click
  on a value corrects it; hand-written cells carry a blue border and the
  note under the parameter name says what was written, with its "Quitar".
- **Numbers with decimal point**: checkbox per table type for the reports
  that write `0.5`; they are converted to a comma when read.
- **Tamaño** selector to enlarge the interface.

## 10. Persistence

- `<app_data>/settings.json`: what is shared by all projects (extraction
  settings, scale, export mode and configuration per signature). The
  first time, whatever was in `localStorage` is migrated.
- `<app_data>/projects/<id>/`: what belongs to each project (sources, cache,
  metadata, hand-written values and what was unchecked).

Rule: `settings.json` only holds **settings**; data goes to the project.

## 11. Extensions and roadmap

- **Annual report** that gathers the quarterly projects (to be defined; the
  separate annual report app is §13).
- Other derived calculations (sums/averages, thresholds, counts).
- **Side-by-side composition** of several different **groups** in one sheet
  (`9.2_AGUA SUBT_3`, `9.3A`); the composition of outputs of the same group
  already exists (`compose`).
- **Catalogue/schedule** sheets (`X_1`/`X_2`) from Decreto 1076.
- **Editor of `params`** and of **program rules**.
- More profiles per program as sample reports arrive.

## 12. Decisions

- [ADR 0001 — Cumulative projects](./decisiones/0001-proyectos-acumulativos.md).

## 13. Second program: the annual report app

`annual-app/` is a separate Tauri binary (`consucaribe-annual-app`,
«Consucaribe Informe Anual») for the **annual** reports; it is not the annual
project of §7, which gathers quarterly projects and is still on hold. It shares
`crates/engine` and some interface components, imported relatively from
`../../frontend/src` (`frontend/node_modules` is a symlink to the main one and
Vite `resolve.dedupe` keeps a single React). Run it with `npm run dev:annual`.

Its first section is the **ANLA** deliverable, **groundwater only** for now:

- `crates/anla` (`consucaribe-anla`) builds the three tables
  `PuntoMuestreoAguaSubter`, `MuestreoFisicoquimSubterTB` and
  `ParamFisicoquimSubterTB` from the reports, validates them and writes **one
  `.xlsx` per table** (sheet named after the table, header in row 1).
- **The schema is the dictionary.** `crates/anla/schema/*.json` is the ANLA data
  dictionary (2022) transposed by `scripts/gen_anla_schema.py DICCIONARIO.xlsx
  crates/anla/schema`: fields, types, sizes, domains and obligations, plus the
  domains the tables use. No field list is hard-coded, so a new dictionary
  version is one script run.
- **The parameter mapping is data** (`crates/anla/rules/parametros_subterranea.json`):
  a rule needs the report name **and** the unit to match, exact conversions
  carry a `factor`, and anything without an exact code is `1081 Otro` with its
  own name and unit — never a "nearest" code.
- A sample is the `Código Muestra`; reports sharing it are merged (the one with
  the sampling date is the sample, the others only add missing parameters).
  Missing data is left empty and reported as **pending**, and the export is
  refused while there are **errors**; issues carry a severity
  (error/pending/info).

The screen holds the report list, the project data form (`proyecto.json` in the
app data directory), the per-point blocks, the preview of the three tables, the
issues panel and «Exportar tablas ANLA».

## Glossary

- **Signature**: key of a table type = normalised header + program.
- **Program**: classification of the sample (groundwater, surface water…).
- **Block**: a table inside a consolidated sheet.
- **Profile**: how the consolidated sheet of a table type is built.
