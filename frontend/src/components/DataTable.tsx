import { flexRender, getCoreRowModel, useReactTable } from "@tanstack/react-table";
import type { ColumnDef } from "@tanstack/react-table";
import { useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import type { SettingsValue } from "../lib/types";
import { cn } from "../lib/utils";
import { useArrowScroll } from "../lib/useArrowScroll";
import { CellText } from "./CellText";

export type TableColumn = { key: string; name: string };

export function DataTable({
  columns,
  rows,
  hiddenRows,
  onToggleRow,
  onRename,
  onReorder,
  headerSuffix,
  headerTitle,
  cellClassName,
  cellTitle,
}: {
  columns: TableColumn[];
  rows: SettingsValue[][];
  hiddenRows?: number[];
  onToggleRow?: (index: number) => void;
  onRename?: (key: string, name: string) => void;
  onReorder?: (fromKey: string, toKey: string) => void;
  /// Drawn after the column name, for example a required marker.
  headerSuffix?: (columnIndex: number) => ReactNode;
  /// Tooltip for a column header; undefined leaves it without a title.
  headerTitle?: (columnIndex: number) => string | undefined;
  /// Extra classes for a cell, for example to highlight a missing value.
  cellClassName?: (
    rowIndex: number,
    columnIndex: number,
    value: string,
  ) => string | undefined;
  /// Tooltip for a cell; undefined leaves it without a title.
  cellTitle?: (
    rowIndex: number,
    columnIndex: number,
    value: string,
  ) => string | undefined;
}) {
  // Ref, not state: changing state during the drag rebuilds the columns and
  // cancels the drag.
  const dragRef = useRef<string | null>(null);
  // Scrolling with the arrow keys (↑/↓/←/→).
  const scrollRef = useRef<HTMLDivElement | null>(null);
  useArrowScroll(scrollRef);

  const data = useMemo(
    () =>
      rows.map((row) => {
        const record: Record<string, SettingsValue> = {};
        columns.forEach((_, index) => {
          record[`c${index}`] = row[index] ?? "";
        });
        return record;
      }),
    [columns, rows],
  );

  const keyFor = (columnId: string) => {
    const index = Number(columnId.replace("c", ""));
    return columns[index]?.key ?? columnId;
  };

  const tableColumns = useMemo<ColumnDef<Record<string, SettingsValue>>[]>(
    () =>
      columns.map((entry, index) => ({
        id: `c${index}`,
        cell: (info) => <CellText value={String(info.getValue() ?? "")} />,
        accessorKey: `c${index}`,
        header: () => (
          <>
            <HeaderCell entry={entry} onRename={onRename} />
            {headerSuffix?.(index)}
          </>
        ),
      })),
    [columns, onRename, headerSuffix],
  );

  const table = useReactTable({
    data,
    columns: tableColumns,
    getCoreRowModel: getCoreRowModel(),
  });

  const hidden = new Set(hiddenRows ?? []);

  return (
    <div
      ref={scrollRef}
      className="h-full overflow-auto rounded-lg border border-gray-200"
    >
      <table className="w-full border-collapse text-sm">
        <thead className="sticky top-0 bg-gray-100">
          {table.getHeaderGroups().map((headerGroup) => (
            <tr key={headerGroup.id}>
              {onToggleRow ? (
                <th className="border-b border-gray-200 px-2 py-2" title="Incluir fila" />
              ) : null}
              {headerGroup.headers.map((header) => (
                <th
                  key={header.id}
                  title={headerTitle?.(header.index)}
                  draggable={Boolean(onReorder)}
                  onDragStart={(event) => {
                    if (!onReorder) return;
                    const key = keyFor(header.column.id);
                    dragRef.current = key;
                    event.dataTransfer.setData("text/plain", key);
                    event.dataTransfer.effectAllowed = "move";
                  }}
                  onDragOver={(event) => {
                    if (onReorder) event.preventDefault();
                  }}
                  onDrop={(event) => {
                    if (!onReorder) return;
                    event.preventDefault();
                    const from =
                      dragRef.current ?? event.dataTransfer.getData("text/plain");
                    const to = keyFor(header.column.id);
                    dragRef.current = null;
                    if (from && to && from !== to) onReorder(from, to);
                  }}
                  onDragEnd={() => {
                    dragRef.current = null;
                  }}
                  className={cn(
                    "whitespace-nowrap border-b border-gray-200 px-3 py-2 text-left font-semibold text-gray-700",
                    onReorder && "cursor-grab",
                  )}
                >
                  {flexRender(header.column.columnDef.header, header.getContext())}
                </th>
              ))}
            </tr>
          ))}
        </thead>
        <tbody>
          {table.getRowModel().rows.map((row) => {
            const isHidden = hidden.has(row.index);
            return (
              <tr
                key={row.id}
                className={cn("odd:bg-white even:bg-gray-50", isHidden && "bg-blue-50")}
              >
                {onToggleRow ? (
                  <td className="border-b border-gray-100 px-2 py-1.5 align-top">
                    <input
                      type="checkbox"
                      className="h-4 w-4 accent-blue-700"
                      checked={!isHidden}
                      onChange={() => onToggleRow(row.index)}
                    />
                  </td>
                ) : null}
                {row.getVisibleCells().map((cell) => {
                  const columnIndex = Number(cell.column.id.replace("c", ""));
                  const value = String(cell.getValue() ?? "");
                  return (
                    <td
                      key={cell.id}
                      title={cellTitle?.(row.index, columnIndex, value)}
                      className={cn(
                        "whitespace-nowrap border-b border-gray-100 px-3 py-1.5 align-top text-gray-800",
                        isHidden && "line-through decoration-blue-500 decoration-2",
                        cellClassName?.(row.index, columnIndex, value),
                      )}
                    >
                      {flexRender(cell.column.columnDef.cell, cell.getContext())}
                    </td>
                  );
                })}
              </tr>
            );
          })}
        </tbody>
      </table>
      {rows.length === 0 ? (
        <p className="p-4 text-gray-500">Sin filas para mostrar.</p>
      ) : null}
    </div>
  );
}

function HeaderCell({
  entry,
  onRename,
}: {
  entry: TableColumn;
  onRename?: (key: string, name: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState(entry.name);

  useEffect(() => {
    setValue(entry.name);
  }, [entry.name]);

  if (editing && onRename) {
    return (
      <input
        autoFocus
        value={value}
        onChange={(event) => setValue(event.target.value)}
        onBlur={() => {
          setEditing(false);
          if (value !== entry.name) onRename(entry.key, value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") (event.target as HTMLInputElement).blur();
          if (event.key === "Escape") {
            setValue(entry.name);
            setEditing(false);
          }
        }}
        className="w-full min-w-24 rounded border border-blue-400 px-1 py-0.5 text-sm font-semibold"
      />
    );
  }

  const blank = entry.name.trim() === "";
  return (
    <span
      onDoubleClick={() => onRename && setEditing(true)}
      title={onRename ? "Doble clic para renombrar" : undefined}
      className="inline-block min-w-20 cursor-text select-none"
    >
      {blank ? (
        <span className="font-normal italic text-gray-400">Columna</span>
      ) : (
        entry.name
      )}
    </span>
  );
}
