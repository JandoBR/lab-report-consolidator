import type { ProjectCommon } from "../api";

export type SectionNotice = { file: string; message: string };

export type SectionProps = {
  common: ProjectCommon;
  onCommonChange: (common: ProjectCommon) => void;
  data: Record<string, unknown>;
  onChange: (data: Record<string, unknown>) => void;
  /// Step shown, owned by the app frame so the header stepper drives it.
  step: number;
  onStep: (step: number) => void;
  /// Highest step the section can currently reach, for the header stepper.
  onMaxStep: (max: number) => void;
  /// Returns to the project home.
  onHome?: () => void;
  /// Folder the export starts in, kept by the open project.
  exportDir?: string;
  /// Problems found while opening the project's reports.
  notices?: SectionNotice[];
};
