import { useEffect, useState } from "react";
import { Button, Card } from "../../../frontend/src/components/ui";
import { cn } from "../../../frontend/src/lib/utils";
import type { DomainValue, ProjectCommon } from "./api";
import { Field, Select, input, missingInput } from "./fields";
import type { Options } from "./sections/anla-subterranea-api";
import { SECTIONS } from "./sections";

const MANDATORY = "Obligatorio en la entrega a la ANLA";
const REQUIRED: (keyof ProjectCommon)[] = ["operador", "proyecto", "depto", "municipio", "vereda", "car"];

export default function ProjectHome({
  common,
  onCommonChange,
  options,
  onOpenSection,
}: {
  common: ProjectCommon;
  onCommonChange: (common: ProjectCommon) => void;
  options: Options | null;
  onOpenSection: (id: string) => void;
}) {
  const [statuses, setStatuses] = useState<Record<string, string>>(() =>
    Object.fromEntries(SECTIONS.filter((s) => s.status).map((s) => [s.id, "…"])),
  );

  useEffect(() => {
    let alive = true;
    for (const section of SECTIONS) {
      if (!section.status) continue;
      section
        .status()
        .then((text) => {
          if (alive) setStatuses((prev) => ({ ...prev, [section.id]: text }));
        })
        .catch(() => {
          if (alive) setStatuses((prev) => ({ ...prev, [section.id]: "—" }));
        });
    }
    return () => {
      alive = false;
    };
  }, []);

  const missingCount = REQUIRED.filter((key) => common[key].trim() === "").length;

  const set = (key: keyof ProjectCommon) => (value: string) =>
    onCommonChange({ ...common, [key]: value });

  const changeDepto = (value: string) =>
    onCommonChange({
      ...common,
      depto: value,
      municipio: value !== "" && common.municipio.startsWith(value) ? common.municipio : "",
    });

  const text = (key: keyof ProjectCommon, label: string, placeholder?: string) => {
    const required = REQUIRED.includes(key);
    const missing = required && common[key].trim() === "";
    return (
      <Field label={label} title={required ? MANDATORY : undefined} missing={missing}>
        <input
          className={cn(input, missing && missingInput)}
          value={common[key]}
          placeholder={placeholder}
          onChange={(e) => set(key)(e.target.value)}
        />
      </Field>
    );
  };

  const select = (key: "depto" | "car", label: string, values: DomainValue[]) => {
    const missing = common[key].trim() === "";
    return (
      <Field label={label} title={MANDATORY} missing={missing}>
        <Select
          value={common[key]}
          onChange={key === "depto" ? changeDepto : set(key)}
          values={values}
          className={cn(missing && missingInput)}
        />
      </Field>
    );
  };

  const municipios =
    common.depto === ""
      ? []
      : (options?.municipio ?? []).filter((m) => m.code.startsWith(common.depto));
  const missingMunicipio = common.municipio.trim() === "";

  return (
    <main className="min-h-0 min-w-0 flex-1 overflow-y-auto overflow-x-hidden p-6">
      <div className="fade-in mx-auto w-full max-w-5xl space-y-4">
        <Card className="space-y-3 p-5">
          <h2 className="text-lg font-semibold text-gray-800">Secciones</h2>
          <ul className="divide-y divide-gray-100">
            {SECTIONS.map((section) => (
              <li key={section.id} className="flex items-center gap-3 py-3 first:pt-0 last:pb-0">
                <span className="min-w-0 flex-1 text-sm font-semibold text-gray-800">
                  {section.title}
                </span>
                {section.status ? (
                  <span className="shrink-0 text-sm text-gray-500">
                    {statuses[section.id] ?? "…"}
                  </span>
                ) : null}
                <Button
                  className="shrink-0 px-4 py-2 text-sm"
                  onClick={() => onOpenSection(section.id)}
                >
                  Abrir
                </Button>
              </li>
            ))}
          </ul>
        </Card>

        <Card className="space-y-4 p-5">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-lg font-semibold text-gray-800">Datos de la licencia</h2>
            <span
              className={cn(
                "shrink-0 text-sm font-semibold",
                missingCount === 0 ? "text-green-700" : "text-amber-700",
              )}
            >
              {missingCount === 0
                ? "Completo"
                : missingCount === 1
                  ? "Falta 1 dato"
                  : `Faltan ${missingCount} datos`}
            </span>
          </div>
          <div className="grid gap-4 lg:grid-cols-2">
            {text("expediente", "Expediente")}
            {text("operador", "Operador")}
            {text("proyecto", "Proyecto")}
            <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500 lg:col-span-2">
              Acto administrativo
            </h3>
            {text("num_act_ad", "Número")}
            {text("fec_act_ad", "Fecha", "AAAA-MM-DD")}
            {text("art_act_ad", "Artículo, parágrafo o numeral")}
            <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500 lg:col-span-2">
              Ubicación
            </h3>
            {select("depto", "Departamento", options?.depto ?? [])}
            <Field label="Municipio" title={MANDATORY} missing={missingMunicipio}>
              <Select
                value={common.depto === "" ? "" : common.municipio}
                onChange={set("municipio")}
                values={municipios}
                placeholder={common.depto === "" ? "Elige primero el departamento" : "— sin indicar —"}
                className={cn(missingMunicipio && missingInput)}
                disabled={common.depto === ""}
              />
            </Field>
            {text("vereda", "Vereda")}
            {select("car", "Autoridad ambiental (CAR)", options?.car ?? [])}
          </div>
        </Card>
      </div>
    </main>
  );
}
