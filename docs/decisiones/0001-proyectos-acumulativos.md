# ADR 0001 — Cumulative projects (pivotal decision)

- **Date:** 2026-10-02
- **Status:** Accepted (pending implementation)
- **Impact:** high — it changes the app's usage model (from an ephemeral
  single-pass flow to a flow with **projects** that accumulate information over
  time).
- **Reverting:** this decision **does not change any code yet**. Reverting means
  discarding this document and not implementing the phases described below. Once
  implemented, the point of no return is the commit that introduces
  `docs/decisiones/0001-proyectos-acumulativos.md`.

## Context

The PDF reports that feed the consolidated tables **arrive over time**. Today
the app is single-pass: you pick the PDFs, they are analysed, reviewed and
exported to a `.xlsx`. If you export again with a new batch:

- The `default` profile **appends sheets** and creates duplicates (with `-2`,
  `-3` suffixes) instead of growing the table.
- The matrix (pivot) profile is not updated: a new sheet is generated.
- There is no way to build the table **without having all the PDFs** and to
  complete it later.
- Regenerating the whole workbook would erase any manual edit of the `.xlsx`
  (the user confirmed they **do not** edit the output by hand, but the app did
  not guarantee it).

On top of that, it was requested to be able to **adjust the column order** of the
matrix.

## Decision

1. **Project model.** The app starts working by **project**, stored in the app
   data directory: `<app_data>/projects/<id>/`, with:
   - `project.json` — name, path of the output `.xlsx`, dates.
   - `sources/` — **copy** of the PDFs (we do not depend on the originals).
   - `cache.json` — accumulated extracted tables (`fingerprint` of the settings +
     sources; if it changes, they are re-extracted from `sources/`).

2. **Accumulation.** On "Añadir lote": copy the PDFs, extract only what is new or
   changed, merge into the accumulated data and **deduplicate by `Código
   Muestra`** (the last one wins / overwrites). Re-analysing the same report is
   idempotent.

3. **Export = regenerate the whole workbook** from the accumulated data
   (`append_if_exists = false`). No duplicates. It applies both to `default`
   (per-file sheets) and to the profiles. The app owns the output file.

4. **Read-only output.** After each export the `.xlsx` is marked
   **read-only** at the filesystem level (`Permissions::set_readonly`).
   The app writes to a temporary file, replaces the destination (removing the
   attribute first on Windows) and marks it again. So editing forces a "Guardar
   como" of a copy and the project file stays intact. It is a **soft barrier**
   (it can be removed), enough for a single user; it removes the risk of losing
   manual edits to a rewrite.

5. **Global configuration.** Columns, profiles and settings stay in
   `localStorage` (per signature/program), as today; it is not per project.

6. **Matrix column order.** `PivotParams` gains `column_sort` (keys,
   natural comparison, e.g. `SITIO`/`FECHA`) and `column_order` (manual override
   by id), editable by dragging in the preview.

## Alternatives considered and why not

- **Keep the single-pass flow (current):** it does not solve the arrival in
  batches nor avoids duplicates. Discarded.
- **Sidecar next to the `.xlsx`** instead of the data directory: discarded by the
  user (they prefer the project folder inside the app data).
- **Hidden record inside the workbook** (a sheet like `Indice`): more fragile
  (rewriting cells/hiding sheets with `umya`) and it mixes data with
  presentation. Discarded.
- **Append profile sheets instead of regenerating:** with a project that already
  accumulates everything, appending duplicates samples. Discarded.
- **Excel protection** (protecting cells/sheet): it does not prevent the app from
  rewriting and it is unprotected without a password. Discarded in favour of
  a read-only file.
- **Do not protect the output:** the user confirmed they do not edit by hand, but
  the read-only safety net was preferred. Discarded.

## Consequences

- The UX changes: a project screen (create/open) and "Añadir lote" inside the
  project.
- The engine needs `Deserialize` on `Table` (to persist the extraction).
- New Tauri commands and a `project.rs` module; the open project is loaded
  as the active `Job`, so `get_group`/`get_table`/`set_visibility` stay the same.
- The output `.xlsx` must not be edited by hand (it stays read-only).

## Phases

1. **Engine:** `Deserialize` on `Table`; pivot `column_sort`/`column_order`.
2. **Project backend:** store, accumulation, regenerated export and read-only
   output.
3. **Frontend:** project screen, "Añadir lote", column order.
4. **(Later)** full computed `bc_wqi` profile (base + filtered +
   `F1/F2/F3` + derived sheets; Decreto 1076 limits).
