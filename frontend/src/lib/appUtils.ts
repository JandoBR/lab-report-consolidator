import type { ExportMode, OutputConfig, ProfileInfo, TableConfig } from "./types";

/// Los `params` de un perfil son JSON libre; los tratamos como objeto plano.
export function asObject(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

const PROGRAM_LABELS: Record<string, string> = {
  agua_subterranea: "Agua subterránea",
  agua_superficial: "Agua superficial",
  agua_colector: "Agua de escorrentía",
  agua_escorrentia: "Arroyo The stream",
  agua_lixiviado: "Lixiviado (osmosis inversa)",
  biogas: "Biogás",
};

export function programLabel(program: string): string {
  if (!program) return "Sin clasificar";
  return PROGRAM_LABELS[program] ?? program.replace(/_/g, " ");
}

export function enabledOutputs(config?: TableConfig): OutputConfig[] {
  return (config?.outputs ?? []).filter((output) => output.enabled);
}

/// Perfiles que el motor declara para un programa: se activan solos al ver un
/// grupo nuevo (p. ej. biogás → perfil de biogás). Si no hay ninguno, el grupo
/// queda con el perfil por defecto.
export function profilesForProgram(
  program: string,
  profiles: ProfileInfo[],
): ProfileInfo[] {
  if (!program) return [];
  return profiles.filter(
    (profile) =>
      profile.status === "active" && (profile.programs ?? []).includes(program),
  );
}

export function preferredOutputId(
  config: TableConfig | undefined,
  preferred?: string,
): string {
  const outputs = enabledOutputs(config);
  return (
    outputs.find((output) => output.id === preferred)?.id ??
    outputs[0]?.id ??
    "default"
  );
}

export function modeFromFlags(perFile: boolean, consolidated: boolean): ExportMode {
  if (perFile && consolidated) return "ambos";
  if (perFile) return "por_archivo";
  return "por_tipo";
}

/// Inserta un sufijo antes de la extensión: `x/Consolidado.xlsx` →
/// `x/Consolidado_por_informe.xlsx`.
export function withSuffix(path: string, suffix: string): string {
  const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  const dot = path.lastIndexOf(".");
  if (dot > slash) {
    return `${path.slice(0, dot)}${suffix}${path.slice(dot)}`;
  }
  return `${path}${suffix}`;
}
