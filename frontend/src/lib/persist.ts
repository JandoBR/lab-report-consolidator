import { invoke } from "@tauri-apps/api/core";
import type { ExportMode, SettingsValues, TableConfig } from "./types";

// The settings shared by all projects (options, size and the per-table-type
// configuration) are saved in an app file, not in browser storage: that way
// they are not lost if it is cleared. Each project's data (reports,
// hand-written values, what is unchecked) does not go here: it lives in the
// project folder.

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
      // Failing to save a setting must not break the app.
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

/// Reads the saved settings. It must be awaited before mounting the interface.
/// The first time it brings whatever was in browser storage.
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
  // The program rules and labels come from `rules.json`; saving them would
  // freeze the ones of the first run and ignore later changes to the file.
  const saved = { ...values };
  delete saved.group_rules;
  delete saved.program_labels;
  delete saved.merge_same_headers;
  stored.settings = { values: saved, exportMode, exportSeparate };
  schedule();
}

/// Normalizes a saved config (including old ones, with fewer fields).
function normalize(config: Partial<TableConfig> & { profile?: string; params?: unknown }): TableConfig {
  // Migration: if it has profile/params but no outputs, convert to outputs.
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

/// The configuration is saved by header signature, so it re-applies by itself
/// to future reports of the same type.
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
