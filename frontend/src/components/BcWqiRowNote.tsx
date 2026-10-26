import { useState } from "react";
import type { ReactNode } from "react";
import type { WqiParams, WqiSummary, ManualEntry } from "../lib/types";

/// Quita de `manual` las entradas que quedaron vacías.
export function cleanManual(
  manual: Record<string, ManualEntry>,
): Record<string, ManualEntry> {
  const next: Record<string, ManualEntry> = {};
  for (const [parameter, entry] of Object.entries(manual)) {
    const samples = Object.fromEntries(
      Object.entries(entry.samples ?? {}).filter(
        ([, value]) => value.trim() !== "",
      ),
    );
    const all = entry.all?.trim() ?? "";
    if (all !== "" || Object.keys(samples).length > 0) {
      next[parameter] = {
        all,
        filled: all === "" ? [] : (entry.filled ?? []),
        samples,
      };
    }
  }
  return next;
}

function Action({
  onClick,
  children,
}: {
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="font-semibold text-blue-700 underline hover:text-blue-900"
    >
      {children}
    </button>
  );
}

/// Nota bajo el nombre de un parámetro en una matriz: lo que se escribió a
/// mano y, en el índice BC WQI (`summary`), lo que falta (sin dato, nombre
/// parecido), con su acción al lado. Devuelve `null` si no hay nada que decir.
export function BcWqiRowNote({
  label,
  summary,
  params,
  manual,
  empty,
  onChange,
  onManual,
}: {
  label: string;
  /// Muestras de esta fila que siguen sin dato.
  empty: string[];
  summary?: WqiSummary;
  params: WqiParams;
  /// Valores a mano de este proyecto.
  manual: Record<string, ManualEntry>;
  onChange: (patch: Partial<WqiParams>) => void;
  onManual: (manual: Record<string, ManualEntry>) => void;
}) {
  const [filling, setFilling] = useState(false);
  const [value, setValue] = useState("");

  const aliases = params.aliases ?? {};
  const rejected = params.rejected ?? {};
  const status = summary?.limits.find(
    (limit) => limit.parameter === label || limit.rows.includes(label),
  );
  const missing =
    status !== undefined &&
    (status.min !== null || status.max !== null) &&
    status.measured === 0;
  const filled = manual[label]?.all ?? "";
  const takenAs = aliases[label];

  // El valor vale para las muestras que hay ahora sin dato; las que lleguen
  // después quedan vacías hasta que se revisen.
  const setAll = (all: string) => {
    onManual(
      cleanManual({
        ...manual,
        [label]: { ...manual[label], all, filled: all === "" ? [] : empty },
      }),
    );
  };
  // Muestras que llegaron después de llenar la fila.
  const pending = filled !== "" ? empty : [];
  const extendFill = () => {
    onManual(
      cleanManual({
        ...manual,
        [label]: {
          ...manual[label],
          filled: [...(manual[label]?.filled ?? []), ...pending],
        },
      }),
    );
  };

  if (!missing && filled === "" && takenAs === undefined) return null;

  return (
    <div className="mt-0.5 space-y-0.5 text-xs font-normal text-gray-500">
      {missing && status.suggestion ? (
        <p>
          ¿Es «{status.suggestion}»?{" "}
          <Action
            onClick={() =>
              onChange({
                aliases: { ...aliases, [status.suggestion!]: status.parameter },
              })
            }
          >
            Sí
          </Action>
          {" · "}
          <Action
            onClick={() =>
              onChange({
                rejected: {
                  ...rejected,
                  [status.parameter]: [
                    ...(rejected[status.parameter] ?? []),
                    status.suggestion!,
                  ],
                },
              })
            }
          >
            No
          </Action>
        </p>
      ) : null}
      {missing && !filling ? (
        <p>
          <Action onClick={() => setFilling(true)}>Llenar toda la fila</Action>
        </p>
      ) : null}
      {missing && filling ? (
        <form
          className="flex items-center gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (value.trim() !== "") setAll(value.trim());
            setFilling(false);
          }}
        >
          <input
            autoFocus
            aria-label={`Valor de ${label} para todas las muestras`}
            value={value}
            onChange={(event) => setValue(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") setFilling(false);
            }}
            placeholder="<0,005"
            className="w-24 rounded border border-blue-500 px-1 py-0.5 text-sm text-gray-900"
          />
          <button
            type="submit"
            className="font-semibold text-blue-700 underline hover:text-blue-900"
          >
            Aceptar
          </button>
        </form>
      ) : null}
      {filled !== "" ? (
        <p>
          A mano: {filled} donde no había dato ·{" "}
          <Action onClick={() => setAll("")}>Quitar</Action>
        </p>
      ) : null}
      {pending.length > 0 ? (
        <p className="text-amber-800">
          {pending.length === 1
            ? "1 muestra nueva sin dato"
            : `${pending.length} muestras nuevas sin dato`}{" "}
          · <Action onClick={extendFill}>Usar también {filled}</Action>
        </p>
      ) : null}
      {takenAs !== undefined ? (
        <p>
          Se toma como {takenAs} ·{" "}
          <Action
            onClick={() => {
              const next = { ...aliases };
              delete next[label];
              onChange({ aliases: next });
            }}
          >
            Deshacer
          </Action>
        </p>
      ) : null}
    </div>
  );
}
