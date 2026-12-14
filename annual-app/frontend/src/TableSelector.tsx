import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { cn } from "../../../frontend/src/lib/utils";
import { Button } from "../../../frontend/src/components/ui";

export type TableOption = {
  name: string;
  rows: number;
  errors: number;
  emptyRequired: number;
};

const SEARCH_FROM = 8;

export function TableSelector({
  tables,
  selected,
  onSelect,
}: {
  tables: TableOption[];
  selected: number;
  onSelect: (index: number) => void;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(selected);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);

  const current = tables[selected];
  const searchable = tables.length > SEARCH_FROM;

  const shown = useMemo(() => {
    const text = query.trim().toLowerCase();
    return tables
      .map((table, index) => ({ table, index }))
      .filter(({ table }) => text === "" || table.name.toLowerCase().includes(text));
  }, [tables, query]);

  useEffect(() => {
    if (!open) return;
    setActive(selected);
    setQuery("");
    const frame = requestAnimationFrame(() => {
      if (search.current) search.current.focus();
      else list.current?.focus();
    });
    const away = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("mousedown", away);
    };
  }, [open, selected]);

  useEffect(() => {
    if (!open) return;
    const row = list.current?.querySelector<HTMLElement>('[data-active="true"]');
    row?.scrollIntoView({ block: "nearest" });
  }, [open, active]);

  if (!current) return null;

  const pick = (index: number) => {
    onSelect(index);
    setOpen(false);
    trigger.current?.focus();
  };

  const keys = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      setOpen(false);
      trigger.current?.focus();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (shown.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActive((prev) => Math.min(shown.length - 1, Math.max(0, prev + step)));
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const hit = shown[active];
      if (hit) pick(hit.index);
    }
  };

  return (
    <div ref={root} className="relative flex shrink-0 items-center gap-1">
      <button
        type="button"
        ref={trigger}
        onClick={() => setOpen((value) => !value)}
        title={current.name}
        aria-haspopup="listbox"
        aria-expanded={open}
        className={cn(
          "flex max-w-[22rem] items-center gap-1.5 rounded-lg border border-gray-300 bg-white px-3 py-1.5 text-sm text-gray-700",
          open ? "border-blue-600 bg-blue-50" : "hover:bg-gray-50",
        )}
      >
        <span className="min-w-0 truncate font-semibold">{current.name}</span>
        <span className="shrink-0 text-gray-400">·</span>
        <span className="shrink-0 tabular-nums text-gray-500">{current.rows}</span>
        <ChevronDown className="h-4 w-4 shrink-0 text-gray-400" />
      </button>

      <Button
        variant="secondary"
        className="px-2 py-1.5 text-sm"
        aria-label="Tabla anterior"
        title="Tabla anterior"
        disabled={selected === 0}
        onClick={() => onSelect(selected - 1)}
      >
        <ChevronLeft className="h-4 w-4" />
      </Button>
      <Button
        variant="secondary"
        className="px-2 py-1.5 text-sm"
        aria-label="Tabla siguiente"
        title="Tabla siguiente"
        disabled={selected >= tables.length - 1}
        onClick={() => onSelect(selected + 1)}
      >
        <ChevronRight className="h-4 w-4" />
      </Button>

      {open ? (
        <div
          className="absolute left-0 top-full z-30 mt-1 w-[26rem] max-w-[90vw] overflow-hidden rounded-lg border border-gray-200 bg-white shadow-lg"
          onKeyDown={keys}
        >
          {searchable ? (
            <div className="border-b border-gray-100 p-2">
              <input
                ref={search}
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                  setActive(0);
                }}
                placeholder="Buscar tabla…"
                aria-label="Buscar tabla"
                className="w-full rounded-lg border border-gray-300 px-2 py-1.5 text-sm outline-none focus:border-blue-600"
              />
            </div>
          ) : null}
          <ul
            ref={list}
            role="listbox"
            tabIndex={-1}
            aria-label="Tablas del entregable"
            className="max-h-[60vh] overflow-auto py-1 outline-none"
          >
            {shown.length === 0 ? (
              <li className="px-3 py-2 text-sm text-gray-500">Ninguna tabla coincide.</li>
            ) : null}
            {shown.map(({ table, index }, position) => (
              <li key={table.name}>
                <button
                  type="button"
                  role="option"
                  aria-selected={index === selected}
                  data-active={position === active}
                  onClick={() => pick(index)}
                  onMouseEnter={() => setActive(position)}
                  className={cn(
                    "flex w-full items-center gap-2 px-3 py-1.5 text-left text-sm",
                    index === selected
                      ? "bg-blue-50 font-semibold text-blue-800"
                      : position === active
                        ? "bg-gray-100 text-gray-800"
                        : "text-gray-700",
                  )}
                >
                  <span className="min-w-0 flex-1 truncate">{table.name}</span>
                  {table.errors > 0 ? (
                    <span
                      title={`${table.errors} error(es)`}
                      className="h-2 w-2 shrink-0 rounded-full bg-red-500"
                    />
                  ) : null}
                  {table.emptyRequired > 0 ? (
                    <span
                      title={`${table.emptyRequired} obligatorias vacías`}
                      className="shrink-0 rounded bg-amber-100 px-1.5 text-xs font-semibold text-amber-900"
                    >
                      {table.emptyRequired}
                    </span>
                  ) : null}
                  <span className="w-10 shrink-0 text-right tabular-nums text-xs text-gray-500">
                    {table.rows}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
