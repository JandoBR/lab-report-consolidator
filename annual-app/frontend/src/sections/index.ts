import type { ComponentType } from "react";
import AnlaSubterranea from "./AnlaSubterranea";
import { ANLA_SUBTERRANEA_ID, listReports } from "./anla-subterranea-api";
import type { SectionProps } from "./types";

export type Section = {
  id: string;
  title: string;
  component: ComponentType<SectionProps>;
  status?: () => Promise<string>;
};

export const SECTIONS: Section[] = [
  {
    id: ANLA_SUBTERRANEA_ID,
    title: "ANLA · Aguas subterráneas",
    component: AnlaSubterranea,
    status: async () => {
      const reports = await listReports();
      return reports.length === 0
        ? "Sin informes"
        : reports.length === 1
          ? "1 informe"
          : `${reports.length} informes`;
    },
  },
];
