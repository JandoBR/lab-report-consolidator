import { useMemo, useState } from "react";
import { AlertCircle, AlertTriangle, CheckCircle2, ChevronDown, ChevronUp } from "lucide-react";
import { Button } from "../../../../../frontend/src/components/ui";
import { DataTable } from "../../../../../frontend/src/components/DataTable";
import { cn } from "../../../../../frontend/src/lib/utils";
import type { ProjectCommon } from "../../api";
import { TableList, type TableSection } from "../../TableList";
import {
  ANLA_SUBTERRANEA_TITLE,
  TABLE_LABELS,
  emptyPoint,
  type AnlaSectionData,
  type BuildResult,
  type Issue,
  type PointField,
  type TableView,
} from "../anla-subterranea-api";
import { groupIssues, groupText, isAliasGroup, type IssueGroup } from "../groupIssues";
import { PLAN_TITLE, type Plan } from "../plan-manejo-api";
import { PlanTable } from "../PlanTable";

const POINT_TABLE = "PuntoMuestreoAguaSubter";
const PLAN_KEY = "plan";
const NO_TABLES: TableView[] = [];
const NO_ISSUES: Issue[] = [];

const HOME_FIELDS = new Set([
  "EXPEDIENTE",
  "OPERADOR",
  "PROYECTO",
  "NUM_ACT_AD",
  "FEC_ACT_AD",
  "ART_ACT_AD",
  "DEPTO",
  "MUNICIPIO",
  "VEREDA",
  "CAR",
]);

const SECTION_FIELDS = new Set([
  "LABORAT",
  "COD_LAB",
  "T_MUEST",
  "TIPO_PUNTO",
  "FC_MON_SUB",
]);

const TABLE_POINT_FIELDS = new Set([
  "ID_PUNTO_M",
  "ID_RELACIO",
  "COTA",
  "COOR_ESTE",
  "COOR_NORTE",
]);

const ACTIONABLE_TABLE_POINT_FIELDS = new Set(["ID_PUNTO_M", "ID_RELACIO"]);

const POINT_TABLE_COLUMNS: Record<string, PointField> = {
  ID_PUNTO_M: "id_punto_m",
  ID_RELACIO: "id_relacio",
  VEREDA: "vereda",
  NUM_ACT_AD: "acto",
  COTA: "cota",
  COOR_ESTE: "coor_este",
  COOR_NORTE: "coor_norte",
};

function actionOf(group: IssueGroup): "datos" | "alias" | "table" | null {
  if (HOME_FIELDS.has(group.field) || SECTION_FIELDS.has(group.field)) return "datos";
  if (group.field === "PARAMETRO") return "alias";
  if (TABLE_POINT_FIELDS.has(group.field)) return "table";
  return null;
}

function isReportIssue(group: IssueGroup): boolean {
  const action = actionOf(group);
  if (action === "table") return ACTIONABLE_TABLE_POINT_FIELDS.has(group.field);
  return action !== null;
}

/// The shared DataTable plus the required marker and the missing-value
/// highlight, so the preview and the main table cannot drift apart.
function TablePreview({
  table,
  result,
  data,
  common,
  onEditPoint,
}: {
  table: TableView;
  result: BuildResult;
  data: AnlaSectionData;
  common: ProjectCommon;
  onEditPoint: (ref: string, key: PointField, value: string) => void;
}) {
  const rows = table.rows;
  const columns = table.columns.map((name, index) => ({
    key: `c${index}`,
    name,
  }));
  const required = (index: number) => Boolean(table.required[index]);
  const isPointTable = table.name === POINT_TABLE;
  const pointRows = isPointTable ? result.point_rows : undefined;
  const fieldForColumn = (columnIndex: number) =>
    isPointTable ? POINT_TABLE_COLUMNS[table.columns[columnIndex]] : undefined;
  const isEditableCell = (rowIndex: number, columnIndex: number) =>
    fieldForColumn(columnIndex) !== undefined && pointRows?.[rowIndex] !== undefined;

  const editorFor = (rowIndex: number, columnIndex: number, _value: string) => {
    const field = fieldForColumn(columnIndex);
    const ref = pointRows?.[rowIndex];
    if (!field || !ref) return undefined;
    const point = { ...emptyPoint, ...(data.points[ref] ?? {}) };
    if (field === "acto") {
      const actoChosen = point.acto ?? "";
      const otherActs = common.otros_actos ?? [];
      const actoUnknown =
        actoChosen !== "" && !otherActs.some((act) => act.num_act_ad === actoChosen);
      const mainRes = common.num_act_ad.trim();
      return {
        value: actoChosen,
        ariaLabel: table.columns[columnIndex],
        options: [
          { value: "", label: `Del proyecto (Res. ${mainRes})` },
          ...(actoUnknown
            ? [{ value: actoChosen, label: `Res. ${actoChosen} (no está en la lista)` }]
            : []),
          ...otherActs.map((act) => ({
            value: act.num_act_ad,
            label: `Res. ${act.num_act_ad}${
              act.fec_act_ad.trim() ? ` · ${act.fec_act_ad.trim()}` : ""
            }`,
          })),
        ],
        onCommit: (next: string) => onEditPoint(ref, "acto", next),
      };
    }
    return {
      value: point[field],
      placeholder:
        field === "vereda"
          ? common.vereda
          : field === "id_relacio"
            ? rows[rowIndex]?.[table.columns.indexOf("ID_PUNTO_M")]
            : undefined,
      ariaLabel: table.columns[columnIndex],
      onCommit: (next: string) => onEditPoint(ref, field, next),
    };
  };

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="relative min-h-0 min-w-0 flex-1">
        <div className="absolute inset-0">
          <DataTable
            columns={columns}
            rows={rows}
            headerTitle={(index) => table.descriptions?.[index] || undefined}
            headerSuffix={(index) =>
              required(index) ? (
                <span className="text-red-600" aria-label="Obligatorio">
                  {" "}
                  *
                </span>
              ) : null
            }
            cellClassName={(rowIndex, index, value) => {
              if (value === "" && required(index)) {
                return "bg-amber-100 font-semibold text-amber-900";
              }
              if (isPointTable && !isEditableCell(rowIndex, index)) {
                return "bg-gray-50 text-gray-500";
              }
              return undefined;
            }}
            cellTitle={(_row, index, value) =>
              value === "" && required(index) ? "Obligatorio y vacío" : undefined
            }
            cellEditor={isPointTable ? editorFor : undefined}
          />
        </div>
      </div>
    </div>
  );
}

export default function Revision({
  result,
  plan,
  data,
  common,
  onEditPoint,
  onBack,
  onContinue,
  onStep,
  onAcceptAlias,
}: {
  result: BuildResult | null;
  plan: Plan | null;
  data: AnlaSectionData;
  common: ProjectCommon;
  onEditPoint: (ref: string, key: PointField, value: string) => void;
  onBack: () => void;
  onContinue: () => void;
  onStep: (step: number) => void;
  onAcceptAlias: (name: string, rule: string) => void;
}) {
  const tables = result?.tables ?? NO_TABLES;
  const issues = result?.issues ?? NO_ISSUES;
  const [selected, setSelected] = useState("");
  const [open, setOpen] = useState<boolean | null>(null);

  const groups = useMemo(
    () => groupIssues(issues, tables.map((entry) => entry.name)),
    [issues, tables],
  );
  const errorGroups = useMemo(
    () => groups.filter((group) => group.severity === "error"),
    [groups],
  );
  const pendingGroups = useMemo(
    () => groups.filter((group) => group.severity === "pending"),
    [groups],
  );
  const fixablePending = useMemo(
    () => pendingGroups.filter((group) => isReportIssue(group)),
    [pendingGroups],
  );
  const otherPending = useMemo(
    () => pendingGroups.filter((group) => !isReportIssue(group)),
    [pendingGroups],
  );
  const actionable = errorGroups.concat(fixablePending);

  const errors = errorGroups.length;
  const fixable = fixablePending.filter(
    (group) => !(actionOf(group) === "alias" && !group.suggestion),
  ).length;
  const others = otherPending.length;

  const help = useMemo(() => {
    const map = new Map<string, string>();
    for (const entry of tables) {
      entry.columns.forEach((name, position) => {
        const text = entry.descriptions?.[position];
        if (text) map.set(`${entry.name}\u0000${name}`, text);
      });
    }
    return map;
  }, [tables]);

  const sections = useMemo<TableSection[]>(
    () => [
      {
        title: ANLA_SUBTERRANEA_TITLE,
        items: tables.map((entry) => ({
          key: entry.name,
          name: TABLE_LABELS[entry.name] ?? entry.name,
          file: `${entry.name}.xlsx`,
          rows: entry.rows.length,
          errors: issues.filter(
            (issue) => issue.table === entry.name && issue.severity === "error",
          ).length,
          emptyRequired: entry.rows.reduce(
            (total, row) =>
              total + row.filter((cell, at) => cell === "" && entry.required[at]).length,
            0,
          ),
        })),
      },
      {
        title: PLAN_TITLE,
        items: plan
          ? [{ key: PLAN_KEY, name: "Fichas y acciones", file: plan.export_file, rows: plan.actions }]
          : [],
      },
    ],
    [tables, issues, plan],
  );
  const keys = sections.flatMap((section) => section.items.map((item) => item.key));
  const current = keys.includes(selected) ? selected : keys[0];
  const table = tables.find((entry) => entry.name === current);

  const showDetails = open ?? errors > 0;
  const tone = errors > 0 ? "error" : fixable > 0 ? "pending" : "ok";
  const headline =
    errors > 0
      ? `Hay ${errors} ${errors === 1 ? "dato" : "datos"} por corregir. Puedes exportar de todos modos.`
      : fixable > 0
        ? fixable === 1
          ? "Falta 1 cosa que puedes completar"
          : `Faltan ${fixable} cosas que puedes completar`
        : "Todo listo para exportar";

  const status = {
    error: {
      box: "border-amber-300 bg-amber-50 text-amber-900",
      icon: <AlertCircle className="h-6 w-6 shrink-0 text-red-600" />,
    },
    pending: {
      box: "border-amber-200 bg-amber-50 text-amber-900",
      icon: <AlertTriangle className="h-6 w-6 shrink-0 text-amber-600" />,
    },
    ok: {
      box: "border-green-200 bg-green-50 text-green-900",
      icon: <CheckCircle2 className="h-6 w-6 shrink-0 text-green-600" />,
    },
  }[tone];

  const details = actionable.length + others;

  const itemKey = (group: IssueGroup) =>
    `${group.severity}\u0000${group.table}\u0000${group.field}\u0000${group.name ?? ""}\u0000${group.message}\u0000${group.count}`;

  const openPointsTable = () => setSelected(POINT_TABLE);

  const itemText = (group: IssueGroup) => (
    <>
      {group.field && !isAliasGroup(group) ? (
        <span
          className="font-semibold text-gray-900"
          title={help.get(`${group.table}\u0000${group.field}`)}
        >
          {group.label}:{" "}
        </span>
      ) : null}
      {groupText(group)}
    </>
  );

  return (
    <div className="fade-in flex min-h-0 flex-1 flex-col gap-2">
      <div className={cn("shrink-0 rounded-lg border", status.box)}>
        <div className="flex items-center gap-3 px-4 py-2">
          {status.icon}
          <span className="min-w-0 flex-1 break-words text-lg font-bold">{headline}</span>
          {details > 0 ? (
            <button
              type="button"
              onClick={() => setOpen((value) => !value)}
              aria-expanded={showDetails}
              className="flex shrink-0 items-center gap-1 rounded-md border border-current/20 bg-white/70 px-3 py-1 text-sm font-semibold hover:bg-white"
            >
              {showDetails ? "Ocultar detalles" : "Ver detalles"}
              {showDetails ? <ChevronUp className="h-4 w-4" /> : <ChevronDown className="h-4 w-4" />}
            </button>
          ) : null}
        </div>
        {showDetails ? (
          <div className="max-h-48 overflow-y-auto border-t border-current/10 bg-white text-gray-800">
            {actionable.length > 0 ? (
              <ul className="divide-y divide-gray-100">
                {actionable.map((group) => {
                  const target = actionOf(group);
                  return (
                    <li key={itemKey(group)} className="flex items-center gap-3 px-4 py-1.5">
                      <p className="min-w-0 flex-1 break-words text-sm">{itemText(group)}</p>
                      {target === "alias" && group.name && group.suggestion ? (
                        <Button
                          className="shrink-0 px-3 py-1 text-sm"
                          onClick={() => onAcceptAlias(group.name!, group.suggestion!)}
                        >
                          Sí, es correcto
                        </Button>
                      ) : target === "table" ? (
                        <Button
                          variant="secondary"
                          className="shrink-0 px-3 py-1 text-sm"
                          onClick={openPointsTable}
                        >
                          Ver en la tabla
                        </Button>
                      ) : target === "datos" ? (
                        <Button
                          variant="secondary"
                          className="shrink-0 px-3 py-1 text-sm"
                          onClick={() => onStep(2)}
                        >
                          Ir a Datos
                        </Button>
                      ) : null}
                    </li>
                  );
                })}
              </ul>
            ) : null}
            {others > 0 ? (
              <div className="border-t border-gray-100 px-4 py-2">
                <p className="text-xs font-semibold uppercase tracking-wide text-gray-500">
                  Los informes no traen estos datos (se explica en LEAME.txt)
                </p>
                <ul className="mt-1 space-y-0.5 text-sm text-gray-600">
                  {otherPending.map((group) => (
                    <li key={itemKey(group)} className="flex items-center gap-3 py-0.5">
                      <p className="min-w-0 flex-1 break-words">{itemText(group)}</p>
                      {actionOf(group) === "table" ? (
                        <Button
                          variant="secondary"
                          className="shrink-0 px-3 py-1 text-sm"
                          onClick={openPointsTable}
                        >
                          Ver en la tabla
                        </Button>
                      ) : null}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </div>
        ) : null}
      </div>

      <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[17rem_1fr] gap-4 pt-1">
        <TableList sections={sections} selected={current} onSelect={setSelected} />
        <div className="flex min-h-0 min-w-0 flex-col gap-2">
          {current === POINT_TABLE ? (
            <p className="shrink-0 text-sm text-gray-600">
              Puedes escribir en las celdas blancas: ID del punto, vereda, acto, capa, cota y
              coordenadas. Lo demás sale de los informes o de los datos de la licencia.
            </p>
          ) : null}
          {current === PLAN_KEY && plan ? (
            <div className="relative min-h-0 flex-1">
              <PlanTable cards={plan.cards} />
            </div>
          ) : table && result ? (
            <TablePreview
              key={table.name}
              table={table}
              result={result}
              data={data}
              common={common}
              onEditPoint={onEditPoint}
            />
          ) : null}
        </div>
      </div>

      <div className="flex shrink-0 justify-end gap-2">
        <Button variant="secondary" onClick={onBack}>
          Atrás
        </Button>
        <Button onClick={onContinue}>Continuar</Button>
      </div>
    </div>
  );
}
