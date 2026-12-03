import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  ManualEntry,
  ExportMode,
  ExtractResult,
  NormInfo,
  ProfileInfo,
  ProjectMeta,
  ProjectView,
  RowsResult,
  SettingsField,
  SettingsValues,
  TableConfig,
} from "./types";

export async function getSettingsDefaults(): Promise<{
  values: SettingsValues;
  fields: SettingsField[];
  labels: Record<string, string>;
  expected_programs: string[];
}> {
  return invoke("settings_defaults");
}

export async function getProfiles(): Promise<ProfileInfo[]> {
  return invoke("profiles");
}

export async function getNorms(): Promise<NormInfo[]> {
  return invoke("norms");
}

export type ExtractProgress = { current: number; total: number; file: string };

export async function cancelExtract(): Promise<void> {
  await invoke("cancel_extract");
}

export async function applySettings(
  jobId: string,
  settings: SettingsValues,
  configs: Record<string, TableConfig>,
): Promise<ExtractResult> {
  return invoke("apply_settings", { jobId, settings, configs });
}

export async function setVisibility(
  jobId: string,
  hiddenTables: string[],
  hiddenGroups: string[],
  configs: Record<string, TableConfig>,
  hiddenRows: Record<string, number[]>,
): Promise<ExtractResult> {
  return invoke("set_visibility", {
    jobId,
    hiddenTables,
    hiddenGroups,
    configs,
    hiddenRows,
  });
}

export async function getGroupRows(
  jobId: string,
  groupId: string,
  outputId?: string,
): Promise<RowsResult> {
  return invoke("get_group", { jobId, groupId, outputId });
}

export async function getTableRows(
  jobId: string,
  tableId: string,
): Promise<RowsResult> {
  return invoke("get_table", { jobId, tableId });
}

export async function openSource(jobId: string, name: string): Promise<void> {
  await invoke("open_source", { jobId, name });
}

export async function openExported(path: string): Promise<void> {
  await invoke("open_exported", { path });
}

export async function revealExported(path: string): Promise<void> {
  await invoke("reveal_exported", { path });
}

export async function pickPdfFiles(): Promise<string[]> {
  const result = await open({
    multiple: true,
    filters: [{ name: "Informes", extensions: ["pdf", "xlsx", "docx"] }],
  });
  if (!result) return [];
  return Array.isArray(result) ? result : [result];
}

export async function expandPaths(paths: string[]): Promise<string[]> {
  return invoke<string[]>("expand_paths", { paths });
}

export async function onFileDrop(handlers: {
  onDrop: (paths: string[]) => void;
  onDrag?: (active: boolean) => void;
}): Promise<() => void> {
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
    const { type } = event.payload;
    if (type === "enter" || type === "over") {
      handlers.onDrag?.(true);
    } else if (type === "leave") {
      handlers.onDrag?.(false);
    } else if (type === "drop") {
      handlers.onDrag?.(false);
      handlers.onDrop(event.payload.paths);
    }
  });
  return unlisten;
}

export async function exportAll(
  jobId: string,
  mode: ExportMode,
  path: string,
): Promise<string> {
  await invoke("export_all", { jobId, mode, path });
  return path;
}

// ---------------------------------------------------------------------------
// Accumulative projects
// ---------------------------------------------------------------------------

export async function listProjects(): Promise<ProjectMeta[]> {
  return invoke("list_projects");
}

export async function createProject(
  name: string,
  output: string,
): Promise<ProjectMeta> {
  return invoke("create_project", { name, output });
}

export async function setManual(
  jobId: string,
  signature: string,
  manual: Record<string, ManualEntry>,
): Promise<void> {
  await invoke("set_manual", { jobId, signature, manual });
}

export async function deleteProject(id: string): Promise<void> {
  await invoke("delete_project", { id });
}

export async function openProject(
  id: string,
  settings: SettingsValues,
  configs: Record<string, TableConfig>,
): Promise<ProjectView> {
  return invoke("open_project", { id, settings, configs });
}

export async function addSources(
  id: string,
  paths: string[],
  settings: SettingsValues,
  configs: Record<string, TableConfig>,
  onProgress?: (progress: ExtractProgress) => void,
): Promise<ProjectView> {
  let unlisten: (() => void) | undefined;
  if (onProgress) {
    const { listen } = await import("@tauri-apps/api/event");
    unlisten = await listen<ExtractProgress>("extract-progress", (event) => {
      onProgress(event.payload);
    });
  }
  try {
    return await invoke("add_sources", { id, paths, settings, configs });
  } finally {
    unlisten?.();
  }
}

export async function removeSource(
  id: string,
  name: string,
  settings: SettingsValues,
  configs: Record<string, TableConfig>,
): Promise<ProjectView> {
  return invoke("remove_source", { id, name, settings, configs });
}

export async function removeSources(
  id: string,
  names: string[],
  settings: SettingsValues,
  configs: Record<string, TableConfig>,
): Promise<ProjectView> {
  return invoke("remove_sources", { id, names, settings, configs });
}

export async function pickOutputPath(): Promise<string | null> {
  const stamp = new Date().toISOString().slice(0, 10);
  const path = await save({
    defaultPath: `Consolidado_${stamp}.xlsx`,
    filters: [{ name: "Excel", extensions: ["xlsx"] }],
  });
  return path ?? null;
}

