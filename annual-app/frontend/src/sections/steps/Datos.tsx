import { Button, Card } from "../../../../../frontend/src/components/ui";
import { cn } from "../../../../../frontend/src/lib/utils";
import type { ProjectCommon as ProjectCommonValue } from "../../api";
import { Field, Select, input, missingInput } from "../../fields";
import {
  emptyPoint,
  type AnlaSectionData,
  type Options,
  type PointInfo,
} from "../anla-subterranea-api";

const MANDATORY = "Obligatorio en la entrega a la ANLA";
const COMPACT = "px-2 py-1.5 text-sm";

const REQUIRED_SECTION = new Set<string>([
  "t_muest",
  "vereda",
  "depto",
  "car",
  "tipo_punto",
  "fc_mon_sub",
]);

const REQUIRED_COMMON = new Set<string>(["operador", "proyecto", "laborat", "cod_lab"]);

function titleFor(required: boolean) {
  return required ? MANDATORY : undefined;
}

export default function Datos({
  common,
  onCommonChange,
  data,
  onChange,
  options,
  points,
  onBack,
  onContinue,
}: {
  common: ProjectCommonValue;
  onCommonChange: (common: ProjectCommonValue) => void;
  data: AnlaSectionData;
  onChange: (data: AnlaSectionData) => void;
  options: Options | null;
  points: string[];
  onBack: () => void;
  onContinue: () => void;
}) {
  const set = (key: keyof Omit<AnlaSectionData, "points">) => (value: string) =>
    onChange({ ...data, [key]: value });
  const setCommon = (key: keyof ProjectCommonValue) => (value: string) =>
    onCommonChange({ ...common, [key]: value });
  const setPoint = (ref: string, key: keyof PointInfo, value: string) =>
    onChange({
      ...data,
      points: { ...data.points, [ref]: { ...emptyPoint, ...data.points[ref], [key]: value } },
    });

  const commonText = (key: keyof ProjectCommonValue, label: string) => {
    const required = REQUIRED_COMMON.has(key);
    const missing = required && common[key].trim() === "";
    return (
      <Field label={label} title={titleFor(required)} missing={missing}>
        <input
          className={cn(input, missing && missingInput)}
          value={common[key]}
          onChange={(e) => setCommon(key)(e.target.value)}
        />
      </Field>
    );
  };

  const sectionText = (
    key: keyof Omit<AnlaSectionData, "points">,
    label: string,
    placeholder?: string,
  ) => {
    const required = REQUIRED_SECTION.has(key);
    const missing = required && String(data[key]).trim() === "";
    return (
      <Field label={label} title={titleFor(required)} missing={missing}>
        <input
          className={cn(input, missing && missingInput)}
          value={String(data[key])}
          placeholder={placeholder}
          onChange={(e) => set(key)(e.target.value)}
        />
      </Field>
    );
  };

  const sectionSelect = (
    key: keyof Omit<AnlaSectionData, "points">,
    label: string,
    values: Options[keyof Options],
  ) => {
    const required = REQUIRED_SECTION.has(key);
    const missing = required && String(data[key]).trim() === "";
    return (
      <Field label={label} title={titleFor(required)} missing={missing}>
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
    <div className="fade-in mx-auto w-full max-w-5xl space-y-4">
      <div className="grid gap-4 lg:grid-cols-2">
        <Card className="space-y-3 p-5">
          <h2 className="text-sm font-bold text-gray-800">Proyecto</h2>
          {commonText("expediente", "Expediente")}
          {commonText("operador", "Operador")}
          {commonText("proyecto", "Proyecto")}
        </Card>

        <Card className="space-y-3 p-5">
          <h2 className="text-sm font-bold text-gray-800">Laboratorio y muestreo</h2>
          {commonText("laborat", "Laboratorio")}
          {commonText("cod_lab", "Código del laboratorio")}
          {sectionSelect("t_muest", "Tipo de muestreo", options?.t_muest ?? [])}
        </Card>

        <Card className="space-y-3 p-5">
          <h2 className="text-sm font-bold text-gray-800">Acto administrativo</h2>
          {sectionText("num_act_ad", "Número")}
          {sectionText("fec_act_ad", "Fecha", "AAAA-MM-DD")}
          {sectionText("art_act_ad", "Artículo, parágrafo o numeral")}
        </Card>

        <Card className="space-y-3 p-5">
          <h2 className="text-sm font-bold text-gray-800">Ubicación y tipo de punto</h2>
          {sectionText("vereda", "Vereda")}
          {sectionSelect("depto", "Departamento", options?.depto ?? [])}
          {sectionSelect("car", "Autoridad ambiental (CAR)", options?.car ?? [])}
          {sectionSelect("tipo_punto", "Periodicidad del punto", options?.tipo_punto ?? [])}
          {sectionSelect("fc_mon_sub", "Capa a la que pertenece el punto", options?.fc_mon_sub ?? [])}
        </Card>
      </div>

      <Card className="space-y-3 p-5">
        <h2 className="text-sm font-bold text-gray-800">Puntos de monitoreo</h2>
        {points.length === 0 ? (
          <p className="text-sm text-gray-500">Los puntos aparecen al agregar informes.</p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[880px] table-fixed border-collapse text-left">
              <colgroup>
                <col className="w-[21%]" />
                <col className="w-[8%]" />
                <col className="w-[14%]" />
                <col className="w-[13%]" />
                <col className="w-[12%]" />
                <col className="w-[8%]" />
                <col className="w-[12%]" />
                <col className="w-[12%]" />
              </colgroup>
              <thead>
                <tr className="border-b border-gray-200 text-xs font-semibold uppercase tracking-wide text-gray-500">
                  <th className="sticky left-0 z-10 bg-white px-3 py-2">Nombre en el informe</th>
                  <th className="px-2 py-2">ID del punto</th>
                  <th className="px-2 py-2">Municipio</th>
                  <th className="px-2 py-2">Vereda</th>
                  <th className="px-2 py-2">Capa: ID relacionado</th>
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
                  const text = (key: keyof PointInfo, placeholder?: string, amber = false) => (
                    <input
                      className={cn(input, COMPACT, amber && point[key].trim() === "" && missingInput)}
                      value={point[key]}
                      placeholder={placeholder}
                      onChange={(e) => setPoint(ref, key, e.target.value)}
                    />
                  );
                  return (
                    <tr key={ref} className="border-b border-gray-100 last:border-0">
                      <td className="sticky left-0 z-10 bg-white px-3 py-2 text-sm font-semibold text-gray-800">
                        {point.nombre || ref}
                      </td>
                      <td className="px-2 py-2">{text("id_punto_m", "P1", true)}</td>
                      <td className="px-2 py-2">
                        <Select
                          value={point.municipio}
                          onChange={(v) => setPoint(ref, "municipio", v)}
                          values={options?.municipio ?? []}
                          placeholder="Según el informe"
                          className={COMPACT}
                        />
                      </td>
                      <td className="px-2 py-2">{text("vereda")}</td>
                      <td className="px-2 py-2">{text("id_relacio")}</td>
                      <td className="px-2 py-2">{text("cota")}</td>
                      <td className="px-2 py-2">{text("coor_este")}</td>
                      <td className="px-2 py-2">{text("coor_norte")}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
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
