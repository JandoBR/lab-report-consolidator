export type SettingsValue = string | number | boolean;
export type SettingsValues = Record<string, SettingsValue>;

export type SettingsField = {
  name: string;
  type: "bool" | "int" | "choice";
  label: string;
  help: string;
  advanced: boolean;
  processing: boolean;
  choices?: string[];
};

export type TableInfo = {
  id: string;
  signature: string;
  source: string;
  page: number;
  title: string;
  header: string[];
  metadata: Record<string, string>;
  is_result: boolean;
  hidden: boolean;
  row_count: number;
};

export type DocumentInfo = {
  id: string;
  name: string;
  table_count: number;
  tables: TableInfo[];
};

export type GroupInfo = {
  id: string;
  signature: string;
  header: string[];
  metadata_keys: string[];
  sources: string[];
  row_count: number;
  is_result: boolean;
  hidden: boolean;
  program?: string;
};

/// Una fuente del proyecto. `note` explica por qué no aporta tablas.
export type SourceInfo = {
  name: string;
  note?: string;
};

export type ExtractResult = {
  job_id: string;
  settings: SettingsValues;
  documents: DocumentInfo[];
  groups: GroupInfo[];
  sources?: SourceInfo[];
  /// Lo desmarcado, tal como quedó guardado en el proyecto.
  hidden_tables?: string[];
  hidden_groups?: string[];
  hidden_rows?: Record<string, number[]>;
};

export type BlockRows = {
  title?: string;
  header_rows?: SettingsValue[][];
  columns: string[];
  data_start: number;
  rows: SettingsValue[][];
  row_count: number;
  highlights?: boolean[][];
  limit_columns?: number[];
  /// Celdas escritas a mano, con la forma de `rows`.
  manual?: boolean[][];
  /// Resultados con «<» o «>» que no permiten saber si cumplen el límite
  /// legal: se señalan y no cuentan en el cálculo del índice.
  below_detection?: boolean[][];
  /// Columnas de muestras que van en otro color (p. ej. los pozos The reference sample).
  tinted_columns?: number[];
  /// Filas con color de acento (p. ej. el valor del índice).
  accent_rows?: number[];
};

export type RowsResult = {
  id: string;
  columns: string[];
  data_start: number;
  rows: SettingsValue[][];
  /// Identificador estable de cada fila para ocultarla; si falta, su índice.
  row_ids?: number[];
  row_count: number;
  title?: string;
  blocks?: BlockRows[];
  /// El cálculo del índice (perfiles `bc_wqi` y `ccme_wqi`).
  wqi?: WqiSummary;
  /// Límites del decreto que aplican a la tabla (pivote con columna de límite,
  /// o índices WQI), para el editor de normas.
  limits?: LimitStatus[];
  /// Valores escritos a mano en este proyecto para esta tabla.
  manual?: Record<string, ManualEntry>;
};

/// Estado de un límite frente a los datos.
export type LimitStatus = {
  /// Norma a la que pertenece (para agrupar el editor con varias activas).
  norm?: string;
  parameter: string;
  min: number | null;
  max: number | null;
  label: string;
  builtin: boolean;
  custom: boolean;
  rows: string[];
  measured: number;
  violations: number;
  below_detection: number;
  suggestion?: string;
  manual: boolean;
};

/// El cálculo del índice WQI (BC o CCME), paso a paso.
export type WqiSummary = {
  samples: string[];
  limits: LimitStatus[];
  failed: number;
  measured: number;
  exceedances: number;
  tests: number;
  f1: number;
  f2: number;
  f3: number;
  index: number;
  rating: string;
};

/// Valores escritos a mano para un parámetro; se guardan en el proyecto.
/// `all` vale para las muestras de `filled` (las que había al escribirlo);
/// `samples` corrige una muestra concreta.
export type ManualEntry = {
  all?: string;
  filled?: string[];
  samples?: Record<string, string>;
};
/// Nombres confirmados o descartados; se guardan en `params` del perfil y
/// valen para todos los proyectos.
export type WqiParams = {
  aliases?: Record<string, string>;
  rejected?: Record<string, string[]>;
};

export type ExportMode = "ambos" | "por_archivo" | "por_tipo";

export type OutputConfig = {
  id: string;
  profile: string;
  enabled: boolean;
  params?: unknown;
};

export type TableConfig = {
  hidden: string[];
  order: string[];
  renames: Record<string, string>;
  outputs: OutputConfig[];
  /// Los informes de este tipo traen los números con punto decimal (0.5).
  decimal_point?: boolean;
  /// Apila todas las salidas habilitadas en una sola hoja (matriz + índices).
  compose?: boolean;
};

export type ProfileInfo = {
  id: string;
  name: string;
  description: string;
  status: "active" | "archived";
  /// Programas en los que este perfil se activa solo (los declara el motor).
  programs?: string[];
};

/// Norma de criterios de calidad por uso del agua (Decreto 1076).
export type NormInfo = {
  id: string;
  name: string;
  description: string;
  source: string;
};

export type ProjectMeta = {
  id: string;
  name: string;
  output: string;
  created: number;
  updated: number;
};

export type ProjectView = {
  project: ProjectMeta;
  result: ExtractResult;
};
