import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { cn } from "../../../../../frontend/src/lib/utils";
import { Field, Select, input, missingInput } from "../../fields";
import type { AnlaSectionData, Options } from "../anla-subterranea-api";

const MANDATORY = "Obligatorio en la entrega a la ANLA";

type SectionKey = keyof Omit<AnlaSectionData, "points" | "param_aliases">;

const REQUIRED_SECTION: SectionKey[] = ["laborat", "cod_lab", "t_muest", "tipo_punto", "fc_mon_sub"];

export default function Datos({
  data,
  onChange,
  options,
  onBack,
  onContinue,
}: {
  data: AnlaSectionData;
  onChange: (data: AnlaSectionData) => void;
  options: Options | null;
  onBack: () => void;
  onContinue: () => void;
}) {
  const missingSection = REQUIRED_SECTION.filter((key) => String(data[key]).trim() === "").length;
  const [openValues, setOpenValues] = useState(() => missingSection > 0);
  const aliases = Object.entries(data.param_aliases ?? {});

  const removeAlias = (name: string) => {
    const next = { ...(data.param_aliases ?? {}) };
    delete next[name];
    onChange({ ...data, param_aliases: next });
  };

  const set = (key: SectionKey) => (value: string) => onChange({ ...data, [key]: value });

  const sectionText = (key: "laborat" | "cod_lab", label: string) => {
    const missing = String(data[key]).trim() === "";
    return (
      <Field label={label} title={MANDATORY} missing={missing}>
        <input
          className={cn(input, missing && missingInput)}
          value={String(data[key])}
          onChange={(e) => set(key)(e.target.value)}
        />
      </Field>
    );
  };

  const sectionSelect = (
    key: "t_muest" | "tipo_punto" | "fc_mon_sub",
    label: string,
    values: Options[keyof Options],
  ) => {
    const missing = String(data[key]).trim() === "";
    return (
      <Field label={label} title={MANDATORY} missing={missing}>
        <Select
          value={String(data[key])}
          onChange={set(key)}
          values={values}
          className={cn(missing && missingInput)}
        />
      </Field>
    );
  };

  return (
    <div className="space-y-4">
      <Card className="overflow-hidden p-0">
        <button
          type="button"
          onClick={() => setOpenValues((value) => !value)}
          aria-expanded={openValues}
          className="flex w-full items-center gap-2 px-5 py-4 text-left"
        >
          {openValues ? (
            <ChevronDown className="h-4 w-4 shrink-0 text-gray-500" />
          ) : (
            <ChevronRight className="h-4 w-4 shrink-0 text-gray-500" />
          )}
          <span className="text-base font-bold text-gray-800">Valores de esta sección</span>
          <span
            className={cn(
              "ml-auto shrink-0 text-sm font-semibold",
              missingSection === 0 ? "text-green-700" : "text-amber-700",
            )}
          >
            {missingSection === 0
              ? "Completo"
              : missingSection === 1
                ? "Falta 1"
                : `Faltan ${missingSection}`}
          </span>
        </button>
        {openValues ? (
          <div className="grid gap-4 border-t border-gray-100 px-5 py-4 lg:grid-cols-2">
            {sectionText("laborat", "Laboratorio")}
            {sectionText("cod_lab", "Código del laboratorio")}
            {sectionSelect("t_muest", "Tipo de muestreo", options?.t_muest ?? [])}
            {sectionSelect("tipo_punto", "Periodicidad del punto", options?.tipo_punto ?? [])}
            {sectionSelect("fc_mon_sub", "Capa a la que pertenece el punto", options?.fc_mon_sub ?? [])}
          </div>
        ) : null}
        {aliases.length > 0 ? (
          <div className="border-t border-gray-100 px-5 py-3">
            <p className="mb-1.5 text-xs font-semibold uppercase tracking-wide text-gray-500">
              Nombres equivalentes aceptados
            </p>
            <ul className="space-y-1">
              {aliases.map(([name, rule]) => (
                <li key={name} className="flex items-center gap-3 text-sm text-gray-800">
                  <span className="min-w-0 break-words">
                    {name} → <span className="font-semibold">{rule}</span>
                  </span>
                  <button
                    type="button"
                    onClick={() => removeAlias(name)}
                    className="shrink-0 text-xs font-semibold text-blue-700 hover:underline"
                  >
                    Quitar
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}
      </Card>

      <div className="flex justify-end gap-2 pb-1">
        <Button variant="secondary" onClick={onBack}>
          Atrás
        </Button>
        <Button onClick={onContinue}>Continuar</Button>
      </div>
    </div>
  );
}
