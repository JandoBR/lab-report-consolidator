import { invoke } from "@tauri-apps/api/core";

export type PlanCard = {
  code: string;
  name: string;
  measures: { name: string; actions: string[] }[];
};

export type Plan = {
  file: string;
  path: string;
  cards: PlanCard[];
  actions: number;
  export_file: string;
};

export const PLAN_TITLE = "Plan de manejo";

export const getPlan = () => invoke<Plan | null>("plan_manejo_get");
export const setPlan = (path: string) => invoke<Plan>("plan_manejo_set", { path });
export const removePlan = () => invoke<void>("plan_manejo_remove");
