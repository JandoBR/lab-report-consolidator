import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Card } from "../../../frontend/src/components/ui";
import { cn } from "../../../frontend/src/lib/utils";
import type { DomainValue, ProjectCommon } from "./api";
import { Field, Select, input, missingInput } from "./fields";
import type { Options } from "./sections/anla-subterranea-api";

const MANDATORY = "Obligatorio en la entrega a la ANLA";
const REQUIRED: (keyof ProjectCommon)[] = [
  "operador",
  "proyecto",
  "depto",
  "municipio",
  "vereda",
  "car",
];

export default function LicenceData({
  common,
  onCommonChange,
  options,
}: {
  common: ProjectCommon;
  onCommonChange: (common: ProjectCommon) => void;
  options: Options | null;
}) {
  const missingCount = REQUIRED.filter((key) => common[key].trim() === "").length;
  const [expanded, setExpanded] = useState<boolean | null>(null);
  const open = expanded ?? missingCount > 0;

  const set = (key: keyof ProjectCommon) => (value: string) =>
    onCommonChange({ ...common, [key]: value });

  const changeDepto = (value: string) =>
    onCommonChange({
      ...common,
      depto: value,
      municipio:
        value !== "" && common.municipio.startsWith(value) ? common.municipio : "",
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
    <Card className="p-0">
      <button
        type="button"
        onClick={() => setExpanded(!open)}
        aria-expanded={open}
        className="flex w-full items-center gap-2 px-5 py-4 text-left"
      >
        {open ? (
          <ChevronDown className="h-4 w-4 shrink-0 text-gray-500" />
        ) : (
          <ChevronRight className="h-4 w-4 shrink-0 text-gray-500" />
        )}
        <span className="text-lg font-semibold text-gray-800">Datos de la licencia</span>
        {!open ? (
          <span className="min-w-0 truncate text-sm text-gray-500">
            {[common.expediente, common.proyecto].filter(Boolean).join(" · ")}
          </span>
        ) : null}
        <span
          className={cn(
            "ml-auto shrink-0 text-sm font-semibold",
            missingCount === 0 ? "text-green-700" : "text-amber-700",
          )}
        >
          {missingCount === 0
            ? "Completo"
            : missingCount === 1
              ? "Falta 1 dato"
              : `Faltan ${missingCount} datos`}
        </span>
      </button>
      {open ? (
      <div className="grid gap-4 border-t border-gray-100 px-5 py-4 lg:grid-cols-2">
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
      ) : null}
    </Card>
  );
}
