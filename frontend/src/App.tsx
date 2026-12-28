import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ChevronsDown,
  ChevronsUp,
  ExternalLink,
  FileText,
  Search,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import {
  basename,
  FileDrop,
  FileRow,
} from "./components/FileDrop";
import { OptionsInline } from "./components/OptionsInline";
import { Stepper } from "./components/Stepper";
import { DataTable } from "./components/DataTable";
import { MatrixTable } from "./components/MatrixTable";
import { BcWqiRowNote, cleanManual } from "./components/BcWqiRowNote";
import { ProjectPicker } from "./components/ProjectPicker";
import { ReviewOptions } from "./components/ReviewOptions";
import { ViewButton } from "./components/ViewButton";
import { Button, Card, Toggle } from "./components/ui";
import * as api from "./lib/api";
import { askToConfirm } from "./components/ConfirmDialog";
import {
  loadTableConfigs,
  loadSettings,
  saveTableConfigs,
  saveSettings,
} from "./lib/persist";
import {
  SCALE_OPTIONS,
  applyScale,
  loadScale,
  saveScale,
} from "./lib/uiScale";
import type {
  WqiParams,
  ManualEntry,
  NormInfo,
  TableConfig,
  DocumentInfo,
  ExportMode,
  ExtractResult,
  GroupInfo,
  ProfileInfo,
  ProjectMeta,
  RowsResult,
  SettingsField,
  SettingsValue,
  SettingsValues,
  TableInfo,
} from "./lib/types";
import {
  asObject,
  enabledOutputs,
  modeFromFlags,
  preferredOutputId,
  profilesForProgram,
  programLabel,
  withSuffix,
} from "./lib/appUtils";
import { cn } from "./lib/utils";

type Selection = { kind: "group" | "table"; id: string; label: string; signature: string };
type View = "consolidado" | "archivo";
type ViewState = { selection: Selection | null; preview: RowsResult | null };


/// Friendly names for the groups of the consolidated list. The profile id maps
/// to the name the client reads; unknown profiles fall back to the engine name.
const GROUP_TITLES: Record<string, string> = {
  default: "Lista de mediciones",
  pivote: "Matriz de resultados",
  bc_wqi: "Índice BC WQI",
  ccme_wqi: "Índice CCME WQI",
  icomo: "Índice ICOMO",
  icosus: "Índice ICOSUS",
  ica: "Índice ICA",
  biogas: "Biogás",
  lixiviado: "Eficiencia de lixiviado",
  material_particulado: "Material particulado (ICA IDEAM)",
  estabilidad: "Estabilidad",
};

const INDEX_PROFILES = new Set(["icomo", "icosus", "ica", "bc_wqi", "ccme_wqi"]);

/// Name of a group: the subcontracted series (`R 200001 …`) is named by its table («ID Muestras», «Molibdeno», «Mercurio»…);
/// the rest is named after its outputs. Empty when there is nothing better than
/// the header.
function groupTitle(
  group: GroupInfo,
  config: TableConfig | undefined,
  profiles: ProfileInfo[],
  programLabels: Record<string, string> = {},
): string {
  if (
    group.sources.length > 0 &&
    group.sources.every((name) => /^R\s*\d/.test(name))
  ) {
    return group.contracted_title ?? "Contratado";
  }
  const outputs = (config?.outputs ?? []).filter((output) => output.enabled);
  if (
    outputs.length > 1 &&
    outputs.every(
      (output) => output.profile === "pivote" || INDEX_PROFILES.has(output.profile),
    ) &&
    outputs.some((output) => INDEX_PROFILES.has(output.profile))
  ) {
    return outputs.some((output) => output.profile === "pivote")
      ? "Matriz e índices"
      : "Índices";
  }
  if (outputs.every((output) => output.profile === "default" || output.profile === "biogas")) {
    if (group.caption) return group.caption;
    if (
      outputs.every((output) => output.profile === "default") &&
      group.program &&
      programLabels[group.program]
    ) {
      return programLabels[group.program];
    }
  }
  if (outputs.length === 0) return "";
  return outputs
    .map((output) => {
      const known = GROUP_TITLES[output.profile];
      if (known) return known;
      return (
        profiles.find((profile) => profile.id === output.profile)?.name ??
        output.profile
      );
    })
    .join(" + ");
}

const EMPTY_VIEW_STATES: Record<View, ViewState> = {
  archivo: { selection: null, preview: null },
  consolidado: { selection: null, preview: null },
};

export default function App() {
  const [step, setStep] = useState(1);
  const [maxStep, setMaxStep] = useState(1);
  const [paths, setPaths] = useState<string[]>([]);
  const [dragging, setDragging] = useState(false);
  const [fields, setFields] = useState<SettingsField[]>([]);
  const [values, setValues] = useState<SettingsValues>({});
  const [applying, setApplying] = useState(false);
  const [result, setResult] = useState<ExtractResult | null>(null);
  const [phase, setPhase] = useState<"idle" | "analyzing" | "ready" | "exporting">(
    "idle",
  );
  const [progress, setProgress] = useState<api.ExtractProgress | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [summary, setSummary] = useState<{ files: number; tables: number } | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
  const busy = phase !== "idle";
  const [view, setView] = useState<View>("archivo");
  const [optionsOpen, setOptionsOpen] = useState(false);
  // Navigation of the left list: search, open files and sections (by
  // program) collapsed.
  const [query, setQuery] = useState("");
  const [openDocs, setOpenDocs] = useState<Set<string>>(new Set());
  const [collapsedSections, setCollapsedSections] = useState<Set<string>>(
    new Set(),
  );
  const [viewStates, setViewStates] =
    useState<Record<View, ViewState>>(EMPTY_VIEW_STATES);
  const { selection, preview } = viewStates[view];
  const [exportMode, setExportMode] = useState<ExportMode>("por_archivo");
  const [exportSeparate, setExportSeparate] = useState(false);
  const [savedFiles, setSavedFiles] = useState<string[]>([]);
  const [scale, setScale] = useState(() => loadScale());
  const [hiddenTables, setHiddenTables] = useState<string[]>([]);
  const [hiddenGroups, setHiddenGroups] = useState<string[]>([]);
  const [tableConfigs, setTableConfigs] = useState<
    Record<string, TableConfig>
  >(() => loadTableConfigs());
  const [profiles, setProfiles] = useState<ProfileInfo[]>([]);
  const [norms, setNorms] = useState<NormInfo[]>([]);
  const [programLabels, setProgramLabels] = useState<Record<string, string>>({});
  const [expectedPrograms, setExpectedPrograms] = useState<string[]>([]);
  const [missingDismissed, setMissingDismissed] = useState(false);
  const [selectedSources, setSelectedSources] = useState<string[]>([]);
  const [dismissedSourceNotes, setDismissedSourceNotes] = useState<string[]>([]);
  const [sourceQuery, setSourceQuery] = useState("");
  const [expandedSourceGroups, setExpandedSourceGroups] = useState<string[]>([]);
  const [previewOutputIds, setPreviewOutputIds] = useState<Record<string, string>>({});
  const [hiddenRows, setHiddenRows] = useState<Record<string, number[]>>({});
  const [projects, setProjects] = useState<ProjectMeta[]>([]);
  const [currentProject, setCurrentProject] = useState<ProjectMeta | null>(null);
  const [projectBusy, setProjectBusy] = useState(false);

  useEffect(() => {
    applyScale(scale);
    saveScale(scale);
  }, [scale]);

  useEffect(() => {
    setMissingDismissed(false);
    setSelectedSources([]);
    setDismissedSourceNotes([]);
    setSourceQuery("");
    setExpandedSourceGroups([]);
  }, [currentProject?.id]);

  // What was exported belongs to the project that was open: switching must not
  // offer the previous project's files.
  useEffect(() => {
    setSavedFiles([]);
    setSummary(null);
  }, [currentProject?.id]);

  useEffect(() => {
    const saved = loadSettings();
    api
      .getSettingsDefaults()
      .then((data) => {
        setFields(data.fields);
        setProgramLabels(data.labels ?? {});
        setExpectedPrograms(data.expected_programs ?? []);
        const savedValues: Record<string, unknown> = { ...(saved.values ?? {}) };
        // The program rules and labels are data (`rules.json`), not a
        // preference: the current ones always win over whatever an older run
        // saved.
        delete savedValues.group_rules;
        delete savedValues.program_labels;
        delete savedValues.merge_same_headers;
        const merged: Record<string, unknown> = {
          ...data.values,
          ...savedValues,
        };
        setValues(merged as SettingsValues);
        if (saved.exportMode) setExportMode(saved.exportMode);
        if (saved.exportSeparate !== undefined) {
          setExportSeparate(saved.exportSeparate);
        }
      })
      .catch((err: Error) => setError(err.message));
  }, []);

  useEffect(() => {
    api
      .getProfiles()
      .then(setProfiles)
      .catch((err: Error) => setError(err.message));
  }, []);

  useEffect(() => {
    api
      .getNorms()
      .then(setNorms)
      .catch((err: Error) => setError(err.message));
  }, []);

  // When switching tables, the options panel closes.
  useEffect(() => {
    setOptionsOpen(false);
  }, [selection?.id]);

  useEffect(() => {
    api
      .listProjects()
      .then(setProjects)
      .catch((err: Error) => setError(err.message));
  }, []);

  useEffect(() => {
    if (fields.length === 0) return;
    saveSettings(values, exportMode, exportSeparate);
  }, [values, exportMode, exportSeparate, fields.length]);

  useEffect(() => {
    saveTableConfigs(tableConfigs);
  }, [tableConfigs]);

  useEffect(() => {
    if (phase !== "analyzing") setCancelling(false);
  }, [phase]);

  const addPaths = useCallback((incoming: string[]) => {
    setPaths((current) => {
      const merged = [...current];
      for (const path of incoming) {
        if (!/\.(pdf|xlsx)$/i.test(path)) continue;
        if (!merged.includes(path)) merged.push(path);
      }
      return merged;
    });
  }, []);

  useEffect(() => {
    let unlisten = () => {};
    api
      .onFileDrop({
        onDrop: (dropped) => {
          if (dropped.some((path) => /\.docx$/i.test(path))) {
            setError(
              "El plan de manejo ahora se genera en la app «Consucaribe Informe Anual». El Word no se agregó.",
            );
          }
          void api
            .expandPaths(dropped)
            .then(addPaths)
            .catch((err: unknown) => setError(String(err)));
        },
        onDrag: setDragging,
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten();
  }, [addPaths]);

  const applyTimer = useRef<number | undefined>(undefined);
  const resultRef = useRef<ExtractResult | null>(null);
  const viewRef = useRef<View>(view);
  const viewStatesRef = useRef(viewStates);
  const valuesRef = useRef<SettingsValues>({});
  const tableConfigsRef = useRef<Record<string, TableConfig>>(tableConfigs);
  const previewOutputIdsRef = useRef<Record<string, string>>(previewOutputIds);

  useEffect(() => {
    resultRef.current = result;
  }, [result]);
  useEffect(() => {
    viewRef.current = view;
  }, [view]);
  useEffect(() => {
    viewStatesRef.current = viewStates;
  }, [viewStates]);
  useEffect(() => {
    valuesRef.current = values;
  }, [values]);
  useEffect(() => {
    tableConfigsRef.current = tableConfigs;
  }, [tableConfigs]);
  useEffect(() => {
    previewOutputIdsRef.current = previewOutputIds;
  }, [previewOutputIds]);

  // What is unchecked is saved in the project; when it is opened (or its
  // reports change) the interface takes the state the backend returns.
  const adoptSelection = useCallback((data: ExtractResult) => {
    setHiddenTables(data.hidden_tables ?? []);
    setHiddenGroups(data.hidden_groups ?? []);
    setHiddenRows(data.hidden_rows ?? {});
  }, []);

  const updateViewState = useCallback(
    (target: View, patch: Partial<ViewState>) => {
      setViewStates((current) => ({
        ...current,
        [target]: { ...current[target], ...patch },
      }));
    },
    [],
  );

  const handleSettingChange = useCallback(
    (name: string, value: SettingsValue) => {
      const field = fields.find((item) => item.name === name);
      const next = { ...valuesRef.current, [name]: value };
      valuesRef.current = next;
      setValues(next);

      if (applyTimer.current) window.clearTimeout(applyTimer.current);
      applyTimer.current = window.setTimeout(async () => {
        const active = resultRef.current;
        if (!active) return;
        setApplying(true);
        try {
          const data = await api.applySettings(
            active.job_id,
            next,
            tableConfigsRef.current,
          );
          setResult(data);
          if (field?.processing) {
            setViewStates(EMPTY_VIEW_STATES);
            adoptSelection(data);
          } else {
            const activeView = viewRef.current;
            const activeSelection = viewStatesRef.current[activeView].selection;
            if (activeSelection) {
              try {
                const rows =
                  activeSelection.kind === "group"
                    ? await api.getGroupRows(
                        data.job_id,
                        activeSelection.id,
                        preferredOutputId(
                          tableConfigsRef.current[activeSelection.signature],
                          previewOutputIdsRef.current[activeSelection.signature],
                        ),
                      )
                    : await api.getTableRows(data.job_id, activeSelection.id);
                updateViewState(activeView, { preview: rows });
              } catch {
                updateViewState(activeView, { selection: null, preview: null });
              }
            }
          }
        } catch (err) {
          setError(String(err));
        } finally {
          setApplying(false);
        }
      }, 250);
    },
    [fields, updateViewState],
  );

  const analyze = useCallback(
    async (currentPaths = paths, currentValues = values) => {
      if (!currentProject || currentPaths.length === 0) return;
      // Do not re-analyse reports that are already in the project, nor a
      // second file with the same name in this batch.
      const existing = new Set(
        (resultRef.current?.sources ?? []).map((source) =>
          source.name.toLowerCase(),
        ),
      );
      const seen = new Set<string>();
      const fresh: string[] = [];
      for (const path of currentPaths) {
        const name = basename(path).toLowerCase();
        if (existing.has(name) || seen.has(name)) continue;
        seen.add(name);
        fresh.push(path);
      }
      if (fresh.length === 0) {
        setPaths([]);
        return;
      }
      setPhase("analyzing");
      setProgress(null);
      setError(null);
      setViewStates(EMPTY_VIEW_STATES);
      try {
        const view = await api.addSources(
          currentProject.id,
          fresh,
          currentValues,
          tableConfigs,
          setProgress,
        );
        setCurrentProject(view.project);
        setProjects((list) =>
          list.map((item) =>
            item.id === view.project.id ? view.project : item,
          ),
        );
        setResult(view.result);
        setSummary({
          files: view.result.documents.length,
          tables: view.result.documents.reduce(
            (total, document) => total + document.table_count,
            0,
          ),
        });
        setPaths([]);
        // Those that contributed no tables (unreadable, duplicates) are flagged:
        // they stay in the project list, with their reason, and can be removed.
        const added = new Set(fresh.map((path) => basename(path)));
        const skipped = (view.result.sources ?? []).filter(
          (source) => source.note && added.has(source.name),
        );
        if (skipped.length > 0) {
          setError(
            skipped
              .map((source) => `${source.name}: ${source.note}`)
              .join(" · "),
          );
        }
        setMaxStep((value) => Math.max(value, 3));
        adoptSelection(view.result);
        setPhase("ready");
      } catch (err) {
        const message = String(err);
        if (!message.toLowerCase().includes("cancelado")) {
          setError(message);
        }
        setPhase("idle");
      }
    },
    [currentProject, paths, values, tableConfigs],
  );

  const refreshProjects = useCallback(async () => {
    try {
      setProjects(await api.listProjects());
    } catch (err) {
      setError(String(err));
    }
  }, []);

  const openProject = useCallback(async (id: string) => {
    setProjectBusy(true);
    setError(null);
    try {
      const view = await api.openProject(
        id,
        valuesRef.current,
        tableConfigsRef.current,
      );
      setCurrentProject(view.project);
      setResult(view.result);
      setViewStates(EMPTY_VIEW_STATES);
      adoptSelection(view.result);
      setPaths([]);
      const hasData = view.result.documents.length > 0;
      setStep(hasData ? 2 : 1);
      setMaxStep(hasData ? 3 : 1);
    } catch (err) {
      setError(String(err));
    } finally {
      setProjectBusy(false);
    }
  }, []);

  const createProject = useCallback(
    async (name: string, output: string) => {
      setProjectBusy(true);
      setError(null);
      try {
        const meta = await api.createProject(name, output);
        await openProject(meta.id);
      } catch (err) {
        setError(String(err));
      } finally {
        setProjectBusy(false);
      }
    },
    [openProject],
  );

  const deleteProject = useCallback(
    async (id: string) => {
      try {
        await api.deleteProject(id);
        await refreshProjects();
      } catch (err) {
        setError(String(err));
      }
    },
    [refreshProjects],
  );

  const changeProject = useCallback(() => {
    setCurrentProject(null);
    setResult(null);
    setPaths([]);
    setViewStates(EMPTY_VIEW_STATES);
    setHiddenTables([]);
    setHiddenGroups([]);
    setHiddenRows({});
    setStep(1);
    setMaxStep(1);
    void refreshProjects();
  }, [refreshProjects]);

  const removeProjectSources = useCallback(
    async (names: string[]) => {
      if (!currentProject || names.length === 0) return;
      setProjectBusy(true);
      setError(null);
      try {
        const view = await api.removeSources(
          currentProject.id,
          names,
          valuesRef.current,
          tableConfigsRef.current,
        );
        setCurrentProject(view.project);
        setResult(view.result);
        setSelectedSources([]);
        setViewStates(EMPTY_VIEW_STATES);
        adoptSelection(view.result);
      } catch (err) {
        setError(String(err));
      } finally {
        setProjectBusy(false);
      }
    },
    [currentProject],
  );

  const removeProjectSource = useCallback(
    async (name: string) => {
      if (
        !(await askToConfirm(
          `¿Quitar "${name}" del proyecto? Se borra la copia del archivo. El Excel ya generado no se borra.`,
          "Quitar",
        ))
      ) {
        return;
      }
      void removeProjectSources([name]);
    },
    [removeProjectSources],
  );

  const removeSelectedSources = useCallback(async () => {
    if (selectedSources.length === 0) return;
    const count = selectedSources.length;
    if (
      !(await askToConfirm(
        `¿Quitar ${count} ${
          count === 1 ? "informe" : "informes"
        } del proyecto? Se borran las copias de los archivos. El Excel ya generado no se borra.`,
        "Quitar",
      ))
    ) {
      return;
    }
    void removeProjectSources(selectedSources);
  }, [selectedSources, removeProjectSources]);

  const openSelection = useCallback(
    async (next: Selection) => {
      if (!result) return;
      const target = viewRef.current;
      updateViewState(target, { selection: next, preview: null });
      try {
        const rows =
          next.kind === "group"
            ? await api.getGroupRows(
                result.job_id,
                next.id,
                preferredOutputId(
                  tableConfigsRef.current[next.signature],
                  previewOutputIdsRef.current[next.signature],
                ),
              )
            : await api.getTableRows(result.job_id, next.id);
        updateViewState(target, { preview: rows });
      } catch (err) {
        setError(String(err));
      }
    },
    [result, updateViewState],
  );

  // The PDF is the copy saved in the project; the backend knows its path.
  const openSource = useCallback((name?: string) => {
    const jobId = resultRef.current?.job_id;
    if (!name || !jobId) return;
    void api
      .openSource(jobId, name)
      .catch((err: unknown) => setError(String(err)));
  }, []);

  const doExportAll = useCallback(async () => {
    if (!result || !currentProject) return;
    setPhase("exporting");
    try {
      const perFile =
        exportMode === "por_archivo" || exportMode === "ambos";
      const byType = exportMode === "por_tipo" || exportMode === "ambos";
      if (perFile && byType && exportSeparate) {
        // Both kinds, but in two separate files.
        const perFilePath = withSuffix(currentProject.output, "_por_informe");
        const consolidatedPath = withSuffix(
          currentProject.output,
          "_consolidado",
        );
        await api.exportAll(result.job_id, "por_archivo", perFilePath);
        await api.exportAll(result.job_id, "por_tipo", consolidatedPath);
        setSavedFiles([perFilePath, consolidatedPath]);
      } else {
        const path = await api.exportAll(
          result.job_id,
          exportMode,
          currentProject.output,
        );
        setSavedFiles([path]);
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setPhase("idle");
    }
  }, [result, exportMode, exportSeparate, currentProject]);

  const documents = result?.documents ?? [];
  const showAll = !values.only_result_tables;
  const groups = useMemo(
    () =>
      (result?.groups ?? []).filter((group) => showAll || group.is_result),
    [result, showAll],
  );
  const missingPrograms = useMemo(() => {
    const present = new Set(
      (result?.groups ?? [])
        .map((group) => group.program)
        .filter((program): program is string => Boolean(program)),
    );
    return expectedPrograms.filter((program) => !present.has(program));
  }, [result, expectedPrograms]);

  // When new groups appear, the profiles the engine declares for each group's
  // program activate by themselves (e.g. biogas → biogas profile). If the
  // program has no profiles of its own, the group keeps `default`.
  useEffect(() => {
    const list = result?.groups ?? [];
    if (list.length === 0 || profiles.length === 0) return;
    const next = { ...tableConfigsRef.current };
    let changed = false;
    for (const group of list) {
      if (next[group.config_signature]) continue;
      if (!group.is_result || group.contracted_title) continue;
      const program = group.program ?? "";
      const auto = profilesForProgram(program, profiles);
      if (auto.length === 0) continue;
      next[group.config_signature] = {
        hidden: [],
        order: [],
        renames: {},
        outputs: auto.map((profile) => ({
          id: profile.id,
          profile: profile.id,
          enabled: true,
          params: null,
        })),
        // The model workbook stacks the surface water indices (and the runoff ones)
        // on a single sheet; the WQI of the wells go separately.
        compose: program === "agua_superficial" || program === "agua_escorrentia",
      };
      changed = true;
    }
    if (!changed) return;
    tableConfigsRef.current = next;
    setTableConfigs(next);
  }, [result, profiles]);

  // With search active, all matching files are shown open; otherwise the
  // manual folding decides.
  const searching = query.trim() !== "";
  // Selecting a table opens the file that contains it.
  useEffect(() => {
    if (!selection || selection.kind !== "table") return;
    const doc = documents.find((entry) =>
      entry.tables.some((table) => table.id === selection.id),
    );
    if (!doc) return;
    setOpenDocs((prev) =>
      prev.has(doc.id) ? prev : new Set(prev).add(doc.id),
    );
  }, [selection, documents]);

  // The files and their tables, already filtered by the search.
  const filteredDocs = useMemo(() => {
    const q = query.trim().toLowerCase();
    const out: { doc: DocumentInfo; tables: TableInfo[] }[] = [];
    for (const doc of documents) {
      const tables = doc.tables.filter((table) => showAll || table.is_result);
      if (q === "" || doc.name.toLowerCase().includes(q)) {
        out.push({ doc, tables });
        continue;
      }
      const matching = tables.filter((table) =>
        table.title.toLowerCase().includes(q),
      );
      if (matching.length > 0) out.push({ doc, tables: matching });
    }
    return out;
  }, [documents, showAll, query]);

  // Files already in the project: they are flagged and not analysed again.
  const projectSources = useMemo(() => result?.sources ?? [], [result]);
  const existingNames = useMemo(
    () => new Set(projectSources.map((source) => source.name.toLowerCase())),
    [projectSources],
  );
  const sourcePrograms = useMemo(() => {
    const programs = new Map<string, string>();
    for (const group of result?.groups ?? []) {
      if (!group.program) continue;
      for (const source of group.sources) {
        if (!programs.has(source)) programs.set(source, group.program);
      }
    }
    return programs;
  }, [result]);
  const sourceGroups = useMemo(() => {
    const order = [...expectedPrograms];
    for (const source of projectSources) {
      const program = sourcePrograms.get(source.name) ?? "sin_clasificar";
      if (!order.includes(program)) order.push(program);
    }
    return order
      .map((program) => ({
        program,
        sources: projectSources.filter(
          (source) =>
            (sourcePrograms.get(source.name) ?? "sin_clasificar") === program,
        ),
      }))
      .filter((group) => group.sources.length > 0);
  }, [projectSources, sourcePrograms, expectedPrograms]);
  const visibleSourceGroups = useMemo(() => {
    const query = sourceQuery.trim().toLowerCase();
    if (!query) return sourceGroups;
    return sourceGroups
      .map((group) => ({
        ...group,
        sources: group.sources.filter((source) =>
          source.name.toLowerCase().includes(query),
        ),
      }))
      .filter((group) => group.sources.length > 0);
  }, [sourceGroups, sourceQuery]);
  const allSourcesSelected =
    projectSources.length > 0 &&
    selectedSources.length === projectSources.length;
  useEffect(() => {
    const names = new Set(projectSources.map((source) => source.name));
    setSelectedSources((current) => {
      const next = current.filter((name) => names.has(name));
      return next.length === current.length ? current : next;
    });
    setDismissedSourceNotes((current) => {
      const next = current.filter((name) => names.has(name));
      return next.length === current.length ? current : next;
    });
  }, [projectSources]);
  const tableCountByName = useMemo(
    () =>
      new Map(
        (result?.documents ?? []).map((doc) => [doc.name, doc.table_count]),
      ),
    [result],
  );
  // A second file with a name already used in the batch would overwrite the
  // first one, so it is flagged and not analysed.
  const duplicatePaths = useMemo(() => {
    const seen = new Set<string>();
    const duplicates = new Set<string>();
    for (const path of paths) {
      const name = basename(path).toLowerCase();
      if (seen.has(name)) duplicates.add(path);
      else seen.add(name);
    }
    return duplicates;
  }, [paths]);
  const freshPaths = useMemo(
    () =>
      paths.filter(
        (path) =>
          !duplicatePaths.has(path) &&
          !existingNames.has(basename(path).toLowerCase()),
      ),
    [paths, existingNames, duplicatePaths],
  );

  // The consolidated groups are shown grouped by program, filtered by the
  // search.
  const groupSections = useMemo(() => {
    const q = query.trim().toLowerCase();
    const map = new Map<string, GroupInfo[]>();
    for (const group of groups) {
      if (q !== "") {
        const title = groupTitle(
          group,
          tableConfigs[group.config_signature],
          profiles,
          programLabels,
        );
        const haystack =
          `${group.header.filter(Boolean).join(" ")} ${title} ${programLabel(group.program ?? "", programLabels)}`.toLowerCase();
        if (!haystack.includes(q)) continue;
      }
      const key = group.program ?? "";
      const list = map.get(key) ?? [];
      list.push(group);
      map.set(key, list);
    }
    return [...map.entries()].map(([program, list]) => ({
      program,
      label: programLabel(program, programLabels),
      groups: list,
    }));
  }, [groups, programLabels, tableConfigs, profiles]);

  const exportPerFile = exportMode === "por_archivo" || exportMode === "ambos";
  const exportConsolidated =
    exportMode === "por_tipo" || exportMode === "ambos";

  const toggleExportPerFile = useCallback((checked: boolean) => {
    setExportMode((current) => {
      const byType = current === "por_tipo" || current === "ambos";
      if (!checked && !byType) return current; // do not leave any active
      return modeFromFlags(checked, byType);
    });
  }, []);

  const toggleExportConsolidated = useCallback((checked: boolean) => {
    setExportMode((current) => {
      const perFile = current === "por_archivo" || current === "ambos";
      if (!checked && !perFile) return current;
      return modeFromFlags(perFile, checked);
    });
  }, []);

  const applyVisibility = useCallback(
    async (
      tables: string[],
      groupList: string[],
      configs: Record<string, TableConfig>,
      rows: Record<string, number[]>,
    ) => {
      const active = resultRef.current;
      if (!active) return;
      try {
        const data = await api.setVisibility(
          active.job_id,
          tables,
          groupList,
          configs,
          rows,
        );
        setResult(data);
      } catch (err) {
        setError(String(err));
      }
    },
    [],
  );

  const EMPTY_CONFIG: TableConfig = {
    hidden: [],
    order: [],
    renames: {},
    outputs: [{ id: "default", profile: "default", enabled: true, params: null }],
    compose: false,
  };

  const columnKeys = useMemo(() => {
    if (!preview) return [] as string[];
    // Same keys as the engine (`column_keys`): provenance with `@`, data by
    // name, and repeated ones numbered by occurrence (`resultado#2`).
    const dataStart = preview.data_start;
    const unique = (bases: string[]) => {
      const seen = new Set<string>();
      return bases.map((base) => {
        let key = base;
        let n = 2;
        while (seen.has(key)) {
          key = `${base}#${n}`;
          n += 1;
        }
        seen.add(key);
        return key;
      });
    };
    const names = preview.columns.map((column) => column.trim().toLowerCase());
    return [
      ...unique(names.slice(0, dataStart).map((name) => `@${name}`)),
      ...unique(
        names.slice(dataStart).map((name, index) => name || `#${index}`),
      ),
    ];
  }, [preview]);

  const deadColumnKeys = useMemo(() => {
    const dead = new Set<string>();
    if (!preview) return dead;
    const dataStart = preview.data_start;
    const { columns, rows } = preview;
    for (let index = dataStart; index < columns.length; index += 1) {
      if (columns[index].trim() !== "") continue;
      const hasData = rows.some(
        (row) => String(row[index] ?? "").trim() !== "",
      );
      if (!hasData) dead.add(columnKeys[index]);
    }
    return dead;
  }, [preview, columnKeys]);

  const orderedColumns = useCallback(
    (signature: string) => {
      if (!preview) return [];
      const config = tableConfigs[signature];
      const entries = preview.columns.map((column, index) => ({
        column,
        index,
        key: columnKeys[index],
      }));
      if (config && config.order.length > 0) {
        const pos = (key: string) => {
          const found = config.order.indexOf(key);
          return found < 0 ? Number.MAX_SAFE_INTEGER : found;
        };
        entries.sort((a, b) => pos(a.key) - pos(b.key));
      }
      return entries
        .filter((entry) => !deadColumnKeys.has(entry.key))
        .map((entry) => ({
          ...entry,
          name: config?.renames[entry.key] ?? entry.column,
        }));
    },
    [preview, tableConfigs, columnKeys, deadColumnKeys],
  );

  const updateConfig = useCallback(
    (signature: string, mutate: (config: TableConfig) => TableConfig) => {
      const current = tableConfigs[signature] ?? EMPTY_CONFIG;
      const next = { ...tableConfigs, [signature]: mutate(current) };
      setTableConfigs(next);
      void applyVisibility(hiddenTables, hiddenGroups, next, hiddenRows);
    },
    [tableConfigs, hiddenTables, hiddenGroups, hiddenRows, applyVisibility],
  );

  const toggleTable = useCallback(
    (id: string) => {
      const tables = (result?.documents ?? []).flatMap(
        (document) => document.tables,
      );
      const table = tables.find((item) => item.id === id);
      const group = (result?.groups ?? []).find(
        (item) =>
          item.signature === table?.signature && hiddenGroups.includes(item.id),
      );
      // A table can also be unchecked because its whole type is unchecked in
      // "Consolidado": checking it brings back only this table.
      if (table && group && !hiddenTables.includes(id)) {
        const nextGroups = hiddenGroups.filter((item) => item !== group.id);
        const siblings = tables
          .filter(
            (item) =>
              item.signature === table.signature &&
              item.id !== id &&
              !hiddenTables.includes(item.id),
          )
          .map((item) => item.id);
        const nextTables = [...hiddenTables, ...siblings];
        setHiddenGroups(nextGroups);
        setHiddenTables(nextTables);
        void applyVisibility(nextTables, nextGroups, tableConfigs, hiddenRows);
        return;
      }
      const next = hiddenTables.includes(id)
        ? hiddenTables.filter((item) => item !== id)
        : [...hiddenTables, id];
      setHiddenTables(next);
      void applyVisibility(next, hiddenGroups, tableConfigs, hiddenRows);
    },
    [
      result,
      hiddenTables,
      hiddenGroups,
      tableConfigs,
      hiddenRows,
      applyVisibility,
    ],
  );

  const toggleGroup = useCallback(
    (id: string) => {
      const group = (result?.groups ?? []).find((item) => item.id === id);
      // A group can also be hidden because all its tables are unchecked in
      // "Por archivo": checking it brings those tables back.
      if (group?.hidden && !hiddenGroups.includes(id)) {
        const nextGroups = hiddenGroups.filter((item) => item !== id);
        const tableIds = new Set(
          (result?.documents ?? []).flatMap((document) =>
            document.tables
              .filter((table) => table.signature === group.signature)
              .map((table) => table.id),
          ),
        );
        const nextTables = hiddenTables.filter((item) => !tableIds.has(item));
        setHiddenGroups(nextGroups);
        setHiddenTables(nextTables);
        void applyVisibility(nextTables, nextGroups, tableConfigs, hiddenRows);
        return;
      }
      const next = hiddenGroups.includes(id)
        ? hiddenGroups.filter((item) => item !== id)
        : [...hiddenGroups, id];
      setHiddenGroups(next);
      void applyVisibility(hiddenTables, next, tableConfigs, hiddenRows);
    },
    [
      result,
      hiddenTables,
      hiddenGroups,
      tableConfigs,
      hiddenRows,
      applyVisibility,
    ],
  );

  const toggleColumn = useCallback(
    (signature: string, key: string) => {
      updateConfig(signature, (config) => ({
        ...config,
        hidden: config.hidden.includes(key)
          ? config.hidden.filter((item) => item !== key)
          : [...config.hidden, key],
      }));
    },
    [updateConfig],
  );

  const renameColumn = useCallback(
    (signature: string, key: string, name: string) => {
      updateConfig(signature, (config) => ({
        ...config,
        renames: { ...config.renames, [key]: name },
      }));
    },
    [updateConfig],
  );

  // Asks again for the preview of what is selected in the current view.
  const refreshPreview = useCallback(async () => {
    const active = resultRef.current;
    const target = viewRef.current;
    const current = viewStatesRef.current[target].selection;
    if (!active || !current) return;
    try {
      const rows =
        current.kind === "group"
          ? await api.getGroupRows(
              active.job_id,
              current.id,
              preferredOutputId(
                tableConfigsRef.current[current.signature],
                previewOutputIdsRef.current[current.signature],
              ),
            )
          : await api.getTableRows(active.job_id, current.id);
      updateViewState(target, { preview: rows });
    } catch (err) {
      setError(String(err));
    }
  }, [updateViewState]);

  // The numbers of this table type come with a decimal dot (0.5): the
  // backend re-reads them, so what is being shown has to be refreshed.
  const toggleDecimalPoint = useCallback(
    async (signature: string) => {
      const current = tableConfigs[signature] ?? EMPTY_CONFIG;
      const next = {
        ...tableConfigs,
        [signature]: { ...current, decimal_point: !current.decimal_point },
      };
      setTableConfigs(next);
      await applyVisibility(hiddenTables, hiddenGroups, next, hiddenRows);
      await refreshPreview();
    },
    [
      tableConfigs,
      hiddenTables,
      hiddenGroups,
      hiddenRows,
      applyVisibility,
      refreshPreview,
    ],
  );

  // Changing the output changes the blocks shown in the preview.
  const refreshGroupPreview = useCallback(async (outputId?: string) => {
    const active = resultRef.current;
    const target = viewRef.current;
    const currentSelection = viewStatesRef.current[target].selection;
    if (active && currentSelection && currentSelection.kind === "group") {
      try {
        const rows = await api.getGroupRows(
          active.job_id,
          currentSelection.id,
          outputId ?? preferredOutputId(
            tableConfigsRef.current[currentSelection.signature],
            previewOutputIdsRef.current[currentSelection.signature],
          ),
        );
        updateViewState(target, { preview: rows });
      } catch (err) {
        setError(String(err));
      }
    }
  }, [updateViewState]);

  const toggleOutput = useCallback(
    async (signature: string, profile: string, enabled: boolean) => {
      const current = tableConfigsRef.current[signature] ?? EMPTY_CONFIG;
      const oldOutput = current.outputs.find((output) => output.id === profile);
      const enabledCount = enabledOutputs(current).length;
      if (!enabled && enabledCount <= 1) return;

      const outputs = oldOutput
        ? current.outputs.map((output) =>
            output.id === profile ? { ...output, enabled } : output,
          )
        : [...current.outputs, { id: profile, profile, enabled: true, params: null }];
      const next = { ...tableConfigsRef.current, [signature]: { ...current, outputs } };
      const nextOutputId = enabled
        ? profile
        : preferredOutputId(next[signature], previewOutputIdsRef.current[signature]);

      tableConfigsRef.current = next;
      previewOutputIdsRef.current = {
        ...previewOutputIdsRef.current,
        [signature]: nextOutputId,
      };
      setTableConfigs(next);
      setPreviewOutputIds(previewOutputIdsRef.current);
      await applyVisibility(hiddenTables, hiddenGroups, next, hiddenRows);
      await refreshGroupPreview(nextOutputId);
    },
    [
      hiddenTables,
      hiddenGroups,
      hiddenRows,
      applyVisibility,
      refreshGroupPreview,
    ],
  );

  const selectPreviewOutput = useCallback(
    async (signature: string, outputId: string) => {
      previewOutputIdsRef.current = {
        ...previewOutputIdsRef.current,
        [signature]: outputId,
      };
      setPreviewOutputIds(previewOutputIdsRef.current);
      await refreshGroupPreview(outputId);
    },
    [refreshGroupPreview],
  );

  const setMatrixParams = useCallback(
    async (signature: string, patch: Record<string, unknown>) => {
      const current = tableConfigsRef.current[signature] ?? EMPTY_CONFIG;
      const outputId = preferredOutputId(
        current,
        previewOutputIdsRef.current[signature],
      );
      const next = {
        ...tableConfigsRef.current,
        [signature]: {
          ...current,
          outputs: current.outputs.map((output) =>
            output.id === outputId
              ? { ...output, params: { ...asObject(output.params), ...patch } }
              : output,
          ),
        },
      };
      tableConfigsRef.current = next;
      setTableConfigs(next);
      await applyVisibility(hiddenTables, hiddenGroups, next, hiddenRows);
      await refreshGroupPreview(outputId);
    },
    [
      hiddenTables,
      hiddenGroups,
      hiddenRows,
      applyVisibility,
      refreshGroupPreview,
    ],
  );

  const reorderColumns = useCallback(
    (signature: string, fromKey: string, toKey: string) => {
      const base = orderedColumns(signature).map((entry) => entry.key);
      const stored = tableConfigs[signature]?.order ?? [];
      const keys = stored.length
        ? stored.filter((k) => base.includes(k))
        : base.slice();
      for (const k of base) if (!keys.includes(k)) keys.push(k);
      const from = keys.indexOf(fromKey);
      const to = keys.indexOf(toKey);
      if (from < 0 || to < 0 || from === to) return;
      const [moved] = keys.splice(from, 1);
      keys.splice(to, 0, moved);
      updateConfig(signature, (config) => ({ ...config, order: keys }));
    },
    [tableConfigs, orderedColumns, updateConfig],
  );

  // Changes a parameter in all the outputs of the group (title and row
  // renames apply to all the blocks of the composite sheet).
  const patchAllOutputs = useCallback(
    async (
      signature: string,
      patch: (params: Record<string, unknown>) => Record<string, unknown>,
    ) => {
      const current = tableConfigsRef.current[signature] ?? EMPTY_CONFIG;
      const next = {
        ...tableConfigsRef.current,
        [signature]: {
          ...current,
          outputs: current.outputs.map((output) => ({
            ...output,
            params: patch(asObject(output.params)),
          })),
        },
      };
      tableConfigsRef.current = next;
      setTableConfigs(next);
      await applyVisibility(hiddenTables, hiddenGroups, next, hiddenRows);
      await refreshGroupPreview();
    },
    [hiddenTables, hiddenGroups, hiddenRows, applyVisibility, refreshGroupPreview],
  );

  const renameRow = useCallback(
    (signature: string, label: string, name: string) =>
      patchAllOutputs(signature, (params) => {
        const renames = {
          ...(asObject(params.row_renames) as Record<string, string>),
        };
        const norm = (value: string) =>
          value
            .normalize("NFD")
            .replace(/[\u0300-\u036f]/g, "")
            .trim()
            .toLowerCase();
        // If the label is already the result of a rename, that key is updated;
        // otherwise a new one is created from the original label.
        const key =
          Object.keys(renames).find(
            (from) => norm(renames[from]) === norm(label),
          ) ?? label;
        if (name.trim() === "") delete renames[key];
        else renames[key] = name.trim();
        return { ...params, row_renames: renames };
      }),
    [patchAllOutputs],
  );

  const toggleCompose = useCallback(
    async (signature: string) => {
      const current = tableConfigsRef.current[signature] ?? EMPTY_CONFIG;
      const next = {
        ...tableConfigsRef.current,
        [signature]: { ...current, compose: !current.compose },
      };
      tableConfigsRef.current = next;
      setTableConfigs(next);
      await applyVisibility(hiddenTables, hiddenGroups, next, hiddenRows);
      await refreshGroupPreview();
    },
    [hiddenTables, hiddenGroups, hiddenRows, applyVisibility, refreshGroupPreview],
  );

  // Standard of quality criteria by use (bc_wqi/ccme_wqi).
  const setNorm = useCallback(
    (signature: string, norm: string) =>
      void setMatrixParams(signature, { norm }),
    [setMatrixParams],
  );

  // Adjusts one bound of a limit by hand, **for that standard only**.
  // Clearing both bounds removes the adjustment and keeps the decree value.
  const editNormLimit = useCallback(
    (
      signature: string,
      norm: string,
      parameter: string,
      min: number | null,
      max: number | null,
    ) => {
      const current = tableConfigsRef.current[signature] ?? EMPTY_CONFIG;
      const outputId = preferredOutputId(
        current,
        previewOutputIdsRef.current[signature],
      );
      const output = current.outputs.find((item) => item.id === outputId);
      const params = asObject(output?.params);
      const limits = {
        ...(asObject(params.limits) as Record<string, unknown>),
      };
      const list = Array.isArray(limits[norm])
        ? [...(limits[norm] as unknown[])]
        : [];
      const index = list.findIndex(
        (entry) => asObject(entry).parameter === parameter,
      );
      if (min === null && max === null) {
        if (index >= 0) list.splice(index, 1);
      } else if (index >= 0) {
        list[index] = { ...asObject(list[index]), parameter, min, max };
      } else {
        list.push({ parameter, min, max });
      }
      limits[norm] = list;
      void setMatrixParams(signature, { limits });
    },
    [setMatrixParams],
  );

  const toggleRow = useCallback(
    (itemId: string, index: number) => {
      // `index` is the stable identifier of the row (see `row_ids`).
      const list = hiddenRows[itemId] ?? [];
      const nextList = list.includes(index)
        ? list.filter((item) => item !== index)
        : [...list, index];
      const next = { ...hiddenRows, [itemId]: nextList };
      setHiddenRows(next);
      void applyVisibility(hiddenTables, hiddenGroups, tableConfigs, next);
    },
    [hiddenTables, hiddenGroups, tableConfigs, hiddenRows, applyVisibility],
  );

  const selectedConfig = selection
    ? tableConfigs[selection.signature]
    : undefined;
  const configuredOutputs = enabledOutputs(selectedConfig);
  const selectedOutputId = selection
    ? preferredOutputId(
        selectedConfig,
        previewOutputIds[selection.signature],
      )
    : "default";
  const selectedOutput = configuredOutputs.find(
    (output) => output.id === selectedOutputId,
  );
  const selectedProfile = selectedOutput?.profile ?? "default";
  const matrixBlocks = useMemo(() => preview?.blocks ?? [], [preview]);
  const matrixMode = selectedProfile !== "default" && matrixBlocks.length > 0;
  // Both indices (BC WQI and CCME WQI) share the view and the warnings.
  const isIndexProfile =
    selectedProfile === "bc_wqi" || selectedProfile === "ccme_wqi";
  // The pivot also accepts the «Límite» column (Decreto 1076).
  const limitsProfile = isIndexProfile || selectedProfile === "pivote";
  const wqi = isIndexProfile ? preview?.wqi : undefined;
  const limits = useMemo(
    () => (limitsProfile ? (preview?.limits ?? []) : []),
    [limitsProfile, preview],
  );
  // The matrices (comparative table and indices) accept hand-written values.
  const matrixEditable =
    matrixMode &&
    (selectedProfile === "pivote" ||
      isIndexProfile ||
      selectedProfile === "icomo" ||
      selectedProfile === "icosus" ||
      selectedProfile === "ica");
  const matrixSamples = useMemo(
    () =>
      wqi?.samples ??
      (() => {
        const block = matrixBlocks[0];
        const limitColumns = new Set(block?.limit_columns ?? []);
        return (block?.columns ?? []).filter(
          (_, index) => index > 0 && !limitColumns.has(index),
        );
      })(),
    [wqi, matrixBlocks],
  );
  const manualValues = useMemo(() => preview?.manual ?? {}, [preview]);
  // Samples of a matrix row that still have no data.
  const emptySamples = useCallback(
    (row: SettingsValue[]) => {
      const columns = matrixBlocks[0]?.columns ?? [];
      return matrixSamples.filter((sample) => {
        const index = columns.lastIndexOf(sample);
        return index < 0 || String(row[index] ?? "").trim() === "";
      });
    },
    [matrixBlocks, matrixSamples],
  );
  // Rows filled by hand that later received samples.
  const staleFills = (matrixBlocks[0]?.rows ?? []).filter((row) => {
    const entry = manualValues[String(row[0] ?? "")];
    return Boolean(entry?.all) && emptySamples(row).length > 0;
  }).length;
  // Limits that found no data (only in the indices; the pivot does not warn).
  // Those without even a row in the matrix are appended at the end so they
  // can be filled in.
  const missingLimits = useMemo(
    () =>
      isIndexProfile
        ? limits.filter(
            (limit) =>
              (limit.min !== null || limit.max !== null) &&
              limit.measured === 0 &&
              // If the only thing there is are inconclusive «<» results, it is not a
              // "sin dato" limit: it is shown in its own section.
              limit.below_detection === 0,
          )
        : [],
    [isIndexProfile, limits],
  );
  const limitWarnings = missingLimits.length;
  const limitExtraRows = useMemo(
    () =>
      missingLimits
        .filter((limit) => limit.rows.length === 0)
        .map((limit) => [
          limit.parameter,
          limit.label,
          ...(wqi?.samples ?? []).map(() => ""),
        ]),
    [missingLimits, wqi],
  );

  // Header labels available for sorting (e.g. SITIO, FECHA).
  const matrixSortOptions = useMemo(() => {
    const block = matrixBlocks[0];
    if (!block?.header_rows?.length) return [] as string[];
    const labels = block.header_rows
      .map((row) => String(row[0] ?? ""))
      .filter((label) => label.trim() !== "");
    return Array.from(new Set(labels));
  }, [matrixBlocks]);

  const matrixParams = useMemo(
    () =>
      selection
        ? asObject(selectedOutput?.params)
        : ({} as Record<string, unknown>),
    [selection, selectedOutput],
  );
  const rawSort = Array.isArray(matrixParams.column_sort)
    ? (matrixParams.column_sort as unknown[]).map(String)
    : [];
  // Two positional slots: changing one does not move the other.
  const sortPrimary = rawSort[0] ?? "";
  const sortSecondary = rawSort[1] ?? "";
  const hasSort = sortPrimary.trim() !== "" || sortSecondary.trim() !== "";
  const matrixHasManualOrder =
    Array.isArray(matrixParams.column_order) &&
    (matrixParams.column_order as unknown[]).length > 0;

  const wqiParams = matrixParams as WqiParams;
  // «Límite» columns of the pivot: the explicit list or, if there is none, the
  // active standard when the old switch (`show_limits`) is on.
  const limitNorms = (
    Array.isArray(matrixParams.limit_norms)
      ? (matrixParams.limit_norms as unknown[])
      : typeof matrixParams.show_limits === "boolean" &&
          matrixParams.show_limits
        ? [
            typeof matrixParams.norm === "string"
              ? matrixParams.norm
              : "agricola",
          ]
        : []
  ).map(String);
  // Active standard and hand-adjusted limits (only to mark them in the editor).
  const activeNorm =
    typeof matrixParams.norm === "string"
      ? matrixParams.norm
      : (limitNorms[0] ?? "agricola");
  // Parameters adjusted by hand, **per standard** (to mark them in the editor).
  const normOverrides = new Map<string, Set<string>>(
    Object.entries(asObject(matrixParams.limits)).map(([norm, list]) => [
      norm,
      new Set(
        (Array.isArray(list) ? list : []).map((entry) =>
          String(asObject(entry).parameter ?? ""),
        ),
      ),
    ]),
  );
  // Shows or hides the «Límite» column of a standard in the pivot. The standard
  // editor edits all the active ones at once.
  const toggleLimitNorm = (signature: string, norm: string) => {
    const active = limitNorms.includes(norm);
    const next = active
      ? limitNorms.filter((item) => item !== norm)
      : [...limitNorms, norm];
    // The old switch (`show_limits`) is turned off, since otherwise it would
    // show the column again when the list is emptied.
    void setMatrixParams(signature, { limit_norms: next, show_limits: false });
  };
  // The hand-written values belong to the open project, not to the shared
  // configuration: they are saved in it and the view is requested again.
  const saveManual = useCallback(
    async (signature: string, manual: Record<string, ManualEntry>) => {
      const active = resultRef.current;
      if (!active) return;
      try {
        await api.setManual(active.job_id, signature, manual);
        await refreshGroupPreview();
        // The correction also changes the report sheet: its preview is requested
        // again so it does not keep the old value.
        const table = viewStatesRef.current.archivo.selection;
        if (table) {
          const rows = await api.getTableRows(active.job_id, table.id);
          updateViewState("archivo", { preview: rows });
        }
      } catch (err) {
        setError(String(err));
      }
    },
    [refreshGroupPreview, updateViewState],
  );

  // Corrects a value of the matrix. Leaving it empty removes the correction
  // and restores the report value.
  const editMatrixCell = useCallback(
    (signature: string, row: string, sample: string, value: string) => {
      void saveManual(
        signature,
        cleanManual({
          ...manualValues,
          [row]: {
            ...manualValues[row],
            samples: { ...(manualValues[row]?.samples ?? {}), [sample]: value },
          },
        }),
      );
    },
    [manualValues, saveManual],
  );

  const setMatrixSort = useCallback(
    (signature: string, level: number, value: string) => {
      const slots = [sortPrimary, sortSecondary];
      slots[level] = value;
      const other = level === 0 ? 1 : 0;
      // The same key cannot be in both slots.
      if (value && slots[other] === value) slots[other] = "";
      // The positions are kept; only trailing empty ones are trimmed.
      while (slots.length > 0 && slots[slots.length - 1] === "") slots.pop();
      void setMatrixParams(signature, {
        // Changing the automatic order discards the previous manual order.
        column_sort: slots,
        column_order: [],
      });
    },
    [sortPrimary, sortSecondary, setMatrixParams],
  );

  const resetMatrixOrder = useCallback(
    (signature: string) => {
      void setMatrixParams(signature, { column_sort: [], column_order: [] });
    },
    [setMatrixParams],
  );

  const reorderMatrixColumns = useCallback(
    (signature: string, fromId: string, toId: string) => {
      // The first matrix table has only the sample columns (without the
      // Excesos/Máximo ones); the order is computed from that list.
      const base = matrixBlocks[0];
      if (!base) return;
      const ids = base.columns.slice(1);
      const from = ids.indexOf(fromId);
      const to = ids.indexOf(toId);
      if (from < 0 || to < 0 || from === to) return;
      const next = ids.slice();
      const [moved] = next.splice(from, 1);
      next.splice(to, 0, moved);
      void setMatrixParams(signature, { column_order: next });
    },
    [matrixBlocks, setMatrixParams],
  );

  const visiblePreview = useMemo(() => {
    if (!preview || !selection) {
      return { columns: [], rows: [] as SettingsValue[][] };
    }
    const hidden = new Set(tableConfigs[selection.signature]?.hidden ?? []);
    const keep = orderedColumns(selection.signature).filter(
      (entry) => !hidden.has(entry.key),
    );
    return {
      columns: keep.map((entry) => ({ key: entry.key, name: entry.name })),
      rows: preview.rows.map((row) => keep.map((entry) => row[entry.index] ?? "")),
    };
  }, [preview, selection, tableConfigs, orderedColumns]);

  // Hidden rows are saved by stable identifier; the table needs them as
  // positions within what is displayed.
  const hiddenRowIndexes = useMemo(() => {
    if (!preview || !selection) return [] as number[];
    const hidden = new Set(hiddenRows[selection.id] ?? []);
    return preview.rows
      .map((_, index) => index)
      .filter((index) => hidden.has(preview.row_ids?.[index] ?? index));
  }, [preview, selection, hiddenRows]);

  // The props of the tables are kept stable so that a change elsewhere in the
  // app (the search, a notice…) does not redraw them row by row.
  const tableToggleRow = useCallback(
    (index: number) => {
      if (!selection || !preview) return;
      toggleRow(selection.id, preview.row_ids?.[index] ?? index);
    },
    [selection, preview, toggleRow],
  );
  const tableRenameColumn = useCallback(
    (key: string, name: string) => {
      if (!selection) return;
      renameColumn(selection.signature, key, name);
    },
    [selection, renameColumn],
  );
  const tableReorderColumns = useCallback(
    (fromKey: string, toKey: string) => {
      if (!selection) return;
      reorderColumns(selection.signature, fromKey, toKey);
    },
    [selection, reorderColumns],
  );

  const matrixExtra = useMemo(
    () =>
      wqi && limitExtraRows.length > 0
        ? {
            title: "Con límite, pero sin dato en los informes",
            rows: limitExtraRows,
          }
        : undefined,
    [wqi, limitExtraRows],
  );
  const matrixRowNote = useMemo(() => {
    if (!matrixEditable || !selection) return undefined;
    const signature = selection.signature;
    return (label: string, row: SettingsValue[]) => (
      <BcWqiRowNote
        label={label}
        empty={emptySamples(row)}
        summary={wqi}
        params={wqiParams}
        manual={manualValues}
        onChange={(patch) => void setMatrixParams(signature, patch)}
        onManual={(manual) => void saveManual(signature, manual)}
      />
    );
  }, [
    matrixEditable,
    selection,
    emptySamples,
    wqi,
    wqiParams,
    manualValues,
    setMatrixParams,
    saveManual,
  ]);
  const matrixEdit = useMemo(
    () =>
      matrixEditable && selection
        ? {
            samples: matrixSamples,
            onEdit: (row: string, sample: string, value: string) =>
              editMatrixCell(selection.signature, row, sample, value),
          }
        : undefined,
    [matrixEditable, selection, matrixSamples, editMatrixCell],
  );
  const matrixReorder = useCallback(
    (from: string, to: string) => {
      if (!selection) return;
      reorderMatrixColumns(selection.signature, from, to);
    },
    [selection, reorderMatrixColumns],
  );
  const matrixRenameRow = useCallback(
    (label: string, name: string) => {
      if (!selection) return;
      renameRow(selection.signature, label, name);
    },
    [selection, renameRow],
  );

  if (!currentProject) {
    return (
      <ProjectPicker
        projects={projects}
        busy={projectBusy}
        scale={scale}
        onScaleChange={setScale}
        onOpen={(id) => void openProject(id)}
        onCreate={(name, output) => void createProject(name, output)}
        onDelete={(id) => void deleteProject(id)}
      />
    );
  }

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex items-center justify-between gap-4 border-b border-gray-200 bg-white px-6 py-4">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <h1 className="truncate text-xl font-bold text-gray-900">
              {currentProject.name}
            </h1>
            {missingDismissed && missingPrograms.length > 0 ? (
              <button
                type="button"
                onClick={() => setMissingDismissed(false)}
                className="shrink-0 rounded-full bg-amber-100 px-2.5 py-1 text-xs font-semibold text-amber-900 hover:bg-amber-200"
                title="Ver los informes que faltan"
              >
                Faltan {missingPrograms.length}
              </button>
            ) : null}
          </div>
          <p className="truncate text-sm text-gray-500">Consucaribe · {currentProject.output}</p>
        </div>
        <div className="flex shrink-0 items-center gap-3">
          <Button variant="secondary" onClick={changeProject}>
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
          <Stepper current={step} maxReached={maxStep} onSelect={setStep} />
        </div>
      </header>

      {error ? (
        <div className="flex items-start justify-between gap-4 border-b border-red-200 bg-red-50 px-6 py-3 text-red-800">
          <div>{error}</div>
          <button
            type="button"
            onClick={() => setError(null)}
            className="shrink-0 rounded p-1 text-red-700 hover:bg-red-100"
            title="Cerrar aviso"
            aria-label="Cerrar aviso"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      ) : null}

      {result && missingPrograms.length > 0 && !missingDismissed ? (
        <div className="flex items-start justify-between gap-4 border-b border-amber-200 bg-amber-50 px-6 py-3 text-sm text-amber-900">
          <div>
            <span className="font-semibold">No hay informes cargados de:</span>{" "}
            {missingPrograms
              .map((program) => programLabel(program, programLabels))
              .join(", ")}
            .
          </div>
          <button
            type="button"
            onClick={() => setMissingDismissed(true)}
            className="shrink-0 rounded p-1 text-amber-700 hover:bg-amber-100"
            title="Ocultar por ahora"
            aria-label="Ocultar por ahora"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      ) : null}

      <div className="flex min-h-0 flex-1">
        <main className="min-h-0 min-w-0 flex-1 overflow-y-auto overflow-x-hidden p-6">
          {step === 1 ? (
            <div
              className={`fade-in mx-auto grid w-full gap-5 md:items-start ${
                projectSources.length > 0
                  ? "max-w-6xl md:grid-cols-2"
                  : "max-w-5xl md:grid-cols-[1fr_18rem]"
              }`}
            >
                <div
                  className={`min-w-0 md:col-start-1 ${
                    projectSources.length > 0 ? "md:row-start-2" : "md:row-start-1"
                  }`}
                >
                  <FileDrop
                    dragging={dragging}
                    onPick={async () => addPaths(await api.pickPdfFiles())}
                  />
                </div>
                {projectSources.length > 0 ? (
                  <Card className="min-w-0 p-4 md:col-start-2 md:row-span-3 md:row-start-1">
                    <p className="mb-3 text-lg font-semibold text-gray-800">
                      Ya en el proyecto
                    </p>
                    <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                      <span className="text-sm font-semibold text-gray-500">
                        Informes en el proyecto ({projectSources.length})
                      </span>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() =>
                            setSelectedSources(
                              allSourcesSelected
                                ? []
                                : projectSources.map((source) => source.name),
                            )
                          }
                          className="text-sm font-medium text-blue-700 hover:underline"
                        >
                          {allSourcesSelected
                            ? "Quitar selección"
                            : "Seleccionar todos"}
                        </button>
                        <Button
                          variant="danger"
                          className="px-3 py-1.5 text-sm"
                          onClick={removeSelectedSources}
                          disabled={selectedSources.length === 0 || projectBusy}
                        >
                          <Trash2 className="h-4 w-4" />
                          Quitar seleccionados ({selectedSources.length})
                        </Button>
                      </div>
                    </div>
                    <div className="relative mb-2">
                      <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-gray-400" />
                      <input
                        type="search"
                        value={sourceQuery}
                        onChange={(event) => setSourceQuery(event.target.value)}
                        placeholder="Buscar informe…"
                        className="w-full rounded-lg border border-gray-300 bg-white py-2 pl-9 pr-3 text-sm text-gray-800 outline-none focus:border-blue-400"
                      />
                    </div>
                    {visibleSourceGroups.length === 0 ? (
                      <p className="rounded-lg border border-dashed border-gray-200 px-3 py-4 text-sm text-gray-500">
                        No hay informes que coincidan con la búsqueda.
                      </p>
                    ) : (
                      <div className="max-h-[30rem] space-y-2 overflow-y-auto pr-1">
                        {visibleSourceGroups.map((group) => {
                          const label =
                            group.program === "sin_clasificar"
                              ? "Sin clasificar"
                              : programLabel(group.program, programLabels);
                          const open =
                            sourceQuery.trim() !== "" ||
                            expandedSourceGroups.includes(group.program);
                          const allInGroup = group.sources.every((source) =>
                            selectedSources.includes(source.name),
                          );
                          return (
                            <div
                              key={group.program}
                              className="overflow-hidden rounded-lg border border-gray-200"
                            >
                              <div className="flex items-center gap-2 bg-gray-50 px-3 py-2">
                                <input
                                  type="checkbox"
                                  checked={allInGroup}
                                  onChange={() =>
                                    setSelectedSources((current) => {
                                      const names = group.sources.map(
                                        (source) => source.name,
                                      );
                                      const all = names.every((name) =>
                                        current.includes(name),
                                      );
                                      return all
                                        ? current.filter(
                                            (name) => !names.includes(name),
                                          )
                                        : [...new Set([...current, ...names])];
                                    })
                                  }
                                  aria-label={`Seleccionar ${label}`}
                                  className="h-4 w-4 shrink-0 accent-blue-700"
                                />
                                <button
                                  type="button"
                                  onClick={() => {
                                    if (sourceQuery.trim() !== "") return;
                                    setExpandedSourceGroups((current) =>
                                      current.includes(group.program)
                                        ? current.filter(
                                            (program) =>
                                              program !== group.program,
                                          )
                                        : [...current, group.program],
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
                                    {label}
                                  </span>
                                  <span className="text-xs text-gray-400">
                                    ({group.sources.length})
                                  </span>
                                </button>
                              </div>
                              {open ? (
                                <ul className="space-y-1 border-t border-gray-100 p-2">
                                  {group.sources.map((source) => (
                                    <li
                                      key={source.name}
                                      className={`flex items-center gap-2 rounded-lg px-2 py-1.5 ${
                                        selectedSources.includes(source.name)
                                          ? "bg-blue-50"
                                          : "bg-white"
                                      }`}
                                    >
                                      <input
                                        type="checkbox"
                                        checked={selectedSources.includes(
                                          source.name,
                                        )}
                                        onChange={() =>
                                          setSelectedSources((current) =>
                                            current.includes(source.name)
                                              ? current.filter(
                                                  (name) =>
                                                    name !== source.name,
                                                )
                                              : [...current, source.name],
                                          )
                                        }
                                        aria-label={`Seleccionar ${source.name}`}
                                        className="h-4 w-4 shrink-0 accent-blue-700"
                                      />
                                      <FileText className="h-4 w-4 shrink-0 text-red-600" />
                                      <button
                                        type="button"
                                        onClick={() => openSource(source.name)}
                                        title="Abrir archivo"
                                        className="min-w-0 flex-1 truncate text-left text-sm text-gray-700 hover:underline"
                                      >
                                        {source.name}
                                      </button>
                                      {source.note &&
                                      !dismissedSourceNotes.includes(source.name) ? (
                                        <span className="flex min-w-0 shrink items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-xs text-amber-800">
                                          <span
                                            className="min-w-0 truncate"
                                            title={source.note}
                                          >
                                            {source.note}
                                          </span>
                                          <button
                                            type="button"
                                            onClick={() =>
                                              setDismissedSourceNotes((current) => [
                                                ...current,
                                                source.name,
                                              ])
                                            }
                                            className="shrink-0 rounded p-0.5 text-amber-700 hover:bg-amber-100"
                                            title="Ocultar aviso"
                                            aria-label="Ocultar aviso"
                                          >
                                            <X className="h-3 w-3" />
                                          </button>
                                        </span>
                                      ) : (
                                        <span className="shrink-0 text-xs text-gray-400">
                                          {tableCountByName.get(source.name) ?? 0}{" "}
                                          tablas
                                        </span>
                                      )}
                                      <button
                                        type="button"
                                        title="Quitar del proyecto"
                                        onClick={() =>
                                          removeProjectSource(source.name)
                                        }
                                        disabled={projectBusy}
                                        className="shrink-0 rounded p-1 text-gray-400 hover:bg-red-50 hover:text-red-700 disabled:opacity-40"
                                      >
                                        <Trash2 className="h-4 w-4" />
                                      </button>
                                    </li>
                                  ))}
                                </ul>
                              ) : null}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </Card>
                ) : null}
                {paths.length > 0 ? (
                  <Card
                    className={`min-w-0 p-4 md:col-start-1 ${
                      projectSources.length > 0 ? "md:row-start-3" : "md:row-start-2"
                    }`}
                  >
                    <div className="mb-2 flex items-center justify-between">
                      <span className="text-sm font-semibold text-gray-500">
                        {paths.length}{" "}
                        {paths.length === 1 ? "archivo" : "archivos"} por añadir
                      </span>
                      <Button
                        variant="danger"
                        onClick={() => setPaths([])}
                      >
                        Quitar todos
                      </Button>
                    </div>
                    <ul className="space-y-2">
                      {paths.map((path) => (
                        <FileRow
                          key={path}
                          name={basename(path)}
                          note={
                            existingNames.has(basename(path).toLowerCase())
                              ? "Ya estaba agregado"
                              : duplicatePaths.has(path)
                                ? "Ya hay otro archivo con este nombre"
                                : undefined
                          }
                          onRemove={() =>
                            setPaths((current) =>
                              current.filter((p) => p !== path),
                            )
                          }
                        />
                      ))}
                    </ul>
                  </Card>
                ) : null}
              <div
                className={`min-w-0 ${
                  projectSources.length > 0
                    ? "md:col-start-1 md:row-start-1"
                    : "md:col-start-2 md:row-span-2 md:row-start-1 md:sticky md:top-0"
                }`}
              >
                <Card className="space-y-4">
                  <div>
                    <p className="text-sm font-semibold text-gray-500">
                      Archivos por añadir
                    </p>
                    <p className="text-3xl font-bold text-gray-900">
                      {freshPaths.length}
                    </p>
                    {paths.length > 0 && freshPaths.length === 0 ? (
                      <p className="mt-1 text-sm text-amber-700">
                        Todos los seleccionados ya estaban agregados al
                        proyecto o tienen un nombre repetido.
                      </p>
                    ) : null}
                  </div>
                  <Button
                    className="w-full px-6 py-3 text-lg"
                    onClick={() => analyze()}
                    disabled={freshPaths.length === 0 || busy}
                  >
                    Añadir lote
                  </Button>
                </Card>
              </div>
            </div>
          ) : null}

          {step === 2 && result ? (
            <div className="fade-in flex h-full flex-col gap-4">
              <OptionsInline
                fields={fields}
                values={values}
                onChange={handleSettingChange}
                applying={applying}
              />
              <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[21rem_1fr] gap-6">
              <div className="flex min-h-0 flex-col">
                <div className="shrink-0">
                  <div className="mb-2 flex rounded-lg border border-gray-200 bg-white p-1">
                    <ViewButton active={view === "archivo"} onClick={() => setView("archivo")}>
                      Por archivo
                    </ViewButton>
                    <ViewButton
                      active={view === "consolidado"}
                      onClick={() => setView("consolidado")}
                    >
                      Consolidado
                    </ViewButton>
                  </div>

                  <div className="mb-3 flex items-center gap-1.5">
                    <input
                      type="search"
                      value={query}
                      onChange={(event) => setQuery(event.target.value)}
                      placeholder="Buscar archivo, tabla o grupo…"
                      className="min-w-0 flex-1 rounded-lg border border-gray-300 bg-white px-3 py-1.5 text-sm"
                    />
                    <button
                      type="button"
                      title="Expandir todo"
                      onClick={() =>
                        view === "archivo"
                          ? setOpenDocs(new Set(documents.map((doc) => doc.id)))
                          : setCollapsedSections(new Set())
                      }
                      className="shrink-0 rounded-lg border border-gray-200 p-1.5 text-gray-500 hover:bg-gray-100"
                    >
                      <ChevronsDown className="h-4 w-4" />
                    </button>
                    <button
                      type="button"
                      title="Contraer todo"
                      onClick={() =>
                        view === "archivo"
                          ? setOpenDocs(new Set())
                          : setCollapsedSections(
                              new Set(groupSections.map((section) => section.program)),
                            )
                      }
                      className="shrink-0 rounded-lg border border-gray-200 p-1.5 text-gray-500 hover:bg-gray-100"
                    >
                      <ChevronsUp className="h-4 w-4" />
                    </button>
                  </div>
                </div>

                <div className="min-h-0 flex-1 overflow-y-auto">
                {view === "archivo"
                  ? filteredDocs.map(({ doc, tables }) => {
                      const open = searching || openDocs.has(doc.id);
                      return (
                        <div
                          key={doc.id}
                          className="mb-3 rounded-xl border border-gray-200 bg-white"
                        >
                          <div
                            className={cn(
                              "group sticky top-0 z-10 flex cursor-pointer select-none items-start gap-2 border-b border-gray-200 bg-gray-100 px-3 py-2 text-sm font-semibold text-gray-700 hover:bg-gray-200",
                              open ? "rounded-t-xl" : "rounded-xl",
                            )}
                            onClick={() =>
                              setOpenDocs((prev) => {
                                const next = new Set(prev);
                                if (next.has(doc.id)) next.delete(doc.id);
                                else next.add(doc.id);
                                return next;
                              })
                            }
                            onDoubleClick={() => openSource(doc.name)}
                            title="Clic para abrir o cerrar · doble clic para abrir el archivo"
                          >
                            <ChevronRight
                              className={cn(
                                "mt-0.5 h-4 w-4 shrink-0 text-gray-400 transition-transform",
                                open && "rotate-90",
                              )}
                            />
                            <FileText className="mt-0.5 h-4 w-4 shrink-0 text-red-600" />
                            <span
                              className="min-w-0 flex-1 break-words"
                              title={doc.name}
                            >
                              {doc.name}
                            </span>
                            <span className="shrink-0 rounded bg-white px-2 py-0.5 text-xs font-semibold text-gray-500">
                              {tables.length}{" "}
                              {tables.length === 1 ? "tabla" : "tablas"}
                            </span>
                            <button
                              type="button"
                              onClick={(event) => {
                                event.stopPropagation();
                                openSource(doc.name);
                              }}
                              onDoubleClick={(event) => event.stopPropagation()}
                              title="Abrir archivo"
                              className="shrink-0 rounded p-0.5 text-gray-400 hover:bg-gray-300 hover:text-gray-700"
                            >
                              <ExternalLink className="h-3.5 w-3.5" />
                            </button>
                          </div>
                          {open ? (
                            <ul className="border-l-4 border-gray-100 p-1.5">
                              {tables.map((table) => (
                                <li key={table.id} className="group flex items-center gap-1.5">
                                  <input
                                    type="checkbox"
                                    className="h-4 w-4 shrink-0 accent-blue-700"
                                    checked={!table.hidden}
                                    onChange={() => toggleTable(table.id)}
                                    title="Incluir en el archivo"
                                  />
                                  <Button
                                    variant="ghost"
                                    className={`min-w-0 flex-1 justify-start break-words px-2 py-1 text-left text-sm ${
                                      selection?.id === table.id ? "bg-blue-100" : ""
                                    }`}
                                    onClick={() =>
                                      openSelection({
                                        kind: "table",
                                        id: table.id,
                                        label: table.title,
                                        signature: table.config_signature,
                                      })
                                    }
                                    onDoubleClick={() => openSource(table.source)}
                                    title="Doble clic para abrir el archivo"
                                  >
                                    {table.title} · {table.row_count} filas
                                  </Button>
                                  <button
                                    type="button"
                                    onClick={() => openSource(table.source)}
                                    title="Abrir archivo"
                                    className="shrink-0 rounded p-1 text-gray-400 opacity-0 transition-opacity hover:bg-gray-200 hover:text-gray-700 group-hover:opacity-100"
                                  >
                                    <ExternalLink className="h-4 w-4" />
                                  </button>
                                </li>
                              ))}
                            </ul>
                          ) : null}
                        </div>
                      );
                    })
                  : groupSections.map((section) => {
                      const collapsed = collapsedSections.has(section.program);
                      return (
                        <div
                          key={section.program || "sin-programa"}
                          className="mb-3"
                        >
                          <button
                            type="button"
                            onClick={() =>
                              setCollapsedSections((prev) => {
                                const next = new Set(prev);
                                if (next.has(section.program))
                                  next.delete(section.program);
                                else next.add(section.program);
                                return next;
                              })
                            }
                            className="sticky top-0 z-10 flex w-full items-center gap-2 rounded-lg border border-gray-200 bg-white px-3 py-2 text-left text-xs font-semibold uppercase tracking-wide text-gray-500 hover:bg-gray-100"
                          >
                            <ChevronRight
                              className={cn(
                                "h-3.5 w-3.5 shrink-0 text-gray-400 transition-transform",
                                !collapsed && "rotate-90",
                              )}
                            />
                            {section.label}
                            <span className="ml-auto shrink-0 rounded bg-gray-100 px-2 py-0.5 text-gray-500">
                              {section.groups.length}
                            </span>
                          </button>
                          {collapsed ? null : (
                            <ul className="mt-1">
                              {section.groups.map((group) => (
                                <li
                                  key={group.id}
                                  className="group mb-1 flex list-none items-center gap-1.5"
                                >
                                  <input
                                    type="checkbox"
                                    className="h-4 w-4 shrink-0 accent-blue-700"
                                    checked={!group.hidden}
                                    onChange={() => toggleGroup(group.id)}
                                    title="Incluir en el archivo"
                                  />
                                  <Button
                                    variant="ghost"
                                    className={`min-w-0 flex-1 justify-start break-words px-2 py-1 text-left text-sm ${
                                      selection?.id === group.id ? "bg-blue-100" : ""
                                    }`}
                                    onClick={() =>
                                      openSelection({
                                        kind: "group",
                                        id: group.id,
                                        label: "consolidado",
                                        signature: group.config_signature,
                                      })
                                    }
                                    onDoubleClick={() =>
                                      openSource(group.sources[0])
                                    }
                                    title={group.header.filter(Boolean).join(" · ")}
                                  >
                                    {groupTitle(
                                      group,
                                      tableConfigs[group.config_signature],
                                      profiles,
                                      programLabels,
                                    ) ||
                                      group.header
                                        .filter(Boolean)
                                        .slice(0, 3)
                                        .join(" · ")}{" "}
                                    · {group.row_count} filas
                                  </Button>
                                  <button
                                    type="button"
                                    onClick={() => openSource(group.sources[0])}
                                    title="Abrir archivo de origen"
                                    className="shrink-0 rounded p-1 text-gray-400 opacity-0 transition-opacity hover:bg-gray-200 hover:text-gray-700 group-hover:opacity-100"
                                  >
                                    <ExternalLink className="h-4 w-4" />
                                  </button>
                                </li>
                              ))}
                            </ul>
                          )}
                        </div>
                      );
                    })}

                {view === "archivo" && filteredDocs.length === 0 ? (
                  <p className="px-2 py-4 text-sm text-gray-500">
                    {searching ? `Sin archivos para «${query}».` : "Sin archivos."}
                  </p>
                ) : null}
                {view === "consolidado" && groupSections.length === 0 ? (
                  <p className="px-2 py-4 text-sm text-gray-500">
                    {searching ? `Sin grupos para «${query}».` : "Sin grupos."}
                  </p>
                ) : null}
                </div>
              </div>

              <div className="relative flex min-h-0 min-w-0 flex-col">
                {preview ? (
                  <>
                    <div className="mb-2 flex items-start gap-3">
                      <div className="min-w-0">
                        <h3 className="text-lg font-bold text-gray-900">
                          {selection?.label}
                        </h3>
                        <p className="text-sm text-gray-500">
                          {preview.row_count} filas
                          {hiddenRowIndexes.length > 0 ? (
                            <span className="ml-2 rounded bg-blue-100 px-2 py-0.5 text-xs font-semibold text-blue-800">
                              {hiddenRowIndexes.length} ocultas (no se
                              exportan)
                            </span>
                          ) : null}
                          {!matrixMode && deadColumnKeys.size > 0 ? (
                            <span className="ml-2 rounded bg-gray-100 px-2 py-0.5 text-xs font-semibold text-gray-600">
                              {deadColumnKeys.size} columna
                              {deadColumnKeys.size === 1 ? "" : "s"} vacía
                              {deadColumnKeys.size === 1 ? "" : "s"} omitida
                              {deadColumnKeys.size === 1 ? "" : "s"} (sin cabecera
                              ni datos)
                            </span>
                          ) : null}
                        </p>
                      </div>
                      <div className="ml-auto flex shrink-0 items-center gap-2">
                        {selection &&
                        selection.kind === "group" &&
                        configuredOutputs.length > 1 &&
                        !tableConfigs[selection.signature]?.compose ? (
                          <div
                            className="flex flex-wrap justify-end gap-1.5"
                            aria-label="Vista previa de las hojas"
                          >
                            {configuredOutputs.map((output) => {
                              const profile = profiles.find(
                                (item) => item.id === output.profile,
                              );
                              const label = profile?.name ?? output.profile;
                              return (
                                <button
                                  key={output.id}
                                  type="button"
                                  aria-pressed={output.id === selectedOutputId}
                                  title={profile?.description}
                                  onClick={() =>
                                    void selectPreviewOutput(
                                      selection.signature,
                                      output.id,
                                    )
                                  }
                                  className={`rounded-lg border px-3 py-1.5 text-sm font-semibold ${
                                    output.id === selectedOutputId
                                      ? "border-blue-700 bg-blue-700 text-white"
                                      : "border-gray-300 bg-white text-gray-700 hover:bg-gray-100"
                                  }`}
                                >
                                  {label}
                                </button>
                              );
                            })}
                          </div>
                        ) : null}
                        {selection ? (
                          <button
                            type="button"
                            onClick={() => setOptionsOpen(true)}
                            className="flex shrink-0 items-center gap-2 rounded-lg border border-blue-700 bg-blue-50 px-3 py-2 text-sm font-semibold text-blue-700 hover:bg-blue-100"
                            title="Hojas incluidas, norma, orden, columnas…"
                          >
                            <SlidersHorizontal className="h-4 w-4" />
                            Opciones
                          </button>
                        ) : null}
                      </div>
                    </div>
                    {selection && optionsOpen ? (
                      <ReviewOptions
                        selection={selection}
                        onClose={() => setOptionsOpen(false)}
                        wqi={wqi}
                        limitWarnings={limitWarnings}
                        staleFills={staleFills}
                        profiles={profiles}
                        outputs={selectedConfig?.outputs ?? EMPTY_CONFIG.outputs}
                        toggleOutput={toggleOutput}
                        configuredOutputs={configuredOutputs}
                        tableConfigs={tableConfigs}
                        toggleCompose={toggleCompose}
                        selectedProfile={selectedProfile}
                        limitNorms={limitNorms}
                        toggleLimitNorm={toggleLimitNorm}
                        limitsProfile={limitsProfile}
                        limits={limits}
                        norms={norms}
                        activeNorm={activeNorm}
                        normOverrides={normOverrides}
                        setNorm={setNorm}
                        editNormLimit={editNormLimit}
                        matrixMode={matrixMode}
                        matrixSortOptions={matrixSortOptions}
                        sortPrimary={sortPrimary}
                        sortSecondary={sortSecondary}
                        setMatrixSort={setMatrixSort}
                        hasSort={hasSort}
                        matrixHasManualOrder={matrixHasManualOrder}
                        resetMatrixOrder={resetMatrixOrder}
                        matrixEditable={matrixEditable}
                        orderedColumns={orderedColumns}
                        toggleColumn={toggleColumn}
                        toggleDecimalPoint={toggleDecimalPoint}
                        setParams={setMatrixParams}
                      />
                    ) : null}
                    <div className="min-h-0 flex-1">
                      {matrixMode ? (
                        <MatrixTable
                          blocks={matrixBlocks}
                          extra={matrixExtra}
                          rowNote={matrixRowNote}
                          editable={matrixEdit}
                          onReorder={selection ? matrixReorder : undefined}
                          onRenameRow={selection ? matrixRenameRow : undefined}
                        />
                      ) : (
                        <DataTable
                          columns={visiblePreview.columns}
                          rows={visiblePreview.rows}
                          hiddenRows={hiddenRowIndexes}
                          onToggleRow={selection ? tableToggleRow : undefined}
                          onRename={selection ? tableRenameColumn : undefined}
                          onReorder={selection ? tableReorderColumns : undefined}
                        />
                      )}
                    </div>
                  </>
                ) : (
                  <Card className="flex h-48 items-center justify-center text-gray-500">
                    Selecciona una tabla para verla aquí.
                  </Card>
                )}
              </div>
            </div>
            </div>
          ) : null}

          {step === 3 && result ? (
            <div className="fade-in mx-auto max-w-2xl space-y-5">
              <Card>
                <h2 className="mb-1 text-lg font-bold text-gray-800">
                  ¿Qué hojas quieres en el Excel?
                </h2>
                <p className="mb-2 text-sm text-gray-500">
                  Marca una o las dos. Se genera un único archivo con lo que
                  elijas.
                </p>
                <Toggle
                  checked={exportPerFile}
                  onChange={toggleExportPerFile}
                  label="Una hoja por informe"
                  help="Cada archivo en su propia hoja, fácil de seguir."
                />
                <Toggle
                  checked={exportConsolidated}
                  onChange={toggleExportConsolidated}
                  label="Hojas consolidadas"
                  help="Las tablas del mismo tipo, juntas."
                />
                {exportPerFile && exportConsolidated ? (
                  <label className="mt-3 flex cursor-pointer items-start gap-3 border-t border-gray-100 pt-3">
                    <input
                      type="checkbox"
                      className="mt-1 h-5 w-5 accent-blue-700"
                      checked={exportSeparate}
                      onChange={(event) =>
                        setExportSeparate(event.target.checked)
                      }
                    />
                    <span>
                      <span className="block text-base text-gray-800">
                        Generar en archivos separados
                      </span>
                      <span className="block text-sm text-gray-500">
                        Un archivo con una hoja por informe y otro con las hojas
                        consolidadas.
                      </span>
                    </span>
                  </label>
                ) : null}
              </Card>
              <Button
                className="w-full py-3 text-lg"
                onClick={doExportAll}
              >
                Exportar a Excel
              </Button>
              {savedFiles.length > 0 ? (
                <div className="space-y-2 text-green-700">
                  <p>Guardado en:</p>
                  {savedFiles.map((file) => (
                    <div key={file} className="flex items-center gap-2">
                      <button
                        type="button"
                        className="min-w-0 truncate text-left underline hover:text-green-900"
                        title="Mostrar en la carpeta"
                        onClick={() =>
                          void api
                            .revealExported(file)
                            .catch((err: unknown) => setError(String(err)))
                        }
                      >
                        {file}
                      </button>
                      <Button
                        variant="secondary"
                        className="shrink-0"
                        onClick={() =>
                          void api
                            .openExported(file)
                            .catch((err: unknown) => setError(String(err)))
                        }
                      >
                        <ExternalLink className="h-4 w-4" />
                        Abrir Excel
                      </Button>
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
          ) : null}
        </main>
      </div>

      {phase !== "idle" ? (
        <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/40 p-6">
          <div className="fade-in w-full max-w-xl rounded-2xl bg-white p-8 text-center shadow-2xl">
            {phase === "analyzing" ? (
              <>
                <span className="mx-auto mb-6 block h-12 w-12 animate-spin rounded-full border-4 border-gray-200 border-t-blue-700" />
                <h2 className="text-2xl font-bold text-gray-900">
                  Analizando los archivos…
                </h2>
                <p className="mt-2 text-lg text-gray-600">
                  Esto puede tardar unos segundos. No cierres la ventana.
                </p>
                {progress ? (
                  <>
                    <p className="mt-6 text-base text-gray-700">
                      Archivo {progress.current} de {progress.total}
                    </p>
                    <div className="mt-2 h-3 w-full overflow-hidden rounded-full bg-gray-200">
                      <div
                        className="h-full rounded-full bg-blue-700 transition-all"
                        style={{
                          width: `${Math.round((progress.current / progress.total) * 100)}%`,
                        }}
                      />
                    </div>
                    <p className="mt-2 truncate text-sm text-gray-500">
                      {progress.file.split(/[\\/]/).pop()}
                    </p>
                  </>
                ) : null}
                <button
                  type="button"
                  disabled={cancelling}
                  onClick={() => {
                    setCancelling(true);
                    void api.cancelExtract();
                  }}
                  className="mt-6 rounded-lg border border-gray-300 bg-white px-6 py-2 text-base font-semibold text-gray-700 hover:bg-gray-100 disabled:text-gray-400"
                >
                  {cancelling ? "Cancelando…" : "Cancelar"}
                </button>
              </>
            ) : null}

            {phase === "ready" ? (
              <>
                <div className="mx-auto mb-4 flex h-16 w-16 items-center justify-center rounded-full bg-green-100 text-3xl text-green-700">
                  ✓
                </div>
                <h2 className="text-2xl font-bold text-gray-900">¡Listo!</h2>
                <p className="mt-2 text-lg text-gray-700">
                  {summary
                    ? `Se encontraron ${summary.tables} tablas en ${summary.files} ${
                        summary.files === 1 ? "archivo" : "archivos"
                      }.`
                    : "Las tablas se analizaron correctamente."}
                </p>
                <button
                  type="button"
                  onClick={() => {
                    setStep(2);
                    setPhase("idle");
                  }}
                  className="mt-6 rounded-lg bg-blue-700 px-8 py-3 text-lg font-semibold text-white hover:bg-blue-800"
                >
                  Ver resultados
                </button>
              </>
            ) : null}

            {phase === "exporting" ? (
              <>
                <span className="mx-auto mb-6 block h-12 w-12 animate-spin rounded-full border-4 border-gray-200 border-t-blue-700" />
                <h2 className="text-2xl font-bold text-gray-900">Guardando…</h2>
                <p className="mt-2 text-lg text-gray-600">
                  Regenerando el Excel del proyecto.
                </p>
              </>
            ) : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}
