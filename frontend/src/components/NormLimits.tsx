import { useEffect, useRef, useState } from "react";
import type { LimitStatus, NormInfo } from "../lib/types";

/// Converts what was typed in a field to a number (accepts comma or dot);
/// empty = no bound.
function toNumber(text: string): number | null {
  const clean = text.trim().replace(",", ".");
  if (clean === "") return null;
  const value = Number(clean);
  return Number.isFinite(value) ? value : null;
}

/// How a bound is shown in the field (decimal comma, like the rest of the app).
function asText(value: number | null): string {
  return value === null ? "" : String(value).replace(".", ",");
}

/// Field for one bound. It keeps what was typed in local state and only
/// applies it on leaving the field (or with Enter): if it were applied on
/// every keystroke, the value the backend returns would overwrite what is being typed (e.g. the comma).
function LimitField({
  label,
  value,
  className,
  onCommit,
}: {
  label: string;
  value: number | null;
  className: string;
  onCommit: (value: number | null) => void;
}) {
  const [draft, setDraft] = useState(() => asText(value));
  const previous = useRef(value);

  // It only resynchronizes when the backend value really changes (e.g. after
  // applying it or when switching standard); that way it does not overwrite what is typed.
  useEffect(() => {
    if (previous.current !== value) {
      previous.current = value;
      setDraft(asText(value));
    }
  }, [value]);

  return (
    <input
      type="text"
      inputMode="decimal"
      aria-label={label}
      value={draft}
      placeholder="—"
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => {
        const next = toNumber(draft);
        if (next !== value) onCommit(next);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") (event.target as HTMLInputElement).blur();
        if (event.key === "Escape") {
          setDraft(asText(value));
          (event.target as HTMLInputElement).blur();
        }
      }}
      className={className}
    />
  );
}

/// Editor of the bounds of the **active** standards: one block per standard,
/// without a selector. Marking a standard (above) activates it; here only its
/// minimums and maximums are adjusted. Clearing both bounds restores the value of the law.
export function NormLimits({
  norms,
  limits,
  overrides,
  onEdit,
}: {
  norms: NormInfo[];
  limits: LimitStatus[];
  overrides: Map<string, Set<string>>;
  onEdit: (
    norm: string,
    parameter: string,
    min: number | null,
    max: number | null,
  ) => void;
}) {
  // Groups by standard; the limits already come ordered by standard.
  const groups: { id: string; limits: LimitStatus[] }[] = [];
  for (const limit of limits) {
    const id = limit.norm ?? "";
    const last = groups[groups.length - 1];
    if (last && last.id === id) last.limits.push(limit);
    else groups.push({ id, limits: [limit] });
  }
  if (groups.length === 0) {
    return (
      <p className="text-xs text-gray-400">
        Marca una norma para ver y ajustar sus cotas.
      </p>
    );
  }
  return (
    <div className="space-y-4">
      {groups.map((group) => {
        const info = norms.find((item) => item.id === group.id);
        const shown = group.limits.filter(
          (limit) => limit.min !== null || limit.max !== null,
        );
        const overridden = overrides.get(group.id);
        return (
          <div key={group.id} className="space-y-1">
            <span className="block text-xs font-semibold uppercase tracking-wide text-gray-500">
              {info?.name ?? group.id}
            </span>
            {info ? (
              <p className="text-xs text-gray-500">{info.source}</p>
            ) : null}
            {shown.length === 0 ? (
              <p className="text-xs text-gray-400">
                Sin cotas para los parámetros del informe.
              </p>
            ) : (
              <div className="space-y-1">
                {shown.map((limit) => {
                  const custom = overridden?.has(limit.parameter) ?? false;
                  const fieldClass = `w-20 rounded border px-1 py-0.5 text-right ${
                    custom ? "border-blue-400" : "border-gray-300"
                  }`;
                  return (
                    <div
                      key={limit.parameter}
                      className="flex items-center gap-2 text-sm"
                    >
                      <span
                        className={`min-w-0 flex-1 truncate ${
                          custom
                            ? "font-semibold text-blue-800"
                            : "text-gray-700"
                        }`}
                        title={limit.parameter}
                      >
                        {limit.parameter}
                      </span>
                      <LimitField
                        label={`Mínimo de ${limit.parameter}`}
                        value={limit.min}
                        className={fieldClass}
                        onCommit={(min) =>
                          onEdit(group.id, limit.parameter, min, limit.max)
                        }
                      />
                      <LimitField
                        label={`Máximo de ${limit.parameter}`}
                        value={limit.max}
                        className={fieldClass}
                        onCommit={(max) =>
                          onEdit(group.id, limit.parameter, limit.min, max)
                        }
                      />
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        );
      })}
      <p className="text-xs text-gray-400">
        vaciar las dos cotas devuelve el valor de la ley
      </p>
    </div>
  );
}
