import type {
  LimitStatus,
  NormInfo,
  OutputConfig,
  ProfileInfo,
  TableConfig,
  WqiSummary,
} from "../lib/types";
import { asObject } from "../lib/appUtils";
import { NormLimits } from "./NormLimits";
import { OutputChoices } from "./OutputChoices";
import { PanelSection } from "./PanelSection";

/// Sliding panel with the options of the Review step: sheets, view,
/// standards and format of the selected table or table type. The sections
/// collapse, but their header is always visible, so the panel does not jump
/// as it grows.
export function ReviewOptions({
  selection,
  onClose,
  wqi,
  limitWarnings,
  staleFills,
  profiles,
  outputs,
  toggleOutput,
  configuredOutputs,
  tableConfigs,
  toggleCompose,
  selectedProfile,
  limitNorms,
  toggleLimitNorm,
  limitsProfile,
  limits,
  norms,
  activeNorm,
  normOverrides,
  setNorm,
  editNormLimit,
  matrixMode,
  matrixSortOptions,
  sortPrimary,
  sortSecondary,
  setMatrixSort,
  hasSort,
  matrixHasManualOrder,
  resetMatrixOrder,
  matrixEditable,
  orderedColumns,
  toggleColumn,
  toggleDecimalPoint,
  setParams,
}: {
  selection: { kind: "group" | "table"; id: string; label: string; signature: string };
  onClose: () => void;
  wqi?: WqiSummary;
  limitWarnings: number;
  staleFills: number;
  profiles: ProfileInfo[];
  outputs: OutputConfig[];
  toggleOutput: (signature: string, profile: string, enabled: boolean) => void;
  configuredOutputs: OutputConfig[];
  tableConfigs: Record<string, TableConfig>;
  toggleCompose: (signature: string) => void;
  selectedProfile: string;
  limitNorms: string[];
  toggleLimitNorm: (signature: string, norm: string) => void;
  limitsProfile: boolean;
  limits: LimitStatus[];
  norms: NormInfo[];
  activeNorm: string;
  normOverrides: Map<string, Set<string>>;
  setNorm: (signature: string, norm: string) => void;
  editNormLimit: (
    signature: string,
    norm: string,
    parameter: string,
    min: number | null,
    max: number | null,
  ) => void;
  matrixMode: boolean;
  matrixSortOptions: string[];
  sortPrimary: string;
  sortSecondary: string;
  setMatrixSort: (signature: string, index: number, value: string) => void;
  hasSort: boolean;
  matrixHasManualOrder: boolean;
  resetMatrixOrder: (signature: string) => void;
  matrixEditable: boolean;
  orderedColumns: (signature: string) => { key: string; name: string }[];
  toggleColumn: (signature: string, key: string) => void;
  toggleDecimalPoint: (signature: string) => void;
  setParams: (signature: string, patch: Record<string, unknown>) => void;
}) {
  const profileName =
    profiles.find((item) => item.id === selectedProfile)?.name ?? selectedProfile;
  const currentNormName =
    norms.find((item) => item.id === activeNorm)?.name ?? activeNorm;
  // The leachate profile checks several standards too (the strictest one wins).
  const multiNorm =
    selectedProfile === "pivote" || selectedProfile === "lixiviado";
  // Active standards: the «Límite» columns of the pivot and the standards the
  // leachate profile checks or, in the indices, the single standard chosen.
  const activeNorms = multiNorm ? limitNorms : [activeNorm];
  // Archived standards are only shown when the configuration already uses them.
  const visibleNorms = norms.filter(
    (item) => !item.archived || activeNorms.includes(item.id),
  );
  const normSummary = multiNorm
    ? limitNorms.length === 0
      ? selectedProfile === "pivote"
        ? "sin columnas de límite"
        : "sin normas marcadas"
      : selectedProfile === "pivote"
        ? `${limitNorms.length} columna${limitNorms.length === 1 ? "" : "s"} de límite`
        : `${limitNorms.length} norma${limitNorms.length === 1 ? "" : "s"}`
    : currentNormName;
  const lixiviadoParams = asObject(
    (tableConfigs[selection.signature]?.outputs ?? []).find(
      (output) => output.profile === "lixiviado",
    )?.params,
  );
  const lixiviadoFlag = (key: string, fallback: boolean): boolean =>
    typeof lixiviadoParams[key] === "boolean"
      ? (lixiviadoParams[key] as boolean)
      : fallback;

  const formatSummary = (tableConfigs[selection.signature]?.decimal_point ?? false)
    ? "punto decimal (0.5)"
    : "coma decimal (0,5)";

  return (
    <>
      <div className="fixed inset-0 z-40" onClick={() => onClose()} />
      <aside className="fixed right-0 top-0 z-50 flex h-full w-[24rem] max-w-full flex-col border-l border-gray-200 bg-white shadow-xl">
        <div className="flex items-center gap-2 border-b border-gray-100 px-4 py-3">
          <div className="min-w-0 flex-1">
            <span className="block text-xs font-semibold uppercase tracking-wide text-gray-400">
              Opciones
            </span>
            <strong className="block truncate text-sm text-gray-800">
              {selection.label}
            </strong>
          </div>
          <button
            type="button"
            onClick={() => onClose()}
            className="rounded p-1 text-lg leading-none text-gray-500 hover:bg-gray-100"
            title="Cerrar"
          >
            ✕
          </button>
        </div>

        <div className="flex-1 overflow-y-auto">
          {wqi && (limitWarnings > 0 || staleFills > 0) ? (
            <div className="flex flex-col gap-1 border-b border-gray-100 bg-amber-50 px-4 py-3">
              {limitWarnings > 0 ? (
                <span className="text-sm text-amber-900">
                  {limitWarnings === 1
                    ? "1 límite sin dato (al final de la primera tabla)"
                    : `${limitWarnings} límites sin dato (al final de la primera tabla)`}
                </span>
              ) : null}
              {staleFills > 0 ? (
                <span className="text-sm text-amber-900">
                  {staleFills === 1
                    ? "1 fila llenada a mano tiene muestras nuevas sin dato"
                    : `${staleFills} filas llenadas a mano tienen muestras nuevas sin dato`}
                </span>
              ) : null}
            </div>
          ) : null}

          {selection.kind === "group" && profiles.length > 0 ? (
            <PanelSection
              key="hojas"
              title="Hojas"
              summary={`${configuredOutputs.length} de ${profiles.length}`}
            >
              <OutputChoices
                profiles={profiles}
                outputs={outputs}
                onToggle={(profile, enabled) =>
                  void toggleOutput(
                    selection.signature,
                    profile,
                    enabled,
                  )
                }
              />
              {configuredOutputs.length > 1 ? (
                <label
                  className="flex cursor-pointer items-center gap-2 text-sm text-gray-700"
                  title="Junta todas las hojas de este tipo de tabla (matriz e índices) en una sola, apiladas"
                >
                  <input
                    type="checkbox"
                    className="h-4 w-4 accent-blue-700"
                    checked={
                      tableConfigs[selection.signature]?.compose ?? false
                    }
                    onChange={() =>
                      void toggleCompose(selection.signature)
                    }
                  />
                  Una sola hoja (matriz + índices)
                </label>
              ) : null}
            </PanelSection>
          ) : null}

          <PanelSection key="vista" title="Vista" summary={profileName}>
            {matrixMode ? (
              <>
                {matrixSortOptions.length > 0 ? (
                  <>
                    <label className="flex flex-col gap-1 text-sm text-gray-700">
                      <span className="text-xs font-semibold uppercase tracking-wide text-gray-400">
                        Ordenar por
                      </span>
                      <select
                        value={sortPrimary}
                        onChange={(event) =>
                          setMatrixSort(
                            selection.signature,
                            0,
                            event.target.value,
                          )
                        }
                        className="rounded-lg border border-gray-300 bg-white px-2 py-1 text-sm"
                      >
                        <option value="">
                          Orden de los archivos
                        </option>
                        {matrixSortOptions.map((label) => (
                          <option
                            key={label}
                            value={label}
                            disabled={label === sortSecondary}
                          >
                            {label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-gray-700">
                      <span className="text-xs font-semibold uppercase tracking-wide text-gray-400">
                        y luego
                      </span>
                      <select
                        value={sortSecondary}
                        onChange={(event) =>
                          setMatrixSort(
                            selection.signature,
                            1,
                            event.target.value,
                          )
                        }
                        className="rounded-lg border border-gray-300 bg-white px-2 py-1 text-sm"
                      >
                        <option value="">—</option>
                        {matrixSortOptions.map((label) => (
                          <option
                            key={label}
                            value={label}
                            disabled={label === sortPrimary}
                          >
                            {label}
                          </option>
                        ))}
                      </select>
                    </label>
                  </>
                ) : null}
                <div className="flex items-center gap-2">
                  {hasSort || matrixHasManualOrder ? (
                    <button
                      type="button"
                      onClick={() =>
                        resetMatrixOrder(selection.signature)
                      }
                      className="text-sm text-blue-700 hover:underline"
                    >
                      Restablecer orden
                    </button>
                  ) : null}
                  {matrixHasManualOrder ? (
                    <span className="rounded bg-blue-100 px-2 py-0.5 text-xs font-semibold text-blue-800">
                      orden manual activo
                    </span>
                  ) : null}
                </div>
                <p className="text-xs text-gray-400">
                  arrastra las cabeceras para reordenar
                  {matrixEditable
                    ? " · doble clic en un valor para corregirlo"
                    : ""}
                </p>
              </>
            ) : (
              <>
                {orderedColumns(selection.signature).map((entry) => {
                  const hidden = (
                    tableConfigs[selection.signature]?.hidden ?? []
                  ).includes(entry.key);
                  return (
                    <label
                      key={entry.key}
                      className="flex cursor-pointer items-center gap-2 text-sm text-gray-700"
                    >
                      <input
                        type="checkbox"
                        className="h-4 w-4 accent-blue-700"
                        checked={!hidden}
                        onChange={() =>
                          toggleColumn(selection.signature, entry.key)
                        }
                      />
                      {entry.name.trim() === "" ? "Columna" : entry.name}
                    </label>
                  );
                })}
                <p className="text-xs text-gray-400">
                  arrastra o doble-clic en la cabecera para reordenar o
                  renombrar
                </p>
              </>
            )}
          </PanelSection>

          {selectedProfile === "lixiviado" ? (
            <PanelSection key="lixiviado" title="Lixiviado" summary="tablas del informe">
              {[
                ["reuse", "Reúso para riego agrícola"],
                ["discharge", "Vertimiento al cuerpo de agua"],
                ["analysis", "Parámetros de análisis y reporte"],
              ].map(([key, label]) => {
                const fallback = key !== "discharge";
                const value = lixiviadoFlag(key, fallback);
                return (
                  <label
                    key={key}
                    className="flex cursor-pointer items-center gap-2 text-sm text-gray-700"
                  >
                    <input
                      type="checkbox"
                      className="h-4 w-4 accent-blue-700"
                      checked={value}
                      disabled={key === "analysis" && !lixiviadoFlag("discharge", false)}
                      onChange={() =>
                        setParams(selection.signature, { [key]: !value })
                      }
                    />
                    {label}
                  </label>
                );
              })}
              <p className="text-xs text-gray-400">
                el vertimiento y la lista de análisis están apagados: la 631 no
                aplica a este caso
              </p>
            </PanelSection>
          ) : null}

          {limitsProfile && visibleNorms.length > 0 ? (
            <PanelSection key="normas" title="Normas" summary={normSummary}>
              <div className="space-y-1">
                <span className="text-xs font-semibold uppercase tracking-wide text-gray-400">
                  {selectedProfile === "pivote" ? "Columnas «Límite»" : "Norma"}
                </span>
                {visibleNorms.map((item) => (
                  <label
                    key={item.id}
                    className="flex cursor-pointer items-center gap-2 text-sm text-gray-700"
                    title={item.source}
                  >
                    <input
                      type={
                        selectedProfile === "pivote" ? "checkbox" : "radio"
                      }
                      name="review-norm"
                      className="h-4 w-4 accent-blue-700"
                      checked={activeNorms.includes(item.id)}
                      onChange={() =>
                        selectedProfile === "pivote"
                          ? toggleLimitNorm(selection.signature, item.id)
                          : setNorm(selection.signature, item.id)
                      }
                    />
                    {item.name}
                  </label>
                ))}
                <p className="text-xs text-gray-400">
                  {selectedProfile === "pivote"
                    ? "una columna por norma marcada"
                    : "la norma que se evalúa"}
                </p>
              </div>
              <NormLimits
                norms={visibleNorms}
                limits={limits}
                overrides={normOverrides}
                onEdit={(norm, parameter, min, max) =>
                  editNormLimit(
                    selection.signature,
                    norm,
                    parameter,
                    min,
                    max,
                  )
                }
              />
            </PanelSection>
          ) : null}

          <PanelSection
            key="formato"
            title="Formato"
            summary={formatSummary}
            defaultOpen={false}
          >
            <label
              className="flex cursor-pointer items-center gap-2 text-sm text-gray-700"
              title="Marque esto si los informes de este tipo escriben 0.5 en vez de 0,5"
            >
              <input
                type="checkbox"
                className="h-4 w-4 accent-blue-700"
                checked={
                  tableConfigs[selection.signature]?.decimal_point ?? false
                }
                onChange={() =>
                  void toggleDecimalPoint(selection.signature)
                }
              />
              Números con punto decimal (0.5)
            </label>
          </PanelSection>
        </div>
      </aside>
    </>
  );
}
