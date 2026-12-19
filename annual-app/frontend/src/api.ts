import { invoke } from "@tauri-apps/api/core";

export type DomainValue = { code: string; description: string };

export type OtherAct = {
  num_act_ad: string;
  fec_act_ad: string;
  art_act_ad: string;
};

export type ProjectCommon = {
  expediente: string;
  operador: string;
  proyecto: string;
  num_act_ad: string;
  fec_act_ad: string;
  art_act_ad: string;
  otros_actos: OtherAct[];
  depto: string;
  municipio: string;
  vereda: string;
  car: string;
};

export type ProjectFile = {
  common: ProjectCommon;
  sections: Record<string, Record<string, unknown>>;
};

export type ProjectMeta = {
  id: string;
  name: string;
  output: string;
  created: number;
  updated: number;
};

export type FileError = { file: string; message: string };

export type OpenProjectResult = {
  project: ProjectMeta;
  file: ProjectFile;
  errors: FileError[];
  file_error?: string | null;
};

export const emptyCommon: ProjectCommon = {
  expediente: "",
  operador: "",
  proyecto: "",
  num_act_ad: "",
  fec_act_ad: "",
  art_act_ad: "",
  otros_actos: [],
  depto: "",
  municipio: "",
  vereda: "",
  car: "",
};

export const listProjects = () => invoke<ProjectMeta[]>("list_projects");
export const createProject = (name: string, output: string) =>
  invoke<ProjectMeta>("create_project", { name, output });
export const deleteProject = (id: string) => invoke<void>("delete_project", { id });
export const openProject = (id: string) =>
  invoke<OpenProjectResult>("open_project", { id });
export const closeProject = () => invoke<void>("close_project");
export const defaultOutputFor = (name: string) =>
  invoke<string>("default_output_for", { name });
export const setProjectOutput = (output: string) =>
  invoke<ProjectMeta>("set_project_output", { output });

export const loadProject = () => invoke<ProjectFile>("load_project");
export const saveProject = (file: ProjectFile) => invoke<void>("save_project", { file });
export const defaultExportDir = () => invoke<string>("default_export_dir");
export const openPath = (path: string) => invoke<void>("open_path", { path });
export const revealPath = (path: string) => invoke<void>("reveal_path", { path });

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
