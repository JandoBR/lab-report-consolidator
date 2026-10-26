import { useState, type ReactNode } from "react";

/// Sección plegable del panel de opciones. La cabecera —con un resumen del
/// estado— se muestra **siempre**, así el panel no da saltos cuando cambian el
/// perfil, los datos o la selección: solo se despliega el contenido que hace
/// falta. Está pensada para que el panel siga siendo legible aunque crezca.
export function PanelSection({
  title,
  summary,
  defaultOpen = true,
  children,
}: {
  title: string;
  summary?: string;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <section className="border-b border-gray-100 last:border-b-0">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        className="flex w-full items-center gap-2 px-4 py-3 text-left hover:bg-gray-50"
      >
        <span className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          {title}
        </span>
        <span className="min-w-0 flex-1 truncate text-right text-xs text-gray-400">
          {summary}
        </span>
        <span
          className={`shrink-0 text-gray-400 transition-transform ${
            open ? "rotate-90" : ""
          }`}
        >
          ▸
        </span>
      </button>
      {open ? <div className="space-y-2 px-4 pb-4">{children}</div> : null}
    </section>
  );
}
