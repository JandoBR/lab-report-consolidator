import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, open as pickFolder } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import { Button, Spinner } from "../../../frontend/src/components/ui";
import { ProjectPicker } from "../../../frontend/src/components/ProjectPicker";
import { Stepper } from "../../../frontend/src/components/Stepper";
import { SCALE_OPTIONS, applyScale } from "../../../frontend/src/lib/uiScale";
import {
  closeProject,
  createProject,
  defaultOutputFor,
  deleteProject,
  emptyCommon,
  errorMessage,
  listProjects,
  openProject,
  saveProject,
  type FileError,
  type OpenProjectResult,
  type ProjectCommon,
  type ProjectFile,
  type ProjectMeta,
} from "./api";
import Informe from "./sections/Informe";
import {
  ANLA_SUBTERRANEA_ID,
  getOptions,
  listReports,
  type Options,
} from "./sections/anla-subterranea-api";
import { getPlan } from "./sections/plan-manejo-api";

const LAST_SCALE = "informe-anual/escala";
const NO_SECTION_DATA: Record<string, unknown> = {};
const STEPS = ["Agregar archivos", "Datos", "Revisar", "Exportar"];

const emptyFile = (): ProjectFile => ({ common: { ...emptyCommon }, sections: {} });

const initialScale = () => {
  const raw = localStorage.getItem(LAST_SCALE);
  if (raw !== null) {
    const saved = Number(raw);
    if (SCALE_OPTIONS.some((option) => option.value === saved)) return saved;
  }
  return SCALE_OPTIONS.find((option) => option.label === "Grande")?.value ?? 1.15;
};

function Overlay({ text }: { text: string }) {
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/40 p-6">
      <div className="fade-in w-full max-w-xl rounded-2xl bg-white p-8 text-center shadow-2xl">
        <span className="mx-auto mb-6 block h-12 w-12 animate-spin rounded-full border-4 border-gray-200 border-t-blue-700" />
        <h2 className="text-2xl font-bold text-gray-900">{text}</h2>
        <p className="mt-2 text-lg text-gray-600">
          Esto puede tardar unos segundos. No cierres la ventana.
        </p>
      </div>
    </div>
  );
}

export default function App() {
  const [project, setProject] = useState<ProjectMeta | null>(null);
  const [projects, setProjects] = useState<ProjectMeta[]>([]);
  const [listing, setListing] = useState(true);
  const [busy, setBusy] = useState(false);
  const [slow, setSlow] = useState(false);
  const [pickerError, setPickerError] = useState("");
  const [file, setFile] = useState<ProjectFile>(emptyFile);
  const [notices, setNotices] = useState<FileError[]>([]);
  const [options, setOptions] = useState<Options | null>(null);
  const [optionsError, setOptionsError] = useState("");
  const [scale, setScale] = useState(initialScale);
  const [step, setStep] = useState(1);
  const [maxStep, setMaxStep] = useState(1);
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [saveError, setSaveError] = useState("");
  const latest = useRef(file);
  const loadedRef = useRef(loaded);

  const refreshProjects = useCallback(async () => {
    try {
      setProjects(await listProjects());
    } catch (e) {
      setPickerError(`No se pudieron leer los proyectos: ${errorMessage(e)}`);
    } finally {
      setListing(false);
    }
  }, []);

  useEffect(() => {
    void refreshProjects();
  }, [refreshProjects]);

  useEffect(() => {
    applyScale(scale);
    localStorage.setItem(LAST_SCALE, String(scale));
  }, [scale]);

  useEffect(() => {
    if (!busy) {
      setSlow(false);
      return;
    }
    const timer = setTimeout(() => setSlow(true), 300);
    return () => clearTimeout(timer);
  }, [busy]);

  useEffect(() => {
    getOptions()
      .then(setOptions)
      .catch((e) => setOptionsError(`No se pudieron cargar las opciones: ${errorMessage(e)}`));
  }, []);

  const save = useCallback(async (value: ProjectFile) => {
    try {
      await saveProject(value);
      setSaveError("");
      return true;
    } catch (e) {
      setSaveError(errorMessage(e));
      return false;
    }
  }, []);

  useEffect(() => {
    latest.current = file;
    loadedRef.current = loaded;
    if (!loaded) return;
    const timer = setTimeout(() => {
      void save(file);
    }, 250);
    return () => clearTimeout(timer);
  }, [file, loaded, save]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let closing = false;
    void getCurrentWindow()
      .onCloseRequested(async (event) => {
        event.preventDefault();
        if (closing) return;
        closing = true;
        if (loadedRef.current && !(await save(latest.current))) {
          const anyway = await ask("No se pudo guardar. ¿Cerrar de todos modos?", {
            title: "El proyecto no se guardó",
            kind: "warning",
            okLabel: "Cerrar de todos modos",
            cancelLabel: "Seguir editando",
          });
          if (!anyway) {
            closing = false;
            return;
          }
        }
        await getCurrentWindow().destroy().catch((e) => {
          closing = false;
          setSaveError(`No se pudo cerrar la ventana: ${errorMessage(e)}`);
        });
      })
      .then((fn) => (off = fn))
      .catch((e) => setSaveError(`No se pudo preparar el cierre: ${errorMessage(e)}`));
    return () => off?.();
  }, [save]);

  const adopt = useCallback((opened: OpenProjectResult, hasFiles: boolean) => {
    setProject(opened.project);
    setFile({
      common: {
        ...emptyCommon,
        ...opened.file.common,
        otros_actos: Array.isArray(opened.file.common?.otros_actos)
          ? opened.file.common.otros_actos
          : [],
      },
      sections: opened.file.sections ?? {},
    });
    setNotices(opened.errors ?? []);
    setLoadError(opened.file_error ?? "");
    setSaveError("");
    setLoaded(!opened.file_error);
    setStep(hasFiles ? 3 : 1);
    setMaxStep(2);
  }, []);

  const open = useCallback(
    async (id: string) => {
      setBusy(true);
      setPickerError("");
      try {
        const opened = await openProject(id);
        const [reports, plan] = await Promise.allSettled([listReports(), getPlan()]);
        const hasFiles =
          (reports.status === "fulfilled" && reports.value.length > 0) ||
          (plan.status === "fulfilled" && plan.value !== null);
        adopt(opened, hasFiles);
        void refreshProjects();
      } catch (e) {
        setPickerError(`No se pudo abrir el proyecto: ${errorMessage(e)}`);
      } finally {
        setBusy(false);
      }
    },
    [adopt, refreshProjects],
  );

  const create = useCallback(
    async (name: string, output: string) => {
      setBusy(true);
      setPickerError("");
      try {
        const meta = await createProject(name, output);
        await open(meta.id);
      } catch (e) {
        setPickerError(`No se pudo crear el proyecto: ${errorMessage(e)}`);
      } finally {
        setBusy(false);
        void refreshProjects();
      }
    },
    [open, refreshProjects],
  );

  const remove = useCallback(
    async (id: string) => {
      setBusy(true);
      setPickerError("");
      try {
        await deleteProject(id);
        if (project?.id === id) {
          setProject(null);
          setLoaded(false);
        }
        await refreshProjects();
      } catch (e) {
        setPickerError(`No se pudo eliminar el proyecto: ${errorMessage(e)}`);
      } finally {
        setBusy(false);
      }
    },
    [project, refreshProjects],
  );

  const changeProject = useCallback(async () => {
    if (loaded && !(await save(latest.current))) return;
    await closeProject().catch(() => undefined);
    setProject(null);
    setFile(emptyFile());
    setNotices([]);
    setLoaded(false);
    setLoadError("");
    setSaveError("");
    setStep(1);
    setMaxStep(2);
    void refreshProjects();
  }, [loaded, save, refreshProjects]);

  const suggestOutput = useCallback((name: string) => defaultOutputFor(name), []);
  const pickOutput = useCallback(async () => {
    const chosen = await pickFolder({
      directory: true,
      title: "Carpeta donde se guardan las tablas",
    });
    return typeof chosen === "string" ? chosen : null;
  }, []);

  const startEmpty = () => {
    setSaveError("");
    setLoadError("");
    setLoaded(true);
  };

  const outputSaved = useCallback(
    (saved: ProjectMeta) => setProject((prev) => (prev?.id === saved.id ? saved : prev)),
    [],
  );
  const reportMaxStep = useCallback((max: number) => setMaxStep(max), []);

  const setCommon = (common: ProjectCommon) => setFile((prev) => ({ ...prev, common }));
  const setAnlaData = (data: Record<string, unknown>) =>
    setFile((prev) => ({
      ...prev,
      sections: { ...prev.sections, [ANLA_SUBTERRANEA_ID]: data },
    }));

  if (!project) {
    return (
      <div className="flex h-full flex-col overflow-hidden">
        {pickerError ? (
          <div
            role="alert"
            className="flex items-start justify-between gap-4 border-b border-red-200 bg-red-50 px-6 py-3 text-red-800"
          >
            <div className="min-w-0 break-words">{pickerError}</div>
            <button
              type="button"
              onClick={() => setPickerError("")}
              className="shrink-0 rounded p-1 text-red-700 hover:bg-red-100"
              title="Cerrar aviso"
              aria-label="Cerrar aviso"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        ) : null}
        <div className="min-h-0 flex-1">
          {listing ? (
            <div className="flex h-full items-center justify-center">
              <Spinner label="Cargando…" />
            </div>
          ) : (
            <ProjectPicker
              projects={projects}
              busy={busy}
              scale={scale}
              onScaleChange={setScale}
              onOpen={(id) => void open(id)}
              onCreate={(name, output) => void create(name, output)}
              onDelete={(id) => void remove(id)}
              title="Consucaribe · Informe anual"
              description="Cada proyecto guarda los informes de un año, sus datos y la carpeta donde se exportan las tablas."
              namePlaceholder="Informe anual 2026"
              outputLabel="Carpeta donde se guardan las tablas"
              outputPlaceholder="Elige la carpeta donde guardar las tablas"
              outputEditable
              onPickOutput={pickOutput}
              defaultOutput={suggestOutput}
              createLabel="Crear proyecto"
              emptyText="Todavía no hay proyectos. Crea uno para empezar."
            />
          )}
        </div>
        {slow ? <Overlay text="Analizando los archivos…" /> : null}
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b border-gray-200 bg-white px-6 py-3">
        <div className="min-w-56 flex-1">
          <h1 className="truncate text-xl font-bold text-gray-900">{project.name}</h1>
          <p className="truncate text-sm text-gray-500">Consucaribe · {project.output}</p>
        </div>
        <div className="flex shrink-0 items-center gap-3">
          <Button variant="secondary" onClick={() => void changeProject()}>
            Cambiar de proyecto
          </Button>
          <label className="flex items-center gap-2 text-sm text-gray-600">
            Tamaño
            <select
              value={scale}
              onChange={(event) => setScale(Number(event.target.value))}
              className="rounded-lg border border-gray-300 bg-white px-2 py-1.5 text-sm"
            >
              {SCALE_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          <Stepper current={step} maxReached={maxStep} onSelect={setStep} steps={STEPS} />
        </div>
      </header>

      {optionsError ? (
        <div
          role="alert"
          className="flex items-start justify-between gap-4 border-b border-red-200 bg-red-50 px-6 py-3 text-red-800"
        >
          <div className="min-w-0 break-words">{optionsError}</div>
          <button
            type="button"
            onClick={() => setOptionsError("")}
            className="shrink-0 rounded p-1 text-red-700 hover:bg-red-100"
            title="Cerrar aviso"
            aria-label="Cerrar aviso"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      ) : null}

      {loadError ? (
        <div
          role="alert"
          className="flex items-start justify-between gap-4 border-b border-red-200 bg-red-50 px-6 py-3 text-red-800"
        >
          <div className="space-y-1">
            <p className="font-semibold">El proyecto guardado no se pudo cargar.</p>
            <p>{loadError}</p>
            <p className="text-sm">
              El guardado automático está detenido para no sobrescribir el archivo original.
            </p>
          </div>
          <Button variant="secondary" className="shrink-0 px-3 py-1.5 text-sm" onClick={startEmpty}>
            Empezar vacío
          </Button>
        </div>
      ) : null}

      {saveError ? (
        <div role="alert" className="border-b border-amber-200 bg-amber-50 px-6 py-2 text-sm text-amber-900">
          {saveError}
        </div>
      ) : null}

      <Informe
        key={project.id}
        common={file.common}
        onCommonChange={setCommon}
        options={options}
        data={file.sections[ANLA_SUBTERRANEA_ID] ?? NO_SECTION_DATA}
        onChange={setAnlaData}
        step={step}
        onStep={setStep}
        onMaxStep={reportMaxStep}
        exportDir={project.output}
        onOutputSaved={outputSaved}
        notices={notices}
      />
    </div>
  );
}
