import { invoke } from "@tauri-apps/api/core";
import { errorMessage, type DomainValue, type ProjectCommon } from "../api";

export type Options = {
  depto: DomainValue[];
  car: DomainValue[];
  municipio: DomainValue[];
  tipo_punto: DomainValue[];
  fc_mon_sub: DomainValue[];
  t_muest: DomainValue[];
};

export type PointInfo = {
  id_punto_m: string;
  nombre: string;
  municipio: string;
  vereda: string;
  acto: string;
  num_act_ad?: string;
  fec_act_ad?: string;
  art_act_ad?: string;
  id_relacio: string;
  cota: string;
  coor_este: string;
  coor_norte: string;
};

export type AnlaSectionData = {
  laborat: string;
  cod_lab: string;
  t_muest: string;
  tipo_punto: string;
  fc_mon_sub: string;
  points: Record<string, PointInfo>;
  param_aliases: Record<string, string>;
};

export type AnlaProjectInfo = ProjectCommon & AnlaSectionData;

export type ReportView = {
  id: number;
  path: string;
  file: string;
  client_ref: string;
  sample_id: string;
  sample_date: string;
  parameters: number;
};

export type FileError = { file: string; message: string };

export type AddResult = { reports: ReportView[]; errors: FileError[] };

export type TableView = {
  name: string;
  columns: string[];
  /// Dictionary description of each column, first sentence only.
  descriptions: string[];
  required: boolean[];
  rows: string[][];
};

export type Issue = {
  table: string;
  row: number | null;
  field: string;
  severity: "error" | "pending" | "info";
  message: string;
  name?: string;
  unit?: string;
  suggestion?: string;
};

export type HistoryView = {
  file: string;
  wells: number;
  samples: number;
  /// What the workbook leaves out.
  warnings: string[];
};

export type BuildResult = {
  tables: TableView[];
  issues: Issue[];
  point_rows?: string[];
  points: string[];
  history: HistoryView;
  errors: number;
};

/// Files written and topics that could not be.
export type Exported = {
  files: string[];
  failures: { topic: string; message: string }[];
};

export type PointField =
  | "id_punto_m"
  | "vereda"
  | "acto"
  | "id_relacio"
  | "cota"
  | "coor_este"
  | "coor_norte";

export const emptyPoint: PointInfo = {
  id_punto_m: "",
  nombre: "",
  municipio: "",
  vereda: "",
  acto: "",
  id_relacio: "",
  cota: "",
  coor_este: "",
  coor_norte: "",
};

export const emptyAnlaSection: AnlaSectionData = {
  laborat: "",
  cod_lab: "",
  t_muest: "",
  tipo_punto: "",
  fc_mon_sub: "",
  points: {},
  param_aliases: {},
};

export const ANLA_SUBTERRANEA_ID = "anla-subterranea";
export const ANLA_SUBTERRANEA_TITLE = "Aguas subterráneas";

/// Plain names of the ANLA tables.
export const TABLE_LABELS: Record<string, string> = {
  PuntoMuestreoAguaSubter: "Puntos de muestreo",
  MuestreoFisicoquimSubterTB: "Muestras",
  ParamFisicoquimSubterTB: "Resultados por parámetro",
};

export const addReports = (paths: string[]) =>
  invoke<AddResult>("anla_subterranea_add_reports", { paths });
export const listReports = () => invoke<ReportView[]>("anla_subterranea_reports");
export const removeReport = (id: number) =>
  invoke<ReportView[]>("anla_subterranea_remove_report", { id });
export const clearReports = () => invoke<void>("anla_subterranea_clear_reports");
export const buildTables = (info: AnlaProjectInfo) =>
  invoke<BuildResult>("anla_subterranea_build", { info });
export const exportReport = (info: AnlaProjectInfo, dir: string, withPlan: boolean, overwrite = false) =>
  invoke<Exported>("export_report", { info, dir, withPlan, overwrite });
export const getOptions = () => invoke<Options>("anla_subterranea_options");
export const startupFolder = () => invoke<string[]>("startup_folder");

/// Files the backend refused to overwrite, or `null` for any other failure.
export function exportConflict(error: unknown): string[] | null {
  if (typeof error === "object" && error !== null && "code" in error) {
    const { code, files } = error as { code?: string; files?: unknown };
    if (code === "exists" && Array.isArray(files)) return files.map(String);
  }
  return null;
}

export function exportError(error: unknown): string {
  if (typeof error === "object" && error !== null && "code" in error) {
    const { code, message } = error as { code?: string; message?: unknown };
    if (code === "message" && typeof message === "string") return message;
  }
  return errorMessage(error);
}
