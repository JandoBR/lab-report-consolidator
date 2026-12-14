import { Fragment, memo, useRef, useState } from "react";
import type { DragEvent, ReactNode } from "react";
import type { BlockRows, SettingsValue } from "../lib/types";
import { cn } from "../lib/utils";
import { useArrowScroll } from "../lib/useArrowScroll";
import { CellText } from "./CellText";

/// Read-only preview for profiles that are not the long table (e.g. the
/// pivot). It shows the multi-level header rows, the column header and the
/// data. If `onReorder` is present, the data columns of the matrix tables can
/// be dragged to set their order. Highlighted cells (e.g. values that exceed
/// a limit) are painted red; those that count only because the laboratory
/// does not measure below the limit, in orange and with a footnote at the
/// bottom. With `editable`, the values of the samples in the first table can
/// be corrected by double click, and the label of each row (the parameter)
/// can be renamed the same way.
/// The text of a cell as the laboratory would write it (decimal comma).
function cellText(cell: SettingsValue | undefined): string {
  return typeof cell === "number"
    ? String(cell).replace(".", ",")
    : String(cell ?? "");
}

export const MatrixTable = memo(function MatrixTable({
  blocks,
  onReorder,
  onRenameRow,
  editable,
  extra,
  rowNote,
}: {
  blocks: BlockRows[];
  onReorder?: (fromId: string, toId: string) => void;
  /// With this, the label of each row (the parameter) can be renamed by double
  /// click.
  onRenameRow?: (label: string, name: string) => void;
  /// Rows appended at the end of the first table, under a label (preview only;
  /// they do not go to the Excel file).
  extra?: { title: string; rows: SettingsValue[][] };
  /// Note below the label of each row of the first table.
  rowNote?: (label: string, row: SettingsValue[]) => ReactNode;
  editable?: {
    /// Ids of the columns that can be corrected (the samples).
    samples: string[];
    onEdit: (row: string, sample: string, value: string) => void;
  };
}) {
  const dragRef = useRef<number | null>(null);
  // Scrolling with the arrow keys (↑/↓/←/→).
  const scrollRef = useRef<HTMLDivElement | null>(null);
  useArrowScroll(scrollRef);
  const [editing, setEditing] = useState<{
    row: number;
    column: number;
    text: string;
  } | null>(null);
  if (blocks.length === 0) {
    return <p className="p-4 text-gray-500">Sin datos para este perfil.</p>;
  }

  const dragProps = (
    columns: string[],
    columnIndex: number,
    reorderable: boolean,
  ): {
    draggable: boolean;
    onDragStart: (event: DragEvent<HTMLTableCellElement>) => void;
    onDragOver: (event: DragEvent<HTMLTableCellElement>) => void;
    onDrop: (event: DragEvent<HTMLTableCellElement>) => void;
    onDragEnd: () => void;
    className: string;
    title?: string;
  } => {
    const draggable = Boolean(onReorder) && reorderable && columnIndex > 0;
    return {
      draggable,
      onDragStart: (event) => {
        dragRef.current = columnIndex;
        // Without `dataTransfer` WebKitGTK does not start the drag.
        event.dataTransfer.setData("text/plain", String(columnIndex));
        event.dataTransfer.effectAllowed = "move";
      },
      onDragOver: (event) => {
        if (onReorder) event.preventDefault();
      },
      onDrop: (event) => {
        if (!onReorder) return;
        event.preventDefault();
        const raw =
          dragRef.current ??
          Number(event.dataTransfer.getData("text/plain"));
        dragRef.current = null;
        const from = Number(raw);
        if (
          !Number.isNaN(from) &&
          from > 0 &&
          columnIndex > 0 &&
          from !== columnIndex
        ) {
          onReorder(columns[from], columns[columnIndex]);
        }
      },
      onDragEnd: () => {
        dragRef.current = null;
      },
      className: cn(
        "whitespace-nowrap border-b border-gray-200 px-3 py-2 text-left font-semibold",
        draggable && "cursor-grab select-none hover:bg-gray-200",
      ),
      title: draggable ? "Arrastra para ordenar" : undefined,
    };
  };

  return (
    <div ref={scrollRef} className="h-full space-y-6 overflow-auto">
      {blocks.map((block, blockIndex) => {
        // Only the matrix tables (with a multi-level header) share the sample
        // columns and can be reordered.
        const reorderable = (block.header_rows?.length ?? 0) > 0;
        const extraRows = blockIndex === 0 ? (extra?.rows ?? []) : [];
        const rows = [...block.rows, ...extraRows];
        const hasBelowDetection =
          block.below_detection?.some((row) => row.some(Boolean)) ?? false;
        return (
          <div key={blockIndex}>
            {block.title ? (
              <h4 className="mb-1 text-sm font-bold text-gray-800">
                {block.title}
              </h4>
            ) : null}
            <div className="overflow-auto rounded-lg border border-gray-200">
              <table className="border-collapse text-sm">
                <thead className="bg-gray-100">
                  {(block.header_rows ?? []).map((row, rowIndex) => (
                    <tr key={`header-${rowIndex}`}>
                      {row.map((cell, cellIndex) => {
                        const drag = dragProps(
                          block.columns,
                          cellIndex,
                          reorderable,
                        );
                        const isLimit =
                          block.limit_columns?.includes(cellIndex) ?? false;
                        const isTinted =
                          block.tinted_columns?.includes(cellIndex) ?? false;
                        return (
                          <th
                            key={cellIndex}
                            {...drag}
                            className={cn(
                              drag.className,
                              cellIndex === 0 ? "text-gray-600" : "text-gray-700",
                              isLimit && "bg-amber-200",
                              isTinted && "bg-green-200",
                            )}
                          >
                            {String(cell ?? "")}
                          </th>
                        );
                      })}
                    </tr>
                  ))}
                  <tr>
                    {block.columns.map((cell, cellIndex) => {
                      const drag = dragProps(
                        block.columns,
                        cellIndex,
                        reorderable,
                      );
                      const isLimit =
                        block.limit_columns?.includes(cellIndex) ?? false;
                      return (
                        <th
                          key={cellIndex}
                          {...drag}
                          className={cn(
                            drag.className,
                            isLimit && "bg-amber-200",
                            (block.tinted_columns?.includes(cellIndex) ?? false) &&
                              "bg-green-200",
                          )}
                        >
                          {cell}
                        </th>
                      );
                    })}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row, rowIndex) => (
                    <Fragment key={rowIndex}>
                    {extraRows.length > 0 && rowIndex === block.rows.length ? (
                      <tr>
                        <td
                          colSpan={block.columns.length}
                          className="border-b border-gray-200 bg-gray-100 px-3 py-1.5 text-xs font-semibold uppercase tracking-wide text-gray-500"
                        >
                          {extra?.title}
                        </td>
                      </tr>
                    ) : null}
                    <tr className="odd:bg-white even:bg-gray-50">
                      {row.map((cell, cellIndex) => {
                        const highlighted =
                          block.highlights?.[rowIndex]?.[cellIndex] ?? false;
                        const belowDetection =
                          block.below_detection?.[rowIndex]?.[cellIndex] ??
                          false;
                        const isLimit =
                          block.limit_columns?.includes(cellIndex) ?? false;
                        const accent =
                          block.accent_rows?.includes(rowIndex) ?? false;
                        const label = String(row[0] ?? "");
                        const sample = block.columns[cellIndex];
                        const canRenameLabel =
                          onRenameRow !== undefined &&
                          blockIndex === 0 &&
                          cellIndex === 0;
                        const canEditValue =
                          editable !== undefined &&
                          blockIndex === 0 &&
                          cellIndex > 0 &&
                          !isLimit &&
                          editable.samples.includes(sample);
                        const canEdit = canRenameLabel || canEditValue;
                        const edited =
                          block.manual?.[rowIndex]?.[cellIndex] ?? false;
                        const isEditing =
                          canEdit &&
                          editing?.row === rowIndex &&
                          editing.column === cellIndex;
                        return (
                          <td
                            key={cellIndex}
                            onDoubleClick={
                              canEdit
                                ? () =>
                                    setEditing({
                                      row: rowIndex,
                                      column: cellIndex,
                                      text: cellText(cell),
                                    })
                                : undefined
                            }
                            title={
                              belowDetection
                                ? "El resultado con «<» o «>» no permite saber si cumple el límite legal: no cuenta en el índice."
                                : edited
                                ? canEdit
                                  ? "Escrito a mano. Doble clic para cambiarlo."
                                  : "Escrito a mano"
                                : canRenameLabel
                                  ? "Doble clic para renombrar el parámetro"
                                  : canEdit
                                    ? "Doble clic para corregir"
                                    : undefined
                            }
                            className={cn(
                              "whitespace-nowrap border-b border-gray-100 px-3 py-1.5 align-top",
                              belowDetection
                                ? "bg-orange-200 font-semibold text-orange-900"
                                : highlighted
                                ? "bg-red-100 font-semibold text-red-800"
                                : isLimit
                                  ? "bg-amber-100 font-semibold text-amber-900"
                                  : (block.tinted_columns?.includes(cellIndex) ??
                                      false)
                                    ? "bg-green-100 text-gray-800"
                                    : accent
                                      ? "bg-yellow-200 font-semibold text-yellow-900"
                                      : "text-gray-800",
                              canEdit && "cursor-text",
                              edited && "ring-2 ring-inset ring-blue-500",
                            )}
                          >
                            {isEditing ? (
                              <input
                                autoFocus
                                aria-label={
                                  canRenameLabel
                                    ? `Renombrar ${label}`
                                    : `${label}, muestra ${sample}`
                                }
                                value={editing.text}
                                onChange={(event) =>
                                  setEditing({
                                    ...editing,
                                    text: event.target.value,
                                  })
                                }
                                onBlur={() => {
                                  const text = editing.text.trim();
                                  setEditing(null);
                                  if (text === cellText(cell)) return;
                                  if (canRenameLabel) onRenameRow?.(label, text);
                                  else editable?.onEdit(label, sample, text);
                                }}
                                onKeyDown={(event) => {
                                  if (event.key === "Enter") {
                                    (event.target as HTMLInputElement).blur();
                                  }
                                  if (event.key === "Escape") setEditing(null);
                                }}
                                className="w-28 rounded border border-blue-500 px-1 py-0.5"
                              />
                            ) : (
                              <CellText value={String(cell ?? "")} />
                            )}
                            {cellIndex === 0 && blockIndex === 0
                              ? rowNote?.(label, row)
                              : null}
                          </td>
                        );
                      })}
                    </tr>
                    </Fragment>
                  ))}
                </tbody>
              </table>
            </div>
            {hasBelowDetection ? (
              <p className="mt-1 text-sm text-orange-900">
                <span className="mr-1 inline-block h-3 w-3 rounded-sm bg-orange-200 align-middle" />
                En naranja: resultado con «&lt;» o «&gt;» que no permite saber
                si cumple el límite legal. No cuenta en el índice.
              </p>
            ) : null}
            <p className="mt-1 text-xs text-gray-400">
              {block.row_count} fila{block.row_count === 1 ? "" : "s"}
            </p>
          </div>
        );
      })}
    </div>
  );
});
