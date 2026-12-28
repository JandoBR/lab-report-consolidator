# Backlog

State of ideas and pending work. The architecture is in
[docs/diseno.md](./diseno.md), what has been done in
[docs/implementation-log.md](./implementation-log.md) and the decisions in
[docs/decisiones/](./decisiones/).

## Pending

### Cumulative projects (ADR 0001)

Pivotal decision (see [docs/decisiones/0001-proyectos-acumulativos.md](./decisiones/0001-proyectos-acumulativos.md)).

- [x] Engine: `Deserialize` on `Table`; pivot `column_sort`/`column_order`.
- [x] Project backend: store in the app data, PDF copy,
      accumulation with dedup by `Código Muestra`, regenerated export and
      read-only output.
- [x] Frontend: project screen and "Añadir lote".
- [x] UI for the matrix **column order** (sort keys + dragging
      to fix a manual order).

### Annual report (to be defined)

It was built and withdrawn (October 2026) before being used: no annual report has
been made with the app yet and its shape is unknown. To be resumed when there is
a real one as a reference. What is known:

- Today each (quarterly) report is **one project**. The annual one gathers the
  four quarters.
- **Idea**: when creating the project, a "Este es un informe anual" checkbox that
  lets you choose which projects it includes. Only an annual one can include
  others; an annual one does not include another annual one; the checkbox does
  not change afterwards, but the list of included projects does.
- The reports of the included projects would be read **live**, without copying
  the PDFs, each labelled with its project and without being removable from the
  annual one. A repeated sample is counted once. Deleting an included project
  must warn which annual report uses it.
- The **hand-written values** (`manual.json` of each project) would come with
  their quarter.

Open questions (the ones that stopped the design):

- [ ] Where is a correction made from the annual report on a quarterly report
      stored? Storing it only in the annual one leaves two copies of the same
      number that may not match (the reference Excel has that problem: aluminium
      18076 in one table and 18.076 in another). The alternative is to store it in
      the project that owns the report and warn that its Excel does not change
      until it is exported again.
- [ ] Can the whole row be filled from the annual report? Each quarter has its
      own value (e.g. Molybdenum), so one value for the four is a bad default.
      The simplest: in the annual report the row is not filled; it is done in the
      quarter.
- [ ] Can an annual report have its own PDFs, or is it always just the sum of the
      quarters? If it is the latter, several rules get simpler.
- [ ] Does the annual report have sheets or calculations different from the
      quarterly ones?

### Annual report app (ANLA, groundwater)

The second program in the repo (`annual-app/`, crate `crates/anla`), separate
from the annual project above: it builds the ANLA tables from the PDFs. Today it
covers groundwater only. See `implementation-log.md`, 2026-12-12.

For the client / ANLA:

- [ ] **`LIM_DETECC`**: the external laboratory reports a limit of
      *quantification*, not of detection. The column stays empty until they
      confirm which value goes there.
- [ ] **Reactive phosphorus basis**: the report gives mg P-PO4/L and the domain
      says «Ortofosfatos en mg/L». It stays in `1081 Otro`; confirm the basis
      (×3.06612 if the domain is expressed as PO4).
- [ ] **1052 or 1053**: `Dom_Parametro` repeats the code of ammoniacal nitrogen.
      Today 1052 is used; confirm which one ANLA expects.
- [ ] **Delivery shape**: confirm the one-file-per-table naming and the header in
      row 1 against the ANLA guide.
- [ ] **Coordinates**: the reports print degrees only and the table needs the
      Magna-Sirgas local origin, so they are not converted yet.
- [ ] **Surface water** (`agua_superficial`) as the next ANLA section.

Technical:

- [ ] **Share the frontend properly** instead of the relative import of
      `../../frontend/src` and the `node_modules` symlink (npm workspaces), so
      the second program does not depend on the folder layout.
- [ ] The report header (sampling date and time, site, city, test period,
      geoposition) is read from the raw text by `crates/anla/src/header.rs`; the
      engine's extractor does not capture those fields. Move it into the engine
      so both programs share it.

### Distribution

- [ ] **Keep the flake's `nixpkgs` aligned with the system's.** If the system
      moves on (Mesa/WebKit) and the app stays on an old pin, the graphics stack
      gets out of sync and WebKit aborts with `EGL_BAD_PARAMETER`. When updating
      the system: `nix flake update nixpkgs` in this repo.
      Robust alternative: integrate this flake as an input of the system flake
      so both follow the same `nixpkgs`.
- [ ] Try `nix build .#default` (full Linux/Tauri package) and add it to
      the declarative NixOS configuration. The flake already exposes
      `packages.<system>.consucaribe` + `frontend`.
- [ ] Verify the Windows CI end to end on the Forgejo runner
      (single job, `x86_64-pc-windows-gnu` cross, NSIS installer).
- [ ] Check the NSIS installer on a real Windows machine (upgrade in
      place over a previous installation; without uninstalling).

### Consolidation profiles (Phase 2)

Predefined profiles in the engine, assigned per signature (header + program).
Done:

- [x] **Profile-aware preview**: `get_group` returns the blocks and
      the UI shows the matrix/report (`MatrixTable`).
- [x] **Generic pivot/wide table**: rows = variable, columns = sample, multi-level
      header and automatic detection without `params`. Order by keys and manual.
- [x] **`bc_wqi` profile**: matrices (all / restriction / non-compliance) +
      summary + `F1/F2/F3` calculation, with Decreto 1076 limits built in and
      overridable. Limit column in yellow and exceeded values in red.

Missing:

- [x] **`ccme_wqi` profile** (standard F1/F2/F3 formula).
- [x] **Several sheets per table type**: generate more than one profile over the
      same group (e.g. BC WQI and CCME WQI), with a simple checkbox selector and
      a preview of each output.
- [ ] Confirm with the user the two differences between the CCME WQI of the
      reference workbook and the standard formula (see `diseno.md` §6): the app
      uses the standard one.
- [ ] Other calculations (sums/averages, thresholds, counts, flagging) as derived
      tables.
- [ ] **Sheet composition**: combining several groups and/or blocks
      **side by side** (needed for `9.2_AGUA SUBT_3`, `9.3A EMISION DE GASES 3`).
- [ ] **Editor of `params`** per defined profile (key columns, order…). The
      **limits** of `bc_wqi`/`ccme_wqi` can already be adjusted by hand and the
      standard chosen (agricultural/livestock); the rest of `params` is missing.
- [x] **Comparative table** (`pivote`) reactivated (2026-10-10): it is the
      parameter matrix used by surface waters (the surface-water points, runoff)
      and the basis of the indices. It used to be archived and could not be
      checked, so the full matrix was never generated. The laboratory may not
      check it (`bc_wqi` already includes the matrix).
- [ ] Confirm the **boron limit**: today `0,3 - 4,0` is used (only what exceeds
      4,0 fails) as in the reference report; the user will confirm it.
- [x] **Leachate (9.4)**: the `agua_lixiviado` program (raw leachate and the
      osmosis outlet) and the discharge standards (Res. 631/15 arts. 14 and 15)
      and the reuse one (Decreto 1076 + Res. 1256/21 art. 5) are done. Still to confirm
      with the client the differences in the restrictions file (see
      `implementation-log.md`, 2026-10-11).
- [x] **Stability (9.5)**: the `.xlsx` stability annexes are ingested as the
      `estabilidad` program. Tables 1, 2, 3A–3C, 4, 5 (the calendar quarter
      before the latest one), 6 (difference against that quarter, with each
      piezometer's own last reading) and 7 (inclinometers, from the KLION
      exports) are calculated; 5–7 only when their data is in the files. Points
      are compared by their row in the mesh, not by name, and piezometers by
      token list (`PZ-6 S1` = `PZ-6-S1`, `PZ-13` ≠ `PZ1-3`); a missing reading
      shows as «Sin lectura» and an unreadable date is reported in the notes. OCR for image-only
      PDFs (`ANEXO 2_PIEZOMETROS_2026-I.pdf`) was evaluated and rejected for
      now: the OCR runtime would have to ship inside the Windows app and its
      digit errors would be silent. Instead the app warns that such a PDF has
      no text layer. The biota and ANLA GDB sample files in `muestras/` are
      inputs for 9.6/9.7, not stability data.
- [ ] **PMA cards from PDF** (annual app): only `.docx` is read; a real PDF of the plan is
      needed. The layout is vertical (one action per row).
- [ ] **Two-level headers enable controls that do nothing**: a block with
      `extra_header_rows` (Tabla 7) shows the column reorder/rename
      controls, but those profiles ignore `column_order` and renames. Hide the
      controls unless the profile consumes them.
- [ ] Define the set of real profiles. For now only `BC_WQI` (groundwater/
      laboratory), the leachate pivot and the **biogas** one
      (`biogas`). For the rest (9.1.A,
      9.1.B, 9.2, 9.3B, 9.3C, 9.5, 9.6, 9.7, 9.8, 9.9) **sample reports are
      missing**: without seeing their headers/metadata the `params` cannot be
      fixed.
- [ ] Confirm the role of the `X_1` (parameter catalogue) and `X_2`
      (schedule) sheets: they look like reference material, not results tables.
- [x] **Activate the profiles by themselves** according to the group's program
      (2026-10-18): each profile declares its programs (`ProfileInfo.programs`)
      and the interface checks them when it sees a new group: `agua_subterranea`
      → BC/CCME WQI, `agua_superficial` → ICOMO/ICOSUS, `agua_escorrentia` →
      ICOMO/ICOSUS/ICA, `agua_lixiviado` and `agua_colector` → pivot, `biogas` →
      biogas. The indices already carry the matrix, so the pivot is not checked
      separately. (Assumptions to be confirmed: the wells do not carry
      ICOMO/ICOSUS and the collector only the matrix.)
- [x] **Classify the program by name and by signature** (hybrid, 2026-10-18):
      `program_for_table` now also looks at the table header and the caption
      above it (`_tabla`), not only at `Referencia Cliente` and the file name.
      The first air-quality report is classified as `material_particulado`
      without renaming the file.
- [ ] **Program rules editor** in the settings: today the rules
      (`group_rules`) are built in (pozo → agua_subterranea; superficial →
      agua_superficial; escorrentia → agua_escorrentia; lixiviado →
      agua_lixiviado; colector → agua_colector; biogas → biogas) and cannot be
      edited from the interface. The interface no longer stores or sends them, so
      that a change in the built-in ones applies without reopening settings.

### Engine / extraction

- [x] **Biogas units by shape, not by list** (2026-10-18): the GHG calculation
      recognises `mg/Nm3`, `mg/m³` and the loose spaces of the PDF, not only
      `mg/m3`.
- [ ] Rules per column beyond hiding/renaming/reordering: normalising
      units, combining columns, forcing types, etc.
- [ ] Multi-row headers: today only the top row is kept; the
      sub-header rows may end up as data rows.

### Application

- [x] Shared settings outside `localStorage`: now in
      `<app_data>/settings.json`.
- [ ] A PDF with several samples would attribute all the rows to the first one
      (`merge_by_signature` keeps the metadata of the first table). It no longer
      merges **different programs** (2026-10-10), but several samples of the same
      program in a single PDF still are not separated. No such report has been
      seen.
- [ ] Consider more shortcuts in the review (e.g. opening the PDF from the
      file header is already a double click).
- [ ] **Virtualise the left list** (Por archivo / Consolidado) if there are ever
      **thousands** of rows at once (e.g. hundreds of reports in an annual
      project). Today collapsing files/sections, the search box and compact rows
      are enough (2026-10-11). Virtualising (`@tanstack/react-virtual`) renders
      only what is visible, but **loses the browser's Ctrl+F**, complicates
      variable heights (collapsed/expanded cards) and fixed headers; it is not
      adopted yet.

### Official single-parameter reports (external lab, `R …`)

They are per-parameter reports (e.g. `R 200005 … 100015`: Total Mercury). They
**do not carry the "información de campo" line** (pH, conductivity, oxygen,
temperature), so they are not useful for the ICA; it is not an extraction failure,
the content is not there. The `2026-04-22 … 100015` reports do carry it, and that
is where the ICA comes from.

- [ ] The `R …` reports of the stream do carry **mercury**, which is missing from
      the main report. Today they do not enter as supplementary measurements
      because the `Código Muestra` is not captured: the result column is titled
      `… 100m Aguas Abajo / 100015` (without the word "Código") and the code
      lives in another table (`N° Muestra / Código Interno / Identificación
      Cliente`). Decide whether to extract it so that they supplement (useful for
      BC/CCME WQI; it does not change the ICA). Careful: widening
      `sample_header_re` to "Name / NNNNNN" can give false positives with headers
      ending in 3+ digits; the safe route is to read `Identificación Cliente`.

### Minor review findings (2026-10-08)

No impact seen on the current corpora; noted in case they reappear.

- [ ] `BcWqiSummary` in `frontend/src/lib/types.ts` does not declare
      `below_detection` (the backend does send it): type drift, no runtime
      effect.
- [ ] `ensure_gschemas` (Linux) only writes `gschemas.compiled` if it does not
      exist; after updating, the schema can stay old. Overwrite it if it changed.
- [ ] `pickOutputPath` uses the UTC date (`toISOString`) in the default name: it
      can be a day back/forward depending on the time zone.
- [ ] `natural_cmp` compares byte by byte; the order with accents/ñ can be odd.
- [ ] Multi-level header rows with a numeric code (e.g. `100008`)
      are shown as a number in the preview.
- [ ] `add_field_measurements`: if a results table has a variable column but none
      for the result, the field measurements go to the last column (which could
      be foreign). Only with atypical headers.
- [ ] `single_label`: a data row with a single text (non-numeric) cell is taken
      as a section label and dropped (possible data loss in unusual tables).
- [ ] `field_measurements` requires the exact anchor "de campo:"; without the
      colon it reads nothing.
- [ ] `parse_numbers` does not convert values with a `≤`/`≥` prefix (the index
      calculation does understand them): they stay as text in Excel.
- [ ] `drop_running_headers` uses a fingerprint with the digits replaced by `#`:
      in theory it could drop legitimate repeated tables with the same pattern
      (not seen).
- [ ] `state.cancel` is a flag shared between jobs: two simultaneous openings
      could cancel each other (the interface prevents it).
- [x] `export_all` did not apply supplements or hand-written values to
      `icomo`/`icosus`/`ica`; now `is_matrix_profile` includes them (2026-10-10).
- [ ] `dot_to_comma` is applied to all cells (including identifiers) when the
      type is marked as "números con punto decimal".

## Evaluated, not adopted

- **Laya (System 1 decision model, Apache-2.0)**: it would solve text
  classification, not the deterministic table extraction the app needs. It would
  add ~600 MB of weights, an inference runtime, a fine-tuning dependency per
  domain and a loss of determinism. Not adopted.

## Discarded (decision made)

- Configuration presets.
- Column dividers.
- Export per individual table.
- Flatpak packaging (declarative installation via the Nix flake is preferred).

## Documentation

- [x] Design/architecture document: [diseno.md](./diseno.md).
- [x] Implementation log: [implementation-log.md](./implementation-log.md).
- [x] Architecture decisions: [decisiones/](./decisiones/).

## Done recently

- [x] Cumulative projects (ADR 0001): PDF copy, dedup by `Código
      Muestra`, regenerated export and read-only output.
- [x] Open the source PDF in projects (`open_source`).
- [x] Size on the first view; warning about reports already added.
- [x] Export by checkboxes, with a **separate files** option.
- [x] Grouping of consolidated groups by **program**.
- [x] `bc_wqi`: 5 blocks + limit column (yellow) and exceeded values (red).
- [x] Always-visible "Analizar los archivos" button (fixed side panel).
- [x] Double click in the review to open the source PDF.
- [x] Independent selection/preview state for "Por archivo" and
      "Consolidado".
- [x] When appending to an existing Excel, the `Indice` is extended instead of
      dropped.
- [x] Consolidation profile mechanism (Phase 1): active/archived registry,
      `default` profile, step DSL and selector per signature.
