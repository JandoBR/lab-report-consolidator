import { Fragment, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { cn } from "../../../../../frontend/src/lib/utils";
import type { ProjectCommon } from "../../api";
import { Field, Select, input, missingInput } from "../../fields";
import {
  emptyPoint,
  type AnlaSectionData,
  type Options,
  type PointInfo,
} from "../anla-subterranea-api";

const MANDATORY = "Obligatorio en la entrega a la ANLA";
const COMPACT = "px-2 py-1.5 text-sm";

type SectionKey = keyof Omit<AnlaSectionData, "points" | "param_aliases">;

const REQUIRED_SECTION: SectionKey[] = ["laborat", "cod_lab", "t_muest", "tipo_punto", "fc_mon_sub"];

export default function Datos({
  common,
  data,
  onChange,
  options,
  points,
  onBack,
  onContinue,
}: {
  common: ProjectCommon;
  data: AnlaSectionData;
  onChange: (data: AnlaSectionData) => void;
  options: Options | null;
  points: string[];
  onBack: () => void;
  onContinue: () => void;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const missingSection = REQUIRED_SECTION.filter((key) => String(data[key]).trim() === "").length;
  const [openValues, setOpenValues] = useState(() => missingSection > 0);
  const aliases = Object.entries(data.param_aliases ?? {});

  const removeAlias = (name: string) => {
    const next = { ...(data.param_aliases ?? {}) };
    delete next[name];
    onChange({ ...data, param_aliases: next });
  };

  const set = (key: SectionKey) => (value: string) => onChange({ ...data, [key]: value });

  const setPoint = (ref: string, key: keyof PointInfo, value: string) =>
    onChange({
      ...data,
      points: { ...data.points, [ref]: { ...emptyPoint, ...data.points[ref], [key]: value } },
    });

  const clearActo = (ref: string) =>
    onChange({
      ...data,
      points: {
        ...data.points,
        [ref]: {
          ...emptyPoint,
          ...data.points[ref],
          num_act_ad: "",
          fec_act_ad: "",
          art_act_ad: "",
        },
      },
    });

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

  const pointInput = (
    ref: string,
    point: PointInfo,
    key: keyof PointInfo,
    placeholder?: string,
    amber = false,
  ) => (
    <input
      className={cn(input, COMPACT, amber && point[key].trim() === "" && missingInput)}
      value={point[key]}
      placeholder={placeholder}
      onChange={(e) => setPoint(ref, key, e.target.value)}
    />
  );

  const actoParts = (point: PointInfo) => {
    const num = point.num_act_ad.trim();
    const fec = point.fec_act_ad.trim();
    const art = point.art_act_ad.trim();
    return [num, fec, art ? `art. ${art}` : ""].filter(Boolean);
  };

  return (
    <div className="space-y-4">
      <Card className="space-y-3 p-5">
        <h2 className="text-sm font-bold text-gray-800">Puntos de monitoreo</h2>
        {points.length === 0 ? (
          <p className="text-sm text-gray-500">Los puntos aparecen al agregar informes.</p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[960px] table-fixed border-collapse text-left">
              <colgroup>
                <col className="w-[18%]" />
                <col className="w-[9%]" />
                <col className="w-[11%]" />
                <col className="w-[16%]" />
                <col className="w-[12%]" />
                <col className="w-[11%]" />
                <col className="w-[11%]" />
                <col className="w-[12%]" />
              </colgroup>
              <thead>
                <tr className="border-b border-gray-200 text-xs font-semibold uppercase tracking-wide text-gray-500">
                  <th rowSpan={2} className="sticky left-0 z-10 bg-white px-3 py-2">
                    Nombre en el informe
                  </th>
                  <th rowSpan={2} className="px-2 py-2">
                    ID del punto
                  </th>
                  <th rowSpan={2} className="px-2 py-2">
                    Vereda
                    <span className="mt-0.5 block text-xs font-normal normal-case tracking-normal text-gray-500">
                      vacía = la del proyecto
                    </span>
                  </th>
                  <th rowSpan={2} className="px-2 py-2">
                    Acto administrativo
                  </th>
                  <th rowSpan={2} className="px-2 py-2">
                    Capa: ID relacionado
                  </th>
                  <th
                    colSpan={3}
                    className="border-b border-gray-100 px-2 py-2 text-center font-medium normal-case tracking-normal text-gray-400"
                  >
                    No vienen en los informes
                  </th>
                </tr>
                <tr className="border-b border-gray-200 text-xs font-semibold uppercase tracking-wide text-gray-500">
                  <th className="px-2 py-2" title="Metros sobre el nivel del mar">
                    Cota (m)
                  </th>
                  <th className="px-2 py-2" title="Coordenadas Magna-Sirgas, origen local">
                    Este
                  </th>
                  <th className="px-2 py-2" title="Coordenadas Magna-Sirgas, origen local">
                    Norte
                  </th>
                </tr>
              </thead>
              <tbody>
                {points.map((ref) => {
                  const point = { ...emptyPoint, ...data.points[ref] };
                  const parts = actoParts(point);
                  const actoFilled = [point.num_act_ad, point.fec_act_ad, point.art_act_ad].filter(
                    (value) => value.trim() !== "",
                  ).length;
                  const actoIncomplete = actoFilled > 0 && actoFilled < 3;
                  const open = editing === ref;
                  return (
                    <Fragment key={ref}>
                      <tr className={cn("border-b border-gray-100", open && "border-b-0")}>
                        <td className="sticky left-0 z-10 bg-white px-3 py-2 text-sm font-semibold text-gray-800">
                          {point.nombre || ref}
                        </td>
                        <td className="px-2 py-2">{pointInput(ref, point, "id_punto_m", undefined, true)}</td>
                        <td className="px-2 py-2">
                          {pointInput(ref, point, "vereda", common.vereda)}
                        </td>
                        <td className="px-2 py-2">
                          <div className="flex items-center justify-between gap-2">
                            <span
                              className={cn(
                                "min-w-0 break-words text-sm",
                                actoIncomplete
                                  ? "font-semibold text-amber-700"
                                  : parts.length === 0
                                    ? "text-gray-400"
                                    : "text-gray-800",
                              )}
                            >
                              {actoIncomplete
                                ? "Incompleto"
                                : parts.length === 0
                                  ? "Del proyecto"
                                  : parts.join(" · ")}
                            </span>
                            <button
                              type="button"
                              onClick={() => setEditing(open ? null : ref)}
                              className="shrink-0 text-xs font-semibold text-blue-700 hover:underline"
                            >
                              Cambiar
                            </button>
                          </div>
                        </td>
                        <td className="px-2 py-2">{pointInput(ref, point, "id_relacio")}</td>
                        <td className="px-2 py-2">{pointInput(ref, point, "cota")}</td>
                        <td className="px-2 py-2">{pointInput(ref, point, "coor_este")}</td>
                        <td className="px-2 py-2">{pointInput(ref, point, "coor_norte")}</td>
                      </tr>
                      {open ? (
                        <tr className="border-b border-gray-100 bg-gray-50">
                          <td colSpan={8} className="px-3 py-3">
                            <div className="space-y-2">
                              <p className="text-xs text-gray-600">
                                Si cambias el acto de este punto, completa los tres datos.
                              </p>
                              <div className="flex flex-wrap items-end gap-2">
                              <label className="block w-32">
                                <span className="mb-1 block text-xs font-semibold text-gray-600">
                                  Número
                                </span>
                                <input
                                  className={cn(input, COMPACT)}
                                  value={point.num_act_ad}
                                  placeholder="Número"
                                  onChange={(e) => setPoint(ref, "num_act_ad", e.target.value)}
                                />
                              </label>
                              <label className="block w-36">
                                <span className="mb-1 block text-xs font-semibold text-gray-600">
                                  Fecha
                                </span>
                                <input
                                  className={cn(input, COMPACT)}
                                  value={point.fec_act_ad}
                                  placeholder="AAAA-MM-DD"
                                  onChange={(e) => setPoint(ref, "fec_act_ad", e.target.value)}
                                />
                              </label>
                              <label className="block w-28">
                                <span className="mb-1 block text-xs font-semibold text-gray-600">
                                  Artículo
                                </span>
                                <input
                                  className={cn(input, COMPACT)}
                                  value={point.art_act_ad}
                                  placeholder="Artículo"
                                  onChange={(e) => setPoint(ref, "art_act_ad", e.target.value)}
                                />
                              </label>
                              <div className="ml-auto flex items-end gap-2">
                                <Button
                                  variant="secondary"
                                  className="px-3 py-1.5 text-sm"
                                  onClick={() => {
                                    clearActo(ref);
                                    setEditing(null);
                                  }}
                                >
                                  Usar el del proyecto
                                </Button>
                                <Button
                                  className="px-3 py-1.5 text-sm"
                                  onClick={() => setEditing(null)}
                                >
                                  Listo
                                </Button>
                              </div>
                              </div>
                            </div>
                          </td>
                        </tr>
                      ) : null}
                    </Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>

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
