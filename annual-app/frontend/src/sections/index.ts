import type { ComponentType } from "react";
import AnlaSubterranea from "./AnlaSubterranea";
import { ANLA_SUBTERRANEA_ID } from "./anla-subterranea-api";
import type { SectionProps } from "./types";

export type Section = {
  id: string;
  title: string;
  component: ComponentType<SectionProps>;
};

export const SECTIONS: Section[] = [
  {
    id: ANLA_SUBTERRANEA_ID,
    title: "ANLA · Aguas subterráneas",
    component: AnlaSubterranea,
  },
];

export const sectionShortTitle = (title: string) => title.replace(/^ANLA · /, "");
