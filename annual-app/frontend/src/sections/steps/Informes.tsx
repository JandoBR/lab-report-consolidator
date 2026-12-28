import { useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronRight, FileText, Search, Trash2, X } from "lucide-react";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { FileDrop, FileRow, basename } from "../../../../../frontend/src/components/FileDrop";
import type { FileError } from "../anla-subterranea-api";
import { fold } from "../../text";

export type FileItem = {
  key: string;
  file: string;
  path: string;
  detail: string;
  /// Other text the search looks at.
  search: string;
};

/// The files of one topic of the report.
export type FileGroup = { title: string; items: FileItem[] };

const isDocx = (path: string) => /\.docx$/i.test(path);

export default function Informes({
  groups,
  problems,
  dragging,
  pending,
  busy,
  onPick,
  onRemovePending,
  onClearPending,
  onAddBatch,
  onRemove,
  onOpen,
  onDismiss,
}: {
  groups: FileGroup[];
  problems: FileError[];
  dragging: boolean;
  pending: string[];
  busy: boolean;
  onPick: () => void;
  onRemovePending: (path: string) => void;
  onClearPending: () => void;
  onAddBatch: () => void;
  onRemove: (keys: string[]) => void;
  onOpen: (path: string) => void;
  onDismiss: (file: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [expanded, setExpanded] = useState<string[]>([]);

  const files = useMemo(() => groups.flatMap((group) => group.items), [groups]);
  const has = files.length > 0;

  // A removed file leaves the selection, so that a later one cannot inherit it.
  useEffect(() => {
    setSelected((current) => current.filter((key) => files.some((item) => item.key === key)));
  }, [files]);

  const existing = useMemo(
    () => new Set(files.map((item) => item.file.toLowerCase())),
    [files],
  );
  const hasPlan = files.some((item) => isDocx(item.file));
  const isRepeated = (path: string) =>
    !isDocx(path) && existing.has(basename(path).toLowerCase());
  const fresh = pending.filter((path) => !isRepeated(path));
  const problemByFile = useMemo(
    () => new Map(problems.map((problem) => [basename(problem.file), problem])),
    [problems],
  );
  const searching = query.trim() !== "";
  const visible = useMemo(() => {
    const needle = fold(query.trim());
    return groups
      .map((group) => ({
        title: group.title,
        all: group.items,
        items: group.items.filter((item) =>
          fold(`${group.title} ${item.file} ${item.search}`).includes(needle),
        ),
      }))
      .filter((group) => group.items.length > 0);
  }, [groups, query]);
  const selectedHere = selected.filter((key) => files.some((item) => item.key === key));
  const allSelected = has && selectedHere.length === files.length;
  const orphanProblems = problems.filter(
    (problem) => !files.some((item) => item.file === basename(problem.file)),
  );

  const toggle = (id: string) =>
    setSelected((current) =>
      current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
    );

  return (
    <div
      className={`fade-in mx-auto grid w-full gap-5 md:items-start ${
        has ? "max-w-6xl md:grid-cols-2" : "max-w-5xl md:grid-cols-[1fr_18rem]"
      }`}
    >
      <div className={`min-w-0 md:col-start-1 ${has ? "md:row-start-2" : "md:row-start-1"}`}>
        <FileDrop dragging={dragging} onPick={onPick} />
      </div>

      {has ? (
        <Card className="min-w-0 p-4 md:col-start-2 md:row-span-3 md:row-start-1">
          <p className="mb-3 text-lg font-semibold text-gray-800">Ya en el proyecto</p>
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
            <span className="text-sm font-semibold text-gray-500">
              Archivos en el proyecto ({files.length})
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setSelected(allSelected ? [] : files.map((item) => item.key))}
                className="text-sm font-medium text-blue-700 hover:underline"
              >
                {allSelected ? "Quitar selección" : "Seleccionar todos"}
              </button>
              <Button
                variant="danger"
                className="px-3 py-1.5 text-sm"
                onClick={() => onRemove(selectedHere)}
                disabled={selectedHere.length === 0 || busy}
              >
                <Trash2 className="h-4 w-4" />
                Quitar seleccionados ({selectedHere.length})
              </Button>
            </div>
          </div>
          <div className="relative mb-2">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-gray-400" />
            <input
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Buscar archivo…"
              className="w-full rounded-lg border border-gray-300 bg-white py-2 pl-9 pr-3 text-sm text-gray-800 outline-none focus:border-blue-400"
            />
          </div>
          {visible.length === 0 ? (
            <p className="rounded-lg border border-dashed border-gray-200 px-3 py-4 text-sm text-gray-500">
              No hay archivos que coincidan con la búsqueda.
            </p>
          ) : (
            <div className="max-h-[30rem] space-y-2 overflow-y-auto pr-1">
              {visible.map((group) => {
                const keys = group.all.map((item) => item.key);
                const whole = keys.every((key) => selected.includes(key));
                const open = searching || expanded.includes(group.title);
                return (
              <div key={group.title} className="overflow-hidden rounded-lg border border-gray-200">
                <div className="flex items-center gap-2 bg-gray-50 px-3 py-2">
                  <input
                    type="checkbox"
                    checked={whole}
                    onChange={() =>
                      setSelected((current) => [
                        ...current.filter((key) => !keys.includes(key)),
                        ...(whole ? [] : keys),
                      ])
                    }
                    aria-label={`Seleccionar ${group.title}`}
                    className="h-4 w-4 shrink-0 accent-blue-700"
                  />
                  <button
                    type="button"
                    aria-expanded={open}
                    onClick={() => {
                      if (searching) return;
                      setExpanded((current) =>
                        current.includes(group.title)
                          ? current.filter((title) => title !== group.title)
                          : [...current, group.title],
                      );
                    }}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  >
                    {open ? (
                      <ChevronDown className="h-4 w-4 shrink-0 text-gray-500" />
                    ) : (
                      <ChevronRight className="h-4 w-4 shrink-0 text-gray-500" />
                    )}
                    <span className="truncate text-sm font-semibold text-gray-700">
                      {group.title}
                    </span>
                    <span className="text-xs text-gray-400">({group.items.length})</span>
                  </button>
                </div>
                {open ? (
                  <ul className="space-y-1 border-t border-gray-100 p-2">
                    {group.items.map((report) => {
                      const problem = problemByFile.get(report.file);
                      const isSelected = selected.includes(report.key);
                      return (
                        <li
                          key={report.key}
                          className={`flex items-center gap-2 rounded-lg px-2 py-1.5 ${
                            isSelected ? "bg-blue-50" : "bg-white"
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={isSelected}
                            onChange={() => toggle(report.key)}
                            aria-label={`Seleccionar ${report.file}`}
                            className="h-4 w-4 shrink-0 accent-blue-700"
                          />
                          <FileText className={`h-4 w-4 shrink-0 ${isDocx(report.file) ? "text-blue-700" : "text-red-600"}`} />
                          <button
                            type="button"
                            onClick={() => onOpen(report.path)}
                            title="Abrir archivo"
                            className="min-w-0 flex-1 truncate text-left text-sm text-gray-700 hover:underline"
                          >
                            {report.file}
                          </button>
                          {problem ? (
                            <span className="flex min-w-0 shrink items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-xs text-amber-800">
                              <span className="min-w-0 truncate" title={problem.message}>
                                {problem.message}
                              </span>
                              <button
                                type="button"
                                onClick={() => onDismiss(problem.file)}
                                className="shrink-0 rounded p-0.5 text-amber-700 hover:bg-amber-100"
                                title="Ocultar aviso"
                                aria-label="Ocultar aviso"
                              >
                                <X className="h-3 w-3" />
                              </button>
                            </span>
                          ) : (
                            <span className="shrink-0 text-xs text-gray-400">
                              {report.detail}
                            </span>
                          )}
                          <button
                            type="button"
                            title="Quitar del proyecto"
                            onClick={() => onRemove([report.key])}
                            disabled={busy}
                            className="shrink-0 rounded p-1 text-gray-400 hover:bg-red-50 hover:text-red-700 disabled:opacity-40"
                          >
                            <Trash2 className="h-4 w-4" />
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                ) : null}
              </div>
                );
              })}
            </div>
          )}
        </Card>
      ) : null}

      {pending.length > 0 ? (
        <Card className={`min-w-0 p-4 md:col-start-1 ${has ? "md:row-start-3" : "md:row-start-2"}`}>
          <div className="mb-2 flex items-center justify-between">
            <span className="text-sm font-semibold text-gray-500">
              {pending.length} {pending.length === 1 ? "archivo" : "archivos"} por añadir
            </span>
            <Button variant="danger" onClick={onClearPending}>
              Quitar todos
            </Button>
          </div>
          <ul className="space-y-2">
            {pending.map((path) => (
              <FileRow
                key={path}
                name={basename(path)}
                note={
                  isRepeated(path)
                    ? "Ya estaba agregado"
                    : isDocx(path) && hasPlan
                      ? "Reemplaza el plan de manejo actual"
                      : undefined
                }
                onRemove={() => onRemovePending(path)}
              />
            ))}
          </ul>
        </Card>
      ) : null}

      <div
        className={`min-w-0 ${
          has
            ? "md:col-start-1 md:row-start-1"
            : "md:col-start-2 md:row-span-2 md:row-start-1 md:sticky md:top-0"
        }`}
      >
        <Card className="space-y-4">
          <div>
            <p className="text-sm font-semibold text-gray-500">Archivos por añadir</p>
            <p className="text-3xl font-bold text-gray-900">{fresh.length}</p>
            {pending.length > 0 && fresh.length === 0 ? (
              <p className="mt-1 text-sm text-amber-700">
                Todos los seleccionados ya estaban agregados al proyecto.
              </p>
            ) : null}
          </div>
          <Button
            className="w-full px-6 py-3 text-lg"
            onClick={onAddBatch}
            disabled={fresh.length === 0 || busy}
          >
            Añadir lote
          </Button>
        </Card>
      </div>

      {orphanProblems.length > 0 ? (
        <ul className="space-y-1 rounded-lg border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-700 md:col-span-2">
          {orphanProblems.map((problem) => (
            <li key={problem.file} className="flex items-start justify-between gap-2">
              <span className="min-w-0 break-words">{problem.message}</span>
              <button
                type="button"
                onClick={() => onDismiss(problem.file)}
                className="shrink-0 rounded px-2 py-0.5 text-xs font-semibold text-red-800 hover:bg-red-100"
              >
                Descartar
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
