import { invoke } from "@tauri-apps/api/core";
import type { ExportMode, SettingsValues, TableConfig } from "./types";

// Los ajustes compartidos por todos los proyectos (opciones, tamaño y la
// configuración por tipo de tabla) se guardan en un archivo de la app, no en
// el almacenamiento del navegador: así no se pierden si este se limpia.
// Los datos de cada proyecto (informes, valores a mano, lo desmarcado) no van
// aquí: viven en la carpeta del proyecto.

const OLD_SETTINGS_KEY = "consucaribe.settings.v1";
const OLD_TABLES_KEY = "consucaribe.tables.v2";
const OLD_SCALE_KEY = "consucaribe.uiScale.v2";

export type SavedSettings = {
  values?: SettingsValues;
  exportMode?: ExportMode;
  exportSeparate?: boolean;
};

type Stored = {
  settings?: SavedSettings;
  tables?: Record<string, Partial<TableConfig>>;
  scale?: number;
};

let stored: Stored = {};
let pending: number | undefined;

function schedule(): void {
  if (pending !== undefined) window.clearTimeout(pending);
  pending = window.setTimeout(() => {
    pending = undefined;
    void invoke("save_app_settings", { settings: stored }).catch(() => {
      // No poder guardar un ajuste no debe romper la app.
    });
  }, 300);
}

function readOld<T>(key: string): T | undefined {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : undefined;
  } catch {
    return undefined;
  }
}

/// Lee los ajustes guardados. Hay que esperarlo antes de montar la interfaz.
/// La primera vez trae lo que hubiera en el almacenamiento del navegador.
export async function loadStored(): Promise<void> {
  try {
    const saved = await invoke<Stored | null>("load_app_settings");
    if (saved) {
      stored = saved;
      return;
    }
  } catch {
    return;
  }
  stored = {
    settings: readOld<SavedSettings>(OLD_SETTINGS_KEY),
    tables: readOld<Record<string, Partial<TableConfig>>>(OLD_TABLES_KEY),
    scale: readOld<number>(OLD_SCALE_KEY),
  };
  schedule();
}

export function loadSettings(): SavedSettings {
  return stored.settings ?? {};
}

export function saveSettings(
  values: SettingsValues,
  exportMode: ExportMode,
  exportSeparate: boolean,
): void {
  stored.settings = { values, exportMode, exportSeparate };
  schedule();
}

/// Normaliza una config guardada (incluidas las viejas, con menos campos).
function normalize(config: Partial<TableConfig> & { profile?: string; params?: unknown }): TableConfig {
  // Migración: si tiene profile/params pero no outputs, convertir a outputs.
  if (!config.outputs && config.profile) {
    return {
      hidden: config.hidden ?? [],
      order: config.order ?? [],
      renames: config.renames ?? {},
      outputs: [{
        id: config.profile,
        profile: config.profile,
        enabled: true,
        params: config.params ?? null,
      }],
      decimal_point: config.decimal_point ?? false,
      compose: config.compose ?? false,
    };
  }
  return {
    hidden: config.hidden ?? [],
    order: config.order ?? [],
    renames: config.renames ?? {},
    outputs: (config.outputs ?? [{ id: "default", profile: "default", enabled: true }])
      .map((output) => ({ ...output, enabled: output.enabled ?? true })),
    decimal_point: config.decimal_point ?? false,
    compose: config.compose ?? false,
  };
}

/// La configuración se guarda por firma de cabecera, así que se reaplica sola
/// a informes futuros del mismo tipo.
export function loadTableConfigs(): Record<string, TableConfig> {
  const configs: Record<string, TableConfig> = {};
  for (const [key, value] of Object.entries(stored.tables ?? {})) {
    configs[key] = normalize(value);
  }
  return configs;
}

export function saveTableConfigs(configs: Record<string, TableConfig>): void {
  stored.tables = configs;
  schedule();
}

export function loadSavedScale(): number | undefined {
  return stored.scale;
}

export function saveScaleValue(scale: number): void {
  if (stored.scale === scale) return;
  stored.scale = scale;
  schedule();
}
