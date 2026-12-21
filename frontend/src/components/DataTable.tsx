import { flexRender, getCoreRowModel, useReactTable } from "@tanstack/react-table";
import type { ColumnDef } from "@tanstack/react-table";
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { ReactNode, RefObject } from "react";
import type { SettingsValue } from "../lib/types";
import { cn } from "../lib/utils";
import { useArrowScroll } from "../lib/useArrowScroll";
import { CellText, wrapsCell } from "./CellText";

export type TableColumn = { key: string; name: string };

export type CellEdit = {
  value?: string;
  placeholder?: string;
  options?: { value: string; label: string }[];
  ariaLabel?: string;
  onCommit: (value: string) => void;
};

/// Tables of this many rows or more draw only the rows that are on screen.
/// Below that, drawing all of them is cheap and there is nothing to gain.
const VIRTUALIZE_FROM = 150;
/// Rows kept drawn above and below the ones on screen, so a fast scroll does
/// not reach the end of what is drawn.
const OVERSCAN = 12;

export const DataTable = memo(function DataTable({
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
  cellEditor,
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
  cellEditor?: (
    rowIndex: number,
    columnIndex: number,
    value: string,
  ) => CellEdit | undefined;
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

  const keyFor = useCallback(
    (columnId: string) => {
      const index = Number(columnId.replace("c", ""));
      return columns[index]?.key ?? columnId;
    },
    [columns],
  );

  // Long values wrap (see `CellText`), which gives rows different heights: the
  // virtualized path assumes one height for all of them, so it is only used
  // when no cell of the table wraps.
  const wraps = useMemo(
    () => rows.some((row) => row.some((value) => wrapsCell(String(value ?? "")))),
    [rows],
  );

  const tableColumns = useMemo<ColumnDef<Record<string, SettingsValue>>[]>(
    () =>
      columns.map((entry, index) => {
        const column: ColumnDef<Record<string, SettingsValue>> = {
          id: `c${index}`,
          accessorKey: `c${index}`,
          header: () => (
            <>
              <HeaderCell
                entry={entry}
                onRename={onRename}
                onEditing={setEditingHeader}
              />
              {headerSuffix?.(index)}
            </>
          ),
        };
        if (wraps) {
          column.cell = (info) => (
            <CellText value={String(info.getValue() ?? "")} />
          );
        }
        return column;
      }),
    [columns, onRename, headerSuffix, wraps],
  );

  const table = useReactTable({
    data,
    columns: tableColumns,
    getCoreRowModel: getCoreRowModel(),
  });

  const hidden = useMemo(() => new Set(hiddenRows ?? []), [hiddenRows]);

  // ---------------------------------------------------------------------
  // Rows drawn: all of them, or only the ones on screen when the table is
  // long. The rows that are not drawn leave their space in two empty rows,
  // one at each end.
  // ---------------------------------------------------------------------
  const [rowHeight, setRowHeight] = useState(0);
  // Widths of the columns, measured once with every row drawn: with only the
  // rows on screen the browser would size the columns from those rows, and
  // they would move while scrolling.
  const [widths, setWidths] = useState<number[] | null>(null);
  const [editingHeader, setEditingHeader] = useState(false);
  const [editing, setEditing] = useState<{
    row: number;
    column: number;
    initial: string;
    text: string;
  } | null>(null);
  const skipCommit = useRef(false);

  // New data (or another set of columns): measure again. The signature keeps
  // this from firing when the parent only passes new function identities.
  const columnSignature = useMemo(
    () =>
      `${onToggleRow ? "1" : "0"}\u001f${columns
        .map((column) => `${column.key}\u001f${column.name}`)
        .join("\u001e")}`,
    [columns, onToggleRow],
  );
  useLayoutEffect(() => {
    setWidths(null);
  }, [rows, columnSignature]);
  // Renaming a header shows a field that makes its column wider: while it is
  // open the browser sizes the columns again, as it always did.
  useLayoutEffect(() => {
    setWidths(null);
  }, [editingHeader]);

  const measuring =
    rows.length >= VIRTUALIZE_FROM &&
    !wraps &&
    (widths === null || rowHeight <= 0 || editingHeader);

  useLayoutEffect(() => {
    if (!measuring) return;
    const row = scrollRef.current?.querySelector("tbody tr");
    if (!row) return;
    const next = Array.from(row.children, (cell) =>
      cell.getBoundingClientRect().width,
    );
    const height = row.getBoundingClientRect().height;
    setRowHeight((previous) =>
      Math.abs(previous - height) < 0.5 ? previous : height,
    );
    setWidths((previous) =>
      previous !== null &&
      previous.length === next.length &&
      previous.every((value, index) => Math.abs(value - next[index]) < 0.5)
        ? previous
        : next,
    );
  });

  // A wider or narrower window changes the column widths: measure again.
  useLayoutEffect(() => {
    if (widths === null) return;
    const host = scrollRef.current;
    if (!host) return;
    let width = host.clientWidth;
    const observer = new ResizeObserver(() => {
      if (host.clientWidth === width) return;
      width = host.clientWidth;
      setWidths(null);
    });
    observer.observe(host);
    return () => observer.disconnect();
  }, [widths]);

  const virtualize = rows.length >= VIRTUALIZE_FROM && !measuring && !wraps;
  const { start, end, onScroll } = useRowWindow(
    scrollRef,
    rows.length,
    rowHeight,
    virtualize,
  );

  const rowModel = table.getRowModel().rows;
  const from = virtualize ? start : 0;
  const to = virtualize ? end : rows.length;
  const visibleRows =
    from === 0 && to === rowModel.length ? rowModel : rowModel.slice(from, to);
  const columnCount = columns.length + (onToggleRow ? 1 : 0);

  return (
    <div
      ref={scrollRef}
      onScroll={onScroll}
      className="h-full overflow-auto rounded-lg border border-gray-200"
    >
      <table
        className="w-full border-collapse text-sm"
        style={virtualize ? { tableLayout: "fixed" } : undefined}
      >
        {virtualize && widths ? (
          <colgroup>
            {widths.map((width, index) => (
              <col key={index} style={{ width }} />
            ))}
          </colgroup>
        ) : null}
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
          <SpacerRow height={virtualize ? from * rowHeight : 0} colSpan={columnCount} />
          {visibleRows.map((row) => {
            const isHidden = hidden.has(row.index);
            return (
              <tr
                key={row.id}
                className={cn(
                  isHidden
                    ? "bg-blue-50"
                    : row.index % 2 === 0
                      ? "bg-white"
                      : "bg-gray-50",
                )}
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
                  const edit = cellEditor?.(row.index, columnIndex, value);
                  const isEditing =
                    edit !== undefined &&
                    editing?.row === row.index &&
                    editing?.column === columnIndex;
                  return (
                    <td
                      key={cell.id}
                      title={
                        cellTitle?.(row.index, columnIndex, value) ??
                        (edit ? "Clic para escribir" : undefined)
                      }
                      onClick={
                        edit && !isEditing
                          ? () => {
                              skipCommit.current = false;
                              const initial = edit.value ?? value;
                              setEditing({
                                row: row.index,
                                column: columnIndex,
                                initial,
                                text: initial,
                              });
                            }
                          : undefined
                      }
                      className={cn(
                        "whitespace-nowrap border-b border-gray-100 px-3 py-1.5 text-gray-800",
                        wraps && "align-top",
                        isHidden && "line-through decoration-blue-500 decoration-2",
                        edit &&
                          !isHidden &&
                          "cursor-text bg-white hover:ring-1 hover:ring-inset hover:ring-blue-300",
                        cellClassName?.(row.index, columnIndex, value),
                      )}
                    >
                      {isEditing && edit && editing ? (
                        edit.options ? (
                          <select
                            autoFocus
                            aria-label={edit.ariaLabel}
                            value={editing.text}
                            onChange={(event) => {
                              const next = event.target.value;
                              setEditing(null);
                              if (next !== editing.initial) {
                                edit.onCommit(next);
                              }
                            }}
                            onBlur={() => {
                              if (skipCommit.current) {
                                skipCommit.current = false;
                                return;
                              }
                              setEditing(null);
                            }}
                            onKeyDown={(event) => {
                              if (event.key === "Escape") {
                                skipCommit.current = true;
                                setEditing(null);
                              }
                            }}
                            className="w-48 rounded border border-blue-500 bg-white px-1 py-0.5 text-sm"
                          >
                            {edit.options.map((option) => (
                              <option key={option.value} value={option.value}>
                                {option.label}
                              </option>
                            ))}
                          </select>
                        ) : (
                          <input
                            autoFocus
                            aria-label={edit.ariaLabel}
                            value={editing.text}
                            placeholder={edit.placeholder}
                            onChange={(event) =>
                              setEditing((current) =>
                                current ? { ...current, text: event.target.value } : current,
                              )
                            }
                            onBlur={() => {
                              if (skipCommit.current) {
                                skipCommit.current = false;
                                return;
                              }
                              const next = editing.text.trim();
                              setEditing(null);
                              if (next !== editing.initial) {
                                edit.onCommit(next);
                              }
                            }}
                            onKeyDown={(event) => {
                              if (event.key === "Enter") {
                                (event.target as HTMLInputElement).blur();
                              }
                              if (event.key === "Escape") {
                                skipCommit.current = true;
                                setEditing(null);
                              }
                            }}
                            className="w-40 rounded border border-blue-500 bg-white px-1 py-0.5 text-sm"
                          />
                        )
                      ) : (
                        flexRender(cell.column.columnDef.cell, cell.getContext())
                      )}
                    </td>
                  );
                })}
              </tr>
            );
          })}
          <SpacerRow
            height={virtualize ? (rows.length - to) * rowHeight : 0}
            colSpan={columnCount}
          />
        </tbody>
      </table>
      {rows.length === 0 ? (
        <p className="p-4 text-gray-500">Sin filas para mostrar.</p>
      ) : null}
    </div>
  );
});

/// Leaves the space of the rows that are not drawn.
function SpacerRow({ height, colSpan }: { height: number; colSpan: number }) {
  if (height <= 0) return null;
  return (
    <tr aria-hidden="true">
      <td colSpan={colSpan} style={{ height, padding: 0, border: 0 }} />
    </tr>
  );
}

type RowWindow = { start: number; end: number; onScroll: () => void };

/// Which rows of a table whose rows all have the same height are on screen.
/// It only renders again when another row enters the window: between two rows
/// the browser scrolls on its own.
function useRowWindow(
  scrollRef: RefObject<HTMLElement | null>,
  count: number,
  rowHeight: number,
  active: boolean,
): RowWindow {
  const [viewport, setViewport] = useState({ top: 0, height: 0 });

  const sync = useCallback(() => {
    const host = scrollRef.current;
    if (!host) return;
    const top = host.scrollTop;
    const height = host.clientHeight;
    setViewport((previous) => {
      const sameRow =
        rowHeight > 0 &&
        Math.floor(previous.top / rowHeight) === Math.floor(top / rowHeight);
      if (sameRow && previous.height === height) return previous;
      return { top, height };
    });
  }, [rowHeight, scrollRef]);

  useLayoutEffect(() => {
    if (!active) return;
    sync();
    const host = scrollRef.current;
    if (!host) return;
    const observer = new ResizeObserver(sync);
    observer.observe(host);
    return () => observer.disconnect();
  }, [active, scrollRef, sync]);

  if (!active || rowHeight <= 0) {
    return { start: 0, end: count, onScroll: sync };
  }
  const start = Math.max(0, Math.floor(viewport.top / rowHeight) - OVERSCAN);
  const end = Math.min(
    count,
    start + Math.ceil(viewport.height / rowHeight) + 1 + 2 * OVERSCAN,
  );
  return { start, end, onScroll: sync };
}

function HeaderCell({
  entry,
  onRename,
  onEditing,
}: {
  entry: TableColumn;
  onRename?: (key: string, name: string) => void;
  onEditing: (editing: boolean) => void;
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
          onEditing(false);
          if (value !== entry.name) onRename(entry.key, value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") (event.target as HTMLInputElement).blur();
          if (event.key === "Escape") {
            setValue(entry.name);
            setEditing(false);
            onEditing(false);
          }
        }}
        className="w-full min-w-24 rounded border border-blue-400 px-1 py-0.5 text-sm font-semibold"
      />
    );
  }

  const blank = entry.name.trim() === "";
  return (
    <span
      onDoubleClick={() => {
        if (!onRename) return;
        setEditing(true);
        onEditing(true);
      }}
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
