import { cn } from "../lib/utils";

const STEPS = ["Agregar archivos", "Revisar", "Exportar"];

export function Stepper({
  current,
  onSelect,
  maxReached,
  steps = STEPS,
}: {
  current: number;
  onSelect: (step: number) => void;
  maxReached: number;
  /// Labels of the steps, in order; defaults to the consolidator's three.
  steps?: string[];
}) {
  return (
    <ol className="flex items-center gap-1 rounded-xl border border-gray-200 bg-gray-50 p-1">
      {steps.map((label, index) => {
        const step = index + 1;
        const enabled = step <= maxReached;
        const active = step === current;
        return (
          <li key={label} className="flex items-center">
            <button
              type="button"
              disabled={!enabled}
              title={
                enabled
                  ? active
                    ? "Paso actual"
                    : "Ir a este paso"
                  : "Aún no disponible"
              }
              onClick={() => enabled && onSelect(step)}
              className={cn(
                "flex items-center gap-2 rounded-lg px-4 py-2 text-base font-semibold transition",
                active
                  ? "bg-blue-700 text-white shadow"
                  : enabled
                    ? "cursor-pointer text-blue-800 hover:bg-blue-100"
                    : "cursor-not-allowed text-gray-400",
              )}
            >
              <span
                className={cn(
                  "flex h-7 w-7 items-center justify-center rounded-full text-sm font-bold",
                  active
                    ? "bg-white text-blue-700"
                    : enabled
                      ? "bg-blue-200 text-blue-900"
                      : "bg-gray-200 text-gray-500",
                )}
              >
                {step}
              </span>
              {label}
            </button>
            {index < steps.length - 1 ? (
              <span className="px-1 text-lg text-gray-300">›</span>
            ) : null}
          </li>
        );
      })}
    </ol>
  );
}
