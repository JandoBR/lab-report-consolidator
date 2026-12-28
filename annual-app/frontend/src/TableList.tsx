import { useMemo, useState } from "react";
import { ChevronRight, ChevronsDown, ChevronsUp } from "lucide-react";
import { Button } from "../../../frontend/src/components/ui";
import { cn } from "../../../frontend/src/lib/utils";
import { fold } from "./text";

export type TableItem = {
  key: string;
  name: string;
  /// Name of the exported file, when it says more than `name`.
  file?: string;
  rows: number;
  errors?: number;
  emptyRequired?: number;
};

export type TableSection = { title: string; items: TableItem[] };

/// Side list of the tables by topic, like the «Consolidado» view of the main app.
export function TableList({
  sections,
  selected,
  onSelect,
}: {
  sections: TableSection[];
  selected: string;
  onSelect: (key: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const needle = fold(query.trim());

  const shown = useMemo(
    () =>
      sections
        .map((section) => ({
          ...section,
          items: fold(section.title).includes(needle)
            ? section.items
            : section.items.filter((item) => fold(`${item.name} ${item.file ?? ""}`).includes(needle)),
        }))
        .filter((section) => section.items.length > 0),
    [sections, needle],
  );

  const toggle = (title: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (!next.delete(title)) next.add(title);
      return next;
    });

  return (
    <nav aria-label="Tablas" className="flex min-h-0 flex-col">
      <div className="mb-3 flex shrink-0 items-center gap-1.5">
        <input
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Buscar tabla…"
          aria-label="Buscar tabla"
          className="min-w-0 flex-1 rounded-lg border border-gray-300 bg-white px-3 py-1.5 text-sm"
        />
        <button
          type="button"
          title="Expandir todo"
          aria-label="Expandir todo"
          onClick={() => setCollapsed(new Set())}
          className="shrink-0 rounded-lg border border-gray-200 p-1.5 text-gray-500 hover:bg-gray-100"
        >
          <ChevronsDown className="h-4 w-4" />
        </button>
        <button
          type="button"
          title="Contraer todo"
          aria-label="Contraer todo"
          onClick={() => setCollapsed(new Set(sections.map((section) => section.title)))}
          className="shrink-0 rounded-lg border border-gray-200 p-1.5 text-gray-500 hover:bg-gray-100"
        >
          <ChevronsUp className="h-4 w-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {shown.map((section) => {
          const open = needle !== "" || !collapsed.has(section.title);
          return (
            <div key={section.title} className="mb-3">
              <button
                type="button"
                aria-expanded={open}
                onClick={() => toggle(section.title)}
                className="sticky top-0 z-10 flex w-full items-center gap-2 rounded-lg border border-gray-200 bg-white px-3 py-2 text-left text-xs font-semibold uppercase tracking-wide text-gray-500 hover:bg-gray-100"
              >
                <ChevronRight
                  className={cn(
                    "h-3.5 w-3.5 shrink-0 text-gray-400 transition-transform",
                    open && "rotate-90",
                  )}
                />
                {section.title}
                <span className="ml-auto shrink-0 rounded bg-gray-100 px-2 py-0.5 text-gray-500">
                  {section.items.length}
                </span>
              </button>
              {open ? (
                <ul className="mt-1 space-y-1">
                  {section.items.map((item) => (
                    <li key={item.key}>
                      <Button
                        variant="ghost"
                        aria-current={item.key === selected ? "true" : undefined}
                        onClick={() => onSelect(item.key)}
                        className={cn(
                          "w-full flex-col items-start gap-0.5 px-3 py-2 text-left text-sm",
                          item.key === selected && "bg-blue-100",
                        )}
                      >
                        <span>
                          {item.name} · {item.rows} {item.rows === 1 ? "fila" : "filas"}
                        </span>
                        {item.file ? (
                          <span className="max-w-full break-all text-xs font-normal text-gray-500">
                            {item.file}
                          </span>
                        ) : null}
                        {item.errors || item.emptyRequired ? (
                          <span className="flex flex-wrap gap-1 text-xs">
                            {item.errors ? (
                              <span className="rounded bg-red-100 px-1.5 text-red-800">
                                {item.errors} por corregir
                              </span>
                            ) : null}
                            {item.emptyRequired ? (
                              <span className="rounded bg-amber-100 px-1.5 text-amber-900">
                                {item.emptyRequired} {item.emptyRequired === 1 ? "vacía" : "vacías"}
                              </span>
                            ) : null}
                          </span>
                        ) : null}
                      </Button>
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          );
        })}
        {shown.length === 0 ? (
          <p className="px-2 py-4 text-sm text-gray-500">Sin tablas para «{query}».</p>
        ) : null}
      </div>
    </nav>
  );
}
