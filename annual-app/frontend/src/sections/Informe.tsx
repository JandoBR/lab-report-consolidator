import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import { basename } from "../../../../frontend/src/components/FileDrop";
import { Button, Card, Spinner } from "../../../../frontend/src/components/ui";
import { askToConfirm } from "../../../../frontend/src/components/ConfirmDialog";
import {
  defaultExportDir,
  errorMessage,
  openPath,
  revealPath,
  setProjectOutput,
} from "../api";
import LicenceData from "../LicenceData";
import type { InformeProps } from "./types";
import Datos from "./steps/Datos";
import Exportar from "./steps/Exportar";
import Informes, { type FileGroup } from "./steps/Informes";
import Revision from "./steps/Revision";
import {
  addReports,
  buildTables,
  clearReports,
  emptyAnlaSection,
  emptyPoint,
  exportConflict,
  exportError,
  exportReport,
  ANLA_SUBTERRANEA_TITLE,
  listReports,
  removeReport,
  startupFolder,
  type AnlaProjectInfo,
  type AnlaSectionData,
  type BuildResult,
  type Exported,
  type FileError,
  type PointField,
  type ReportView,
} from "./anla-subterranea-api";
import { PLAN_TITLE, getPlan, removePlan, setPlan, type Plan } from "./plan-manejo-api";

const PLAN_KEY = "plan";
const isPdf = (path: string) => /\.pdf$/i.test(path);
const isDocx = (path: string) => /\.docx$/i.test(path);

/// The whole annual report: one set of steps for every topic.
export default function Informe({
  common,
  onCommonChange,
  options,
  data: saved,
  onChange,
  step,
  onStep,
  onMaxStep,
  exportDir,
  onOutputSaved,
  notices,
}: InformeProps) {
  const data = useMemo(
    () => ({ ...emptyAnlaSection, ...(saved as Partial<AnlaSectionData>) }),
    [saved],
  );
  const info = useMemo<AnlaProjectInfo>(() => ({ ...common, ...data }), [common, data]);

  const [reports, setReports] = useState<ReportView[]>([]);
  const [problems, setProblems] = useState<FileError[]>(() => notices ?? []);
  const [result, setResult] = useState<BuildResult | null>(null);
  const [dest, setDest] = useState(exportDir ?? "");
  const [plan, setCurrentPlan] = useState<Plan | null>(null);
  const [exported, setExported] = useState<Exported | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState("");
  const [dragging, setDragging] = useState(false);
  const [ready, setReady] = useState(false);
  const [pending, setPending] = useState<string[]>([]);
  const [done, setDone] = useState<{ reports: number; plan: boolean; failed: number } | null>(null);
  const buildSeq = useRef(0);
  const generation = useRef(0);
  const addSeq = useRef(0);
  const reading = useRef(0);
  const startupDone = useRef(false);
  const initialReports = useRef<number | null>(null);

  useEffect(() => {
    const failed = (e: unknown) =>
      setError(`No se pudieron cargar los archivos del proyecto: ${errorMessage(e)}`);
    void Promise.all([
      listReports()
        .then((current) => {
          setReports(current);
          initialReports.current = current.length;
        })
        .catch(failed),
      getPlan().then(setCurrentPlan).catch(failed),
    ]).finally(() => setReady(true));
  }, []);

  useEffect(() => {
    if (exportDir) {
      setDest(exportDir.trim());
      return;
    }
    defaultExportDir()
      .then(setDest)
      .catch((e) => setError(`No se pudo encontrar la carpeta para guardar: ${errorMessage(e)}`));
  }, [exportDir]);

  const add = useCallback(async (paths: string[]) => {
    const pdfs = paths.filter((path) => !isDocx(path));
    const word = paths.find(isDocx);
    if (paths.length === 0) return;
    const seq = ++addSeq.current;
    const started = generation.current;
    const current = () => seq === addSeq.current && started === generation.current;
    reading.current += 1;
    setAnalyzing(true);
    setError("");
    const errors: FileError[] = [];
    let read = 0;
    let planRead = false;
    try {
      if (pdfs.length > 0) {
        try {
          const added = await addReports(pdfs);
          if (!current()) return;
          setReports(added.reports);
          errors.push(...added.errors);
          read = Math.max(0, pdfs.length - added.errors.length);
        } catch (e) {
          if (!current()) return;
          setError(`No se pudieron leer los informes: ${errorMessage(e)}`);
        }
      }
      if (word) {
        try {
          const next = await setPlan(word);
          if (!current()) return;
          setCurrentPlan(next);
          planRead = true;
        } catch (e) {
          if (!current()) return;
          errors.push({ file: word, message: `${basename(word)}: ${errorMessage(e)}` });
        }
      }
      const failed = new Set(errors.map((problem) => problem.file));
      const retried = new Set(paths.filter((path) => !failed.has(path)).map(basename));
      setProblems((prev) => {
        const merged = new Map(
          prev.filter((p) => !retried.has(basename(p.file))).map((p) => [p.file, p]),
        );
        for (const problem of errors) merged.set(problem.file, problem);
        return [...merged.values()];
      });
      if (read > 0 || planRead) setDone({ reports: read, plan: planRead, failed: errors.length });
    } catch (e) {
      if (started === generation.current) {
        setError(`No se pudieron leer los informes: ${errorMessage(e)}`);
      }
    } finally {
      reading.current -= 1;
      if (reading.current === 0) setAnalyzing(false);
    }
  }, []);

  const stage = useCallback((paths: string[]) => {
    const known = paths.filter((path) => isPdf(path) || isDocx(path));
    setError(
      known.length === paths.length
        ? ""
        : "Solo se pueden agregar informes en PDF y el plan de manejo en Word (.docx). Los demás archivos no se agregaron.",
    );
    if (known.length > 0) setPending((current) => [...new Set([...current, ...known])]);
  }, []);

  const addBatch = async () => {
    if (pending.filter(isDocx).length > 1) {
      setError("El proyecto lleva un solo plan de manejo. Deja un solo Word en la lista.");
      return;
    }
    const paths = pending;
    setPending([]);
    await add(paths);
  };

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
    let gone = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (gone) return;
        const kind = event.payload.type;
        if (kind === "over" || kind === "enter") setDragging(true);
        else setDragging(false);
        if (kind === "drop") stage(event.payload.paths);
      })
      .then((fn) => {
        if (gone) fn();
        else off = fn;
      })
      .catch((e) => setError(`No se pudo activar arrastrar y soltar: ${errorMessage(e)}`));
    return () => {
      gone = true;
      off?.();
    };
  }, [stage]);

  useEffect(() => {
    if (!ready) return;
    if (reports.length === 0) {
      setResult(null);
      return;
    }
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

  const hasFiles = reports.length > 0 || plan !== null;
  const building = reports.length > 0 && result === null;
  const maxStep = hasFiles && !building ? 4 : 2;

  useEffect(() => {
    onMaxStep(maxStep);
  }, [maxStep, onMaxStep]);

  const pick = async () => {
    try {
      const chosen = await open({ multiple: true, filters: [{ name: "Informes PDF y plan de manejo en Word", extensions: ["pdf", "docx"] }] });
      if (chosen) stage(Array.isArray(chosen) ? chosen : [chosen]);
    } catch (e) {
      setError(`No se pudo abrir el selector de archivos: ${errorMessage(e)}`);
    }
  };

  const clear = async (): Promise<boolean> => {
    const count = reports.length;
    const confirmed = await askToConfirm(
      count === 1
        ? "Se quitará 1 informe de este proyecto."
        : `Se quitarán los ${count} informes de este proyecto.`,
      count === 1 ? "Quitar" : "Quitar todos",
    );
    if (!confirmed) return false;
    generation.current += 1;
    setError("");
    setDone(null);
    setProblems((prev) => prev.filter((problem) => isDocx(problem.file)));
    let failure: unknown = null;
    try {
      await clearReports();
    } catch (e) {
      failure = e;
    }
    try {
      setReports(await listReports());
    } catch (e) {
      if (failure === null) {
        setError(`No se pudieron actualizar los informes: ${errorMessage(e)}`);
        return true;
      }
    }
    if (failure !== null) {
      setError(`No se pudieron quitar los informes: ${errorMessage(failure)}`);
    }
    return true;
  };

  const removeMany = async (ids: number[]): Promise<boolean> => {
    if (ids.length === 0) return true;
    if (ids.length === reports.length) {
      return clear();
    }
    if (
      ids.length > 1 &&
      !(await askToConfirm(`Se quitarán ${ids.length} informes de este proyecto.`, "Quitar"))
    ) {
      return false;
    }
    setError("");
    let failure: unknown = null;
    try {
      for (const id of ids) await removeReport(id);
    } catch (e) {
      failure = e;
    }
    try {
      setReports(await listReports());
    } catch (e) {
      if (failure === null) {
        setError(`No se pudieron actualizar los informes: ${errorMessage(e)}`);
        return true;
      }
    }
    if (failure !== null) {
      setError(`No se pudo quitar el informe: ${errorMessage(failure)}`);
    }
    return true;
  };

  const removeFiles = async (keys: string[]) => {
    const ids = keys.filter((key) => key !== PLAN_KEY).map(Number);
    if (!(await removeMany(ids)) || !keys.includes(PLAN_KEY)) return;
    try {
      await removePlan();
      setCurrentPlan(null);
      setProblems((prev) => prev.filter((problem) => !isDocx(problem.file)));
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const openReport = (path: string) =>
    void openPath(path).catch((e) => setError(errorMessage(e)));

  // The saved files stop matching once anything they come from changes.
  useEffect(() => setExported(null), [info, reports, plan, dest]);

  const exportAll = async () => {
    const dir = dest.trim();
    if (dir === "") return;
    setExporting(true);
    setError("");
    setExported(null);
    try {
      let overwrite = false;
      for (;;) {
        try {
          setExported(await exportReport(info, dir, plan !== null, overwrite));
          await setProjectOutput(dir).then(onOutputSaved).catch(() => undefined);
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

  const usage = useMemo(() => {
    const counts: Record<string, number> = {};
    for (const point of Object.values(data.points)) {
      const acto = point.acto ?? "";
      if (acto !== "") counts[acto] = (counts[acto] ?? 0) + 1;
    }
    return counts;
  }, [data.points]);

  const onActRemoved = useCallback(
    (num: string) => {
      if (num === "") return;
      let changed = false;
      const points = { ...data.points };
      for (const [ref, point] of Object.entries(points)) {
        if ((point.acto ?? "") === num) {
          points[ref] = { ...point, acto: "" };
          changed = true;
        }
      }
      if (changed) onChange({ ...data, points });
    },
    [data, onChange],
  );

  const onActRenamed = useCallback(
    (oldNum: string, newNum: string) => {
      if (oldNum === "" || oldNum === newNum) return;
      let changed = false;
      const points = { ...data.points };
      for (const [ref, point] of Object.entries(points)) {
        if ((point.acto ?? "") === oldNum) {
          points[ref] = { ...point, acto: newNum };
          changed = true;
        }
      }
      if (changed) onChange({ ...data, points });
    },
    [data, onChange],
  );

  const setPoint = useCallback(
    (ref: string, key: PointField, value: string) => {
      onChange({
        ...data,
        points: { ...data.points, [ref]: { ...emptyPoint, ...data.points[ref], [key]: value } },
      });
    },
    [data, onChange],
  );

  const acceptAlias = useCallback(
    (name: string, rule: string) => {
      onChange({
        ...data,
        param_aliases: { ...(data.param_aliases ?? {}), [name]: rule },
      });
    },
    [data, onChange],
  );

  const openSaved = (path: string) =>
    void openPath(path).catch((e) => setError(errorMessage(e)));
  const revealSaved = (path: string) =>
    void revealPath(path).catch((e) => setError(errorMessage(e)));

  const groups = useMemo<FileGroup[]>(
    () => [
      {
        title: ANLA_SUBTERRANEA_TITLE,
        items: reports.map((report) => ({
          key: String(report.id),
          file: report.file,
          path: report.path,
          detail: report.sample_date,
          search: `${report.client_ref} ${report.sample_id}`,
        })),
      },
      {
        title: PLAN_TITLE,
        items: plan
          ? [{ key: PLAN_KEY, file: plan.file, path: plan.path, detail: "", search: "" }]
          : [],
      },
    ],
    [reports, plan],
  );

  useEffect(() => {
    if (!done) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setDone(null);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [done]);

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

      <main
        className={
          step >= 3 && hasFiles && !building
            ? "flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden p-6"
            : "min-h-0 min-w-0 flex-1 overflow-y-auto overflow-x-hidden p-6"
        }
      >
        {step === 1 ? (
          <Informes
            groups={groups}
            problems={problems}
            dragging={dragging}
            pending={pending}
            busy={analyzing || !ready}
            onPick={() => void pick()}
            onRemovePending={(path) => setPending((current) => current.filter((p) => p !== path))}
            onClearPending={() => setPending([])}
            onAddBatch={() => void addBatch()}
            onRemove={(keys) => void removeFiles(keys)}
            onOpen={openReport}
            onDismiss={dismiss}
          />
        ) : null}

        {step === 2 && plan !== null && reports.length === 0 ? (
          <Card className="fade-in mx-auto w-full max-w-2xl space-y-5 p-8 text-center">
            <p className="text-lg text-gray-700">
              El plan de manejo no necesita más datos. Aquí se piden los de la licencia cuando
              agregas informes de aguas subterráneas.
            </p>
            <div className="flex justify-center gap-2">
              <Button variant="secondary" onClick={() => onStep(1)}>
                Atrás
              </Button>
              <Button onClick={() => onStep(3)}>Continuar</Button>
            </div>
          </Card>
        ) : step === 2 ? (
          <div className="fade-in mx-auto w-full max-w-5xl space-y-4">
            <LicenceData
              common={common}
              onCommonChange={onCommonChange}
              options={options}
              usage={usage}
              onActRemoved={onActRemoved}
              onActRenamed={onActRenamed}
            />
            <h2 className="text-lg font-bold text-gray-800">{ANLA_SUBTERRANEA_TITLE}</h2>
            <Datos
              data={data}
              onChange={onChange}
              options={options}
              onBack={() => onStep(1)}
              onContinue={() => {
                onStep(3);
              }}
            />
          </div>
        ) : null}

        {step >= 3 ? (
          !hasFiles ? (
            <Card className="fade-in mx-auto flex w-full max-w-2xl flex-col items-center justify-center gap-4 p-10 text-gray-500">
              <p>Todavía no hay archivos cargados.</p>
              <Button variant="secondary" onClick={() => onStep(1)}>
                Agregar archivos
              </Button>
            </Card>
          ) : building ? (
            <Card className="fade-in mx-auto flex w-full max-w-2xl items-center justify-center p-10">
              <Spinner label="Armando las tablas…" />
            </Card>
          ) : step === 3 ? (
            <Revision
              result={result}
              plan={plan}
              data={data}
              common={common}
              onEditPoint={setPoint}
              onBack={() => onStep(2)}
              onContinue={() => onStep(4)}
              onStep={onStep}
              onAcceptAlias={acceptAlias}
            />
          ) : (
            <Exportar
              result={result}
              plan={plan}
              dest={dest}
              onDestChange={setDest}
              exporting={exporting}
              exported={exported}
              onReview={() => onStep(3)}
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
      ) : done ? (
        <div
          className="fixed inset-0 z-40 flex items-center justify-center bg-black/40 p-6"
          onClick={() => setDone(null)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="done-title"
            className="fade-in w-full max-w-xl rounded-2xl bg-white p-8 text-center shadow-2xl"
            onClick={(event) => event.stopPropagation()}
          >
            <div className="mx-auto mb-4 flex h-16 w-16 items-center justify-center rounded-full bg-green-100 text-3xl text-green-700">
              ✓
            </div>
            <h2 id="done-title" className="text-2xl font-bold text-gray-900">
              ¡Listo!
            </h2>
            <p className="mt-2 text-lg text-gray-700">
              {[
                done.reports > 0
                  ? `${done.reports} ${done.reports === 1 ? "informe" : "informes"}`
                  : "",
                done.plan ? "el plan de manejo" : "",
              ]
                .filter(Boolean)
                .join(" y ")
                .replace(/^/, done.reports > 1 || (done.reports > 0 && done.plan) ? "Se leyeron " : "Se leyó ")}
              .
              {done.failed > 0
                ? ` ${done.failed === 1 ? "1 no se pudo leer" : `${done.failed} no se pudieron leer`}; mira la lista de archivos.`
                : ""}
            </p>
            <div className="mt-6 flex justify-center">
              <Button
                onClick={() => {
                  setDone(null);
                  onStep(3);
                }}
              >
                Ver resultados
              </Button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
