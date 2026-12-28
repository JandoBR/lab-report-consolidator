import type { ProjectCommon, ProjectMeta } from "../api";
import type { Options } from "./anla-subterranea-api";

export type Notice = { file: string; message: string };

export type InformeProps = {
  common: ProjectCommon;
  onCommonChange: (common: ProjectCommon) => void;
  options: Options | null;
  data: Record<string, unknown>;
  onChange: (data: Record<string, unknown>) => void;
  /// Step shown, owned by the app frame so the header stepper drives it.
  step: number;
  onStep: (step: number) => void;
  /// Highest step the report can currently reach, for the header stepper.
  onMaxStep: (max: number) => void;
  /// Folder the export starts in, kept by the open project.
  exportDir?: string;
  /// Tells the app frame the folder kept by the project changed.
  onOutputSaved: (project: ProjectMeta) => void;
  /// Problems found while opening the project's reports.
  notices?: Notice[];
};
