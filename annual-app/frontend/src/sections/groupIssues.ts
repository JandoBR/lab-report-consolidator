import type { Issue } from "./anla-subterranea-api";

export type IssueGroup = {
  severity: "error" | "pending";
  table: string;
  field: string;
  /// Plain Spanish name of the field, or the raw ANLA name when unknown.
  label: string;
  message: string;
  count: number;
  files: string[];
  rows: number | null;
  name?: string;
  unit?: string;
  suggestion?: string;
};

export const FIELD_LABELS: Record<string, string> = {
  EXPEDIENTE: "Expediente",
  OPERADOR: "Operador",
  PROYECTO: "Proyecto",
  NUM_ACT_AD: "Número del acto administrativo",
  FEC_ACT_AD: "Fecha del acto",
  ART_ACT_AD: "Artículo del acto",
  VEREDA: "Vereda",
  MUNICIPIO: "Municipio",
  DEPTO: "Departamento",
  CAR: "Autoridad ambiental",
  NOMBRE: "Nombre del punto",
  ID_PUNTO_M: "ID del punto",
  TIPO_PUNTO: "Periodicidad del punto",
  FC_MON_SUB: "Capa del punto",
  ID_RELACIO: "ID de la capa relacionada",
  COTA: "Cota",
  COOR_ESTE: "Coordenada Este",
  COOR_NORTE: "Coordenada Norte",
  LABORAT: "Laboratorio",
  COD_LAB: "Código del laboratorio",
  T_MUEST: "Tipo de muestreo",
  NIV_ESTAT: "Nivel estático",
  NIV_DINAM: "Nivel dinámico",
  MET_ME_NIV: "Método de medición del nivel",
  ERRO_ANALI: "Error analítico",
  LIM_DETECC: "Límite de detección",
  VALOR_MED: "Valor medido",
  MET_DETERM: "Método de análisis",
  ID_MUESTRA: "Código de muestra",
  FEC_TOM: "Fecha de toma",
  FEC_ANALIS: "Fecha de análisis",
  PARAMETRO: "Parámetro",
};

const FILE_PREFIX = /^[^:]+\.pdf: /;

const EMPTY_REQUIRED = /^campo obligatorio vacío en (\d+) fila\(s\)$/;

const NONE = "";

function normalise(text: string): string {
  return text.replace(/«[^»]*»|\d+/g, (match) => {
    if (!match.startsWith("«")) return "#";
    const inner = match.slice(1, -1);
    return /^\d[\d\s.,:/;-]*$/.test(inner) ? "«#»" : match;
  });
}

function stripped(message: string): { text: string; file: string } {
  const found = FILE_PREFIX.exec(message);
  if (!found) return { text: message.trim(), file: NONE };
  const file = found[0].slice(0, -2).trim();
  return { text: message.slice(found[0].length).trim(), file };
}

export function groupIssues(issues: Issue[], tables: string[]): IssueGroup[] {
  const groups = new Map<string, IssueGroup>();
  for (const issue of issues) {
    if (issue.severity !== "error" && issue.severity !== "pending") continue;
    const { text, file } = stripped(issue.message);
    const key = [
      issue.severity,
      issue.table,
      issue.field,
      issue.name ?? "",
      normalise(text),
    ].join("\u0000");
    const rows = EMPTY_REQUIRED.exec(text);
    let group = groups.get(key);
    if (!group) {
      group = {
        severity: issue.severity,
        table: issue.table,
        field: issue.field,
        label: FIELD_LABELS[issue.field] ?? issue.field,
        message: text,
        count: 0,
        files: [],
        rows: rows ? Number(rows[1]) : null,
        name: issue.name,
        unit: issue.unit,
        suggestion: issue.suggestion,
      };
      groups.set(key, group);
    }
    group.count += 1;
    if (file !== NONE && !group.files.includes(file)) group.files.push(file);
  }
  const order = new Map(tables.map((name, position) => [name, position]));
  const rank = (table: string) => order.get(table) ?? tables.length;
  return [...groups.values()].sort((a, b) => {
    if (a.severity !== b.severity) return a.severity === "error" ? -1 : 1;
    const byTable = rank(a.table) - rank(b.table);
    if (byTable !== 0) return byTable;
    const byLabel = a.label.localeCompare(b.label, "es");
    if (byLabel !== 0) return byLabel;
    return a.message.localeCompare(b.message, "es");
  });
}

export function isAliasGroup(group: IssueGroup): boolean {
  return group.field === "PARAMETRO" && group.name !== undefined;
}

function paramWithUnit(group: IssueGroup): string {
  const name = `"${group.name ?? ""}"`;
  const unit = group.unit?.trim();
  return unit ? `${name} (${unit})` : name;
}

export function groupText(group: IssueGroup): string {
  if (isAliasGroup(group)) {
    if (group.suggestion) {
      return `En los informes aparece ${paramWithUnit(group)}. ¿Es "${group.suggestion}"?`;
    }
    return `${paramWithUnit(group)} no tiene código: se entregará como "Otro".`;
  }
  if (group.rows === null) return group.message;
  return `falta en ${group.rows} ${group.rows === 1 ? "fila" : "filas"}`;
}
