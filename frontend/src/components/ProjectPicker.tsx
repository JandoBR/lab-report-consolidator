import { useEffect, useState } from "react";
import { ChevronRight, FolderOpen, Plus, Trash2 } from "lucide-react";
import type { ProjectMeta } from "../lib/types";
import { pickOutputPath } from "../lib/api";
import { askToConfirm } from "./ConfirmDialog";
import { SCALE_OPTIONS } from "../lib/uiScale";
import { Button, Card, Spinner } from "./ui";

function formatDate(seconds: number): string {
  if (!seconds) return "";
  const date = new Date(seconds * 1000);
  return date.toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

function message(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}

export function ProjectPicker({
  projects,
  busy,
  scale,
  onScaleChange,
  onOpen,
  onCreate,
  onDelete,
  title = "Consucaribe",
  description = "Extrae las tablas de resultados de tus informes y agrúpalas por proyecto. Los informes se acumulan a medida que llegan.",
  namePlaceholder = "P. ej. Sample 2026",
  outputLabel = "Excel de salida",
  outputPlaceholder = "Elige dónde guardar el .xlsx",
  outputEditable = false,
  onPickOutput = pickOutputPath,
  defaultOutput,
  createLabel = "Crear proyecto",
  emptyText = "Todavía no hay proyectos. Crea uno para empezar.",
}: {
  projects: ProjectMeta[];
  busy: boolean;
  scale: number;
  onScaleChange: (value: number) => void;
  onOpen: (id: string) => void;
  onCreate: (name: string, output: string) => void;
  onDelete: (id: string) => void;
  title?: string;
  description?: string;
  namePlaceholder?: string;
  outputLabel?: string;
  outputPlaceholder?: string;
  outputEditable?: boolean;
  onPickOutput?: () => Promise<string | null>;
  defaultOutput?: (name: string) => Promise<string>;
  createLabel?: string;
  emptyText?: string;
}) {
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [output, setOutput] = useState("");
  const [outputTouched, setOutputTouched] = useState(false);
  const [pickError, setPickError] = useState("");

  const canCreate = name.trim() !== "" && output.trim() !== "" && !busy;
  const open = (id: string) => {
    if (!busy) onOpen(id);
  };

  useEffect(() => {
    if (!creating || !defaultOutput || outputTouched) return;
    const trimmed = name.trim();
    if (!trimmed) return;
    let live = true;
    const timer = setTimeout(() => {
      defaultOutput(trimmed)
        .then((path) => {
          if (live) setOutput(path);
        })
        .catch(() => undefined);
    }, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [name, creating, defaultOutput, outputTouched]);

  const closeForm = () => {
    setCreating(false);
    setPickError("");
  };

  return (
    <div className="flex min-h-full justify-center overflow-y-auto bg-gray-50 p-6 sm:p-10">
      <div className="w-full max-w-3xl space-y-6">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <h1 className="text-2xl font-bold text-gray-900">{title}</h1>
            <p className="text-gray-500">{description}</p>
          </div>
          <label className="flex shrink-0 items-center gap-2 text-sm text-gray-600">
            Tamaño
            <select
              value={scale}
              onChange={(event) => onScaleChange(Number(event.target.value))}
              className="rounded-lg border border-gray-300 bg-white px-2 py-1.5 text-sm"
            >
              {SCALE_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
        </div>

        <Card>
          <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-lg font-bold text-gray-900">Tus proyectos</h2>
            <Button
              variant="secondary"
              onClick={() => {
                if (creating) {
                  setCreating(false);
                  return;
                }
                setOutputTouched(false);
                setPickError("");
                setCreating(true);
              }}
              disabled={busy}
            >
              <Plus className="h-4 w-4" /> Nuevo proyecto
            </Button>
          </div>

          {creating ? (
            <div className="mb-5 space-y-3 rounded-lg border border-blue-200 bg-blue-50 p-4">
              <label className="block">
                <span className="mb-1 block text-sm font-semibold text-gray-700">
                  Nombre
                </span>
                <input
                  autoFocus
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder={namePlaceholder}
                  className="w-full rounded-lg border border-gray-300 px-3 py-2 text-base outline-none focus:border-blue-500 focus:ring-2 focus:ring-blue-200"
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-sm font-semibold text-gray-700">
                  {outputLabel}
                </span>
                <div className="flex items-center gap-2">
                  <input
                    readOnly={!outputEditable}
                    value={output}
                    onChange={(event) => {
                      setOutput(event.target.value);
                      setOutputTouched(true);
                    }}
                    placeholder={outputPlaceholder}
                    spellCheck={false}
                    className="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-base text-gray-700"
                  />
                  <Button
                    variant="secondary"
                    onClick={async () => {
                      try {
                        const path = await onPickOutput();
                        if (path) setOutput(path);
                        setPickError("");
                      } catch (e) {
                        setPickError(
                          `No se pudo abrir el selector de carpetas: ${message(e)}`,
                        );
                      }
                    }}
                    disabled={busy}
                  >
                    Elegir…
                  </Button>
                </div>
                {pickError ? <p className="mt-1 text-sm text-red-700">{pickError}</p> : null}
              </label>
              <div className="flex justify-end gap-2">
                <Button variant="ghost" onClick={closeForm} disabled={busy}>
                  Cancelar
                </Button>
                <Button
                  onClick={() => onCreate(name.trim(), output)}
                  disabled={!canCreate}
                >
                  {createLabel}
                </Button>
              </div>
            </div>
          ) : null}

          {busy ? (
            <div className="mb-4 flex justify-center">
              <Spinner label="Abriendo…" />
            </div>
          ) : null}

          {projects.length === 0 ? (
            <p className="py-6 text-center text-gray-500">{emptyText}</p>
          ) : (
            <ul className="space-y-2">
              {projects.map((project) => (
                <li key={project.id}>
                  <div className="group flex items-center gap-2 rounded-xl border border-gray-200 bg-white px-3 py-3 transition-colors hover:border-blue-300 hover:bg-blue-50/40">
                    <button
                      type="button"
                      onClick={() => open(project.id)}
                      disabled={busy}
                      className="flex min-w-0 flex-1 items-center gap-3 text-left outline-none focus-visible:ring-2 focus-visible:ring-blue-400 disabled:cursor-not-allowed"
                    >
                      <FolderOpen className="h-6 w-6 shrink-0 text-blue-700" />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-semibold text-gray-900">
                          {project.name}
                        </span>
                        <span className="block truncate text-sm text-gray-500">
                          {project.output}
                        </span>
                      </span>
                      <span className="hidden shrink-0 text-xs text-gray-400 sm:block">
                        {formatDate(project.updated)}
                      </span>
                      <ChevronRight className="h-5 w-5 shrink-0 text-gray-300 transition-transform group-hover:translate-x-0.5 group-hover:text-blue-700" />
                    </button>
                    <button
                      type="button"
                      title="Eliminar proyecto"
                      onClick={async () => {
                        if (
                          await askToConfirm(
                            `¿Eliminar el proyecto "${project.name}"? Se borran las copias de los informes y los datos del proyecto. El Excel ya generado no se borra.`,
                            "Eliminar",
                          )
                        ) {
                          onDelete(project.id);
                        }
                      }}
                      disabled={busy}
                      className="shrink-0 rounded p-2 text-gray-400 transition-colors hover:bg-red-50 hover:text-red-700 disabled:opacity-40"
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>
    </div>
  );
}
