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
  config_signature: string;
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
  config_signature: string;
  header: string[];
  metadata_keys: string[];
  sources: string[];
  row_count: number;
  is_result: boolean;
  hidden: boolean;
  program?: string;
  contracted_title?: string;
  caption?: string;
};

/// A source of the project. `note` explains why it contributes no tables.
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
  /// What is unchecked, as it was saved in the project.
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
  /// Hand-written cells, with the shape of `rows`.
  manual?: boolean[][];
  /// Results with «<» or «>» that do not allow knowing whether they comply
  /// with the legal limit: they are flagged and do not count in the index calculation.
  below_detection?: boolean[][];
  /// Sample columns shown in another colour (e.g. the reference samples).
  tinted_columns?: number[];
  /// Rows with the accent colour (e.g. the index value).
  accent_rows?: number[];
};

export type RowsResult = {
  id: string;
  columns: string[];
  data_start: number;
  rows: SettingsValue[][];
  /// Stable identifier of each row for hiding it; if missing, its index.
  row_ids?: number[];
  row_count: number;
  title?: string;
  blocks?: BlockRows[];
  /// The index calculation (`bc_wqi` and `ccme_wqi` profiles).
  wqi?: WqiSummary;
  /// Decree limits that apply to the table (pivot with a limit column, or
  /// WQI indices), for the standard editor.
  limits?: LimitStatus[];
  /// Hand-written values in this project for this table.
  manual?: Record<string, ManualEntry>;
};

/// State of a limit against the data.
export type LimitStatus = {
  /// Standard it belongs to (to group the editor when several are active).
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

/// The WQI index calculation (BC or CCME), step by step.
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

/// Hand-written values for a parameter; they are saved in the project.
/// `all` applies to the samples in `filled` (the ones present when it was
/// written); `samples` corrects a specific sample.
export type ManualEntry = {
  all?: string;
  filled?: string[];
  samples?: Record<string, string>;
};
/// Names confirmed or discarded; they are saved in the profile's `params`
/// and apply to all projects.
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
  /// The reports of this type carry the numbers with a decimal dot (0.5).
  decimal_point?: boolean;
  /// Stacks all the enabled outputs on a single sheet (matrix + indices).
  compose?: boolean;
};

export type ProfileInfo = {
  id: string;
  name: string;
  description: string;
  status: "active" | "archived";
  /// Programs in which this profile activates itself (declared by the engine).
  programs?: string[];
};

/// Standard of quality criteria by water use (Decreto 1076).
export type NormInfo = {
  id: string;
  name: string;
  description: string;
  source: string;
  /// Kept for old configurations but no longer offered in the list.
  archived: boolean;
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
