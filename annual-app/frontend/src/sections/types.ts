import type { ProjectCommon } from "../api";
import type { Options } from "./anla-subterranea-api";

export type SectionNotice = { file: string; message: string };

export type SectionProps = {
  common: ProjectCommon;
  onCommonChange: (common: ProjectCommon) => void;
  options: Options | null;
  sectionTitle: string;
  data: Record<string, unknown>;
  onChange: (data: Record<string, unknown>) => void;
  /// Step shown, owned by the app frame so the header stepper drives it.
  step: number;
  onStep: (step: number) => void;
  /// Highest step the section can currently reach, for the header stepper.
  onMaxStep: (max: number) => void;
  /// Folder the export starts in, kept by the open project.
  exportDir?: string;
  /// Problems found while opening the project's reports.
  notices?: SectionNotice[];
};
