import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import { Button, Card, Spinner } from "../../../../frontend/src/components/ui";
import {
  defaultExportDir,
  errorMessage,
  openPath,
  revealPath,
  setProjectOutput,
} from "../api";
import type { SectionProps } from "./types";
import Datos from "./steps/Datos";
import Exportar from "./steps/Exportar";
import Informes from "./steps/Informes";
import Revision from "./steps/Revision";
import {
  addReports,
  buildTables,
  clearReports,
  emptyAnlaSection,
  exportConflict,
  exportError,
  exportTables,
  getOptions,
  listReports,
  removeReport,
  startupFolder,
  type AnlaProjectInfo,
  type AnlaSectionData,
  type BuildResult,
  type FileError,
  type Options,
  type ReportView,
} from "./anla-subterranea-api";

export default function AnlaSubterranea({
  common,
  onCommonChange,
  data: saved,
  onChange,
  step,
  onStep,
  onMaxStep,
  exportDir,
  notices,
}: SectionProps) {
  const data = useMemo(
    () => ({ ...emptyAnlaSection, ...(saved as Partial<AnlaSectionData>) }),
    [saved],
  );
  const info = useMemo<AnlaProjectInfo>(() => ({ ...common, ...data }), [common, data]);

  const [options, setOptions] = useState<Options | null>(null);
  const [reports, setReports] = useState<ReportView[]>([]);
  const [problems, setProblems] = useState<FileError[]>(() => notices ?? []);
  const [result, setResult] = useState<BuildResult | null>(null);
  const [dest, setDest] = useState(exportDir ?? "");
  const [savedFiles, setSavedFiles] = useState<string[]>([]);
  const [analyzing, setAnalyzing] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState("");
  const [dragging, setDragging] = useState(false);
  const [ready, setReady] = useState(false);
  const buildSeq = useRef(0);
  const generation = useRef(0);
  const addSeq = useRef(0);
  const reading = useRef(0);
  const startupDone = useRef(false);
  const initialReports = useRef<number | null>(null);

  useEffect(() => {
    Promise.all([listReports(), getOptions()])
      .then(([current, opts]) => {
        setReports(current);
        initialReports.current = current.length;
        setOptions(opts);
      })
      .catch((e) => setError(`No se pudieron cargar los datos de la sección: ${errorMessage(e)}`))
      .finally(() => setReady(true));
  }, []);

  useEffect(() => {
    if (exportDir) {
      setDest(exportDir);
      return;
    }
    defaultExportDir()
      .then(setDest)
      .catch((e) => setError(`No se pudo encontrar la carpeta para guardar: ${errorMessage(e)}`));
  }, [exportDir]);

  const add = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return;
    const seq = ++addSeq.current;
    const started = generation.current;
    reading.current += 1;
    setAnalyzing(true);
    setError("");
    try {
      const added = await addReports(paths);
      if (seq !== addSeq.current || started !== generation.current) return;
      setReports(added.reports);
      const addedFiles = new Set(added.reports.map((r) => r.path));
      setProblems((prev) => {
        const merged = new Map(
          prev.filter((p) => !addedFiles.has(p.file)).map((p) => [p.file, p]),
        );
        for (const problem of added.errors) merged.set(problem.file, problem);
        return [...merged.values()];
      });
    } catch (e) {
      if (started === generation.current) {
        setError(`No se pudieron leer los informes: ${errorMessage(e)}`);
      }
    } finally {
      reading.current -= 1;
      if (reading.current === 0) setAnalyzing(false);
    }
  }, []);

  const dismiss = (file: string) =>
    setProblems((prev) => prev.filter((p) => p.file !== file));

  useEffect(() => {
    if (!ready || startupDone.current) return;
    startupDone.current = true;
    if ((initialReports.current ?? 0) > 0) return;
    void startupFolder()
      .then((paths) => (paths.length > 0 ? add(paths) : undefined))
      .catch(() => undefined);
  }, [ready, add]);

  useEffect(() => {
    let off: (() => void) | undefined;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        const kind = event.payload.type;
        if (kind === "over" || kind === "enter") setDragging(true);
        else setDragging(false);
        if (kind === "drop") void add(event.payload.paths);
      })
      .then((fn) => (off = fn))
      .catch((e) => setError(`No se pudo activar arrastrar y soltar: ${errorMessage(e)}`));
    return () => off?.();
  }, [add]);

  useEffect(() => {
    if (!ready) return;
    const seq = ++buildSeq.current;
    const timer = setTimeout(() => {
      buildTables(info)
        .then((next) => {
          if (seq === buildSeq.current) setResult(next);
        })
        .catch((e) => {
          if (seq === buildSeq.current) setError(`No se pudieron construir las tablas: ${errorMessage(e)}`);
        });
    }, 250);
    return () => {
      clearTimeout(timer);
      buildSeq.current += 1;
    };
  }, [info, reports, ready]);

  const maxStep = reports.length === 0 ? 1 : result ? 4 : 2;

  useEffect(() => {
    onMaxStep(maxStep);
  }, [maxStep, onMaxStep]);

  const pick = async () => {
    try {
      const chosen = await open({ multiple: true, filters: [{ name: "Informes PDF", extensions: ["pdf"] }] });
      if (chosen) await add(Array.isArray(chosen) ? chosen : [chosen]);
    } catch (e) {
      setError(`No se pudo abrir el selector de archivos: ${errorMessage(e)}`);
    }
  };

  const clear = async () => {
    generation.current += 1;
    setError("");
    setProblems([]);
    try {
      await clearReports();
      setReports([]);
    } catch (e) {
      setError(`No se pudieron quitar los informes: ${errorMessage(e)}`);
    }
  };

  const remove = async (id: number) => {
    setError("");
    try {
      setReports(await removeReport(id));
    } catch (e) {
      setError(`No se pudo quitar el informe: ${errorMessage(e)}`);
    }
  };

  const exportAll = async () => {
    const dir = dest.trim();
    if (dir === "") return;
    setExporting(true);
    setError("");
    setSavedFiles([]);
    try {
      let overwrite = false;
      for (;;) {
        try {
          const files = await exportTables(info, dir, overwrite);
          setSavedFiles(files);
          void setProjectOutput(dir).catch(() => undefined);
          break;
        } catch (e) {
          const existing = exportConflict(e);
          if (existing && existing.length > 0 && !overwrite) {
            const replace = await ask(`Ya existen: ${existing.join(", ")}. ¿Reemplazar?`, {
              title: "Archivos existentes",
              kind: "warning",
              okLabel: "Reemplazar",
              cancelLabel: "Cancelar",
            });
            if (replace) {
              overwrite = true;
              continue;
            }
            break;
          }
          setError(exportError(e));
          break;
        }
      }
    } finally {
      setExporting(false);
    }
  };

  const openSaved = (path: string) =>
    void openPath(path).catch((e) => setError(errorMessage(e)));
  const revealSaved = (path: string) =>
    void revealPath(path).catch((e) => setError(errorMessage(e)));

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      {error ? (
        <div
          role="alert"
          className="flex shrink-0 items-start justify-between gap-4 border-b border-red-200 bg-red-50 px-6 py-3 text-red-800"
        >
          <div className="min-w-0 break-words">{error}</div>
          <button
            type="button"
            onClick={() => setError("")}
            className="shrink-0 rounded p-1 text-red-700 hover:bg-red-100"
            title="Cerrar aviso"
            aria-label="Cerrar aviso"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      ) : null}

      <main className="min-h-0 min-w-0 flex-1 overflow-y-auto overflow-x-hidden p-6">
        {step === 1 ? (
          <Informes
            reports={reports}
            problems={problems}
            dragging={dragging}
            onPick={() => void pick()}
            onRemove={(id) => void remove(id)}
            onClear={() => void clear()}
            onDismiss={dismiss}
            onContinue={() => onStep(2)}
          />
        ) : null}

        {step === 2 ? (
          <Datos
            common={common}
            onCommonChange={onCommonChange}
            data={data}
            onChange={onChange}
            options={options}
            points={result?.points ?? []}
            onBack={() => onStep(1)}
            onContinue={() => onStep(3)}
          />
        ) : null}

        {step >= 3 ? (
          reports.length === 0 ? (
            <Card className="fade-in mx-auto flex w-full max-w-2xl flex-col items-center justify-center gap-4 p-10 text-gray-500">
              <p>Todavía no hay informes cargados.</p>
              <Button variant="secondary" onClick={() => onStep(1)}>
                Agregar informes
              </Button>
            </Card>
          ) : !result ? (
            <Card className="fade-in mx-auto flex w-full max-w-2xl items-center justify-center p-10">
              <Spinner label="Armando las tablas…" />
            </Card>
          ) : step === 3 ? (
            <Revision
              result={result}
              onBack={() => onStep(2)}
              onContinue={() => onStep(4)}
            />
          ) : (
            <Exportar
              result={result}
              reports={reports.length}
              dest={dest}
              onDestChange={setDest}
              exporting={exporting}
              saved={savedFiles}
              onExport={() => void exportAll()}
              onOpen={openSaved}
              onReveal={revealSaved}
            />
          )
        ) : null}
      </main>

      {analyzing || exporting ? (
        <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/40 p-6">
          <div className="fade-in w-full max-w-xl rounded-2xl bg-white p-8 text-center shadow-2xl">
            <span className="mx-auto mb-6 block h-12 w-12 animate-spin rounded-full border-4 border-gray-200 border-t-blue-700" />
            <h2 className="text-2xl font-bold text-gray-900">
              {analyzing ? "Analizando los archivos…" : "Guardando…"}
            </h2>
            <p className="mt-2 text-lg text-gray-600">
              Esto puede tardar unos segundos. No cierres la ventana.
            </p>
          </div>
        </div>
      ) : null}
    </div>
  );
}
