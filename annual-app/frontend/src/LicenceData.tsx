import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button, Card } from "../../../frontend/src/components/ui";
import { askToConfirm } from "../../../frontend/src/components/ConfirmDialog";
import { cn } from "../../../frontend/src/lib/utils";
import type { DomainValue, OtherAct, ProjectCommon } from "./api";
import { Field, Select, input, missingInput } from "./fields";
import type { Options } from "./sections/anla-subterranea-api";

const MANDATORY = "Obligatorio en la entrega a la ANLA";
const COMPACT = "px-2 py-1.5 text-sm";
const normalizeAct = (value: string) => value.trim().toLowerCase();
type CommonTextKey = Exclude<keyof ProjectCommon, "otros_actos">;
const REQUIRED: CommonTextKey[] = [
  "operador",
  "proyecto",
  "depto",
  "municipio",
  "car",
];

export default function LicenceData({
  common,
  onCommonChange,
  options,
  usage,
  onActRemoved,
  onActRenamed,
}: {
  common: ProjectCommon;
  onCommonChange: (common: ProjectCommon) => void;
  options: Options | null;
  usage: Record<string, number>;
  onActRemoved: (num: string) => void;
  onActRenamed: (oldNum: string, newNum: string) => void;
}) {
  const otherActs = common.otros_actos ?? [];
  const missingRequired = REQUIRED.filter((key) => common[key].trim() === "").length;
  const mainActNum = normalizeAct(common.num_act_ad);
  const duplicateAct = (index: number, value: string) => {
    const num = normalizeAct(value);
    if (num === "") return false;
    if (num === mainActNum) return true;
    return otherActs.some(
      (other, position) => position !== index && normalizeAct(other.num_act_ad) === num,
    );
  };
  const missingActs = otherActs.reduce(
    (count, act, index) =>
      count +
      [act.num_act_ad, act.fec_act_ad, act.art_act_ad].filter((value) => value.trim() === "").length +
      (duplicateAct(index, act.num_act_ad) ? 1 : 0),
    0,
  );
  const missingCount = missingRequired + missingActs;
  const [expanded, setExpanded] = useState<boolean | null>(null);
  const open = expanded ?? missingCount > 0;

  const set = (key: CommonTextKey) => (value: string) =>
    onCommonChange({ ...common, [key]: value });

  const setOtherActs = (next: OtherAct[]) =>
    onCommonChange({ ...common, otros_actos: next });

  const updateOtherAct = (index: number, key: keyof OtherAct, value: string) => {
    const previous = otherActs[index];
    if (
      key === "num_act_ad" &&
      previous.num_act_ad !== value &&
      previous.num_act_ad !== "" &&
      value.trim() !== "" &&
      !duplicateAct(index, value)
    ) {
      onActRenamed(previous.num_act_ad, value);
    }
    setOtherActs(
      otherActs.map((act, position) =>
        position === index ? { ...act, [key]: value } : act,
      ),
    );
  };

  const removeOtherAct = async (index: number) => {
    const num = otherActs[index].num_act_ad;
    const key = normalizeAct(num);
    const remaining = otherActs.filter((_, position) => position !== index);
    const stillReferenced =
      key !== "" &&
      (key === mainActNum || remaining.some((act) => normalizeAct(act.num_act_ad) === key));
    const count = key === "" || stillReferenced ? 0 : (usage[num] ?? 0);
    if (count > 0) {
      const confirmed = await askToConfirm(
        count === 1
          ? "Hay 1 punto con este acto; pasará al acto del proyecto."
          : `Hay ${count} puntos con este acto; pasarán al acto del proyecto.`,
        "Quitar",
      );
      if (!confirmed) return;
    }
    setOtherActs(remaining);
    if (num !== "" && !stillReferenced) onActRemoved(num);
  };

  const changeDepto = (value: string) =>
    onCommonChange({
      ...common,
      depto: value,
      municipio:
        value !== "" && common.municipio.startsWith(value) ? common.municipio : "",
    });

  const text = (key: CommonTextKey, label: string, placeholder?: string) => {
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
        <div className="space-y-2 lg:col-span-2">
          <div className="space-y-1">
            <h4 className="text-sm font-semibold text-gray-700">Otros actos administrativos</h4>
            <p className="text-xs text-gray-500">
              Úsalos para los puntos que se rigen por otra resolución.
            </p>
          </div>
          {otherActs.map((act, index) => {
            const missingNum = act.num_act_ad.trim() === "";
            const duplicateNum = duplicateAct(index, act.num_act_ad);
            const missingFec = act.fec_act_ad.trim() === "";
            const missingArt = act.art_act_ad.trim() === "";
            const otherText = (
              key: keyof OtherAct,
              label: string,
              placeholder: string | undefined,
              missing: boolean,
              warning?: string,
            ) => (
              <Field label={label} title={MANDATORY} missing={missing}>
                <input
                  className={cn(input, COMPACT, (missing || warning !== undefined) && missingInput)}
                  value={act[key]}
                  placeholder={placeholder}
                  onChange={(e) => updateOtherAct(index, key, e.target.value)}
                />
                {warning !== undefined ? (
                  <span className="mt-1 block text-xs font-semibold text-amber-700">{warning}</span>
                ) : null}
              </Field>
            );
            return (
              <div key={index} className="flex flex-wrap items-start gap-2">
                <div className="min-w-32 flex-1">
                  {otherText(
                    "num_act_ad",
                    "Número",
                    undefined,
                    missingNum,
                    duplicateNum ? "Ya hay otro acto con este número" : undefined,
                  )}
                </div>
                <div className="w-36">
                  {otherText("fec_act_ad", "Fecha", "AAAA-MM-DD", missingFec)}
                </div>
                <div className="min-w-32 flex-1">
                  {otherText("art_act_ad", "Artículo", undefined, missingArt)}
                </div>
                <button
                  type="button"
                  onClick={() => void removeOtherAct(index)}
                  className="shrink-0 pt-7 text-xs font-semibold text-blue-700 hover:underline"
                >
                  Quitar
                </button>
              </div>
            );
          })}
          <Button
            variant="secondary"
            className="px-3 py-1.5 text-sm"
            onClick={() =>
              setOtherActs([...otherActs, { num_act_ad: "", fec_act_ad: "", art_act_ad: "" }])
            }
          >
            Añadir otro acto
          </Button>
        </div>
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
        <Field label="Vereda (puede quedar en blanco)">
          <input
            className={input}
            value={common.vereda}
            onChange={(e) => set("vereda")(e.target.value)}
          />
        </Field>
        {select("car", "Autoridad ambiental (CAR)", options?.car ?? [])}
      </div>
      ) : null}
    </Card>
  );
}
