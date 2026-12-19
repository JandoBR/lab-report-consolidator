import { useMemo, useState } from "react";
import { AlertCircle, AlertTriangle, CheckCircle2, ChevronDown, ChevronUp } from "lucide-react";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { DataTable } from "../../../../../frontend/src/components/DataTable";
import { cn } from "../../../../../frontend/src/lib/utils";
import { TableSelector } from "../../TableSelector";
import type { BuildResult, TableView } from "../anla-subterranea-api";
import { groupIssues, groupText, isAliasGroup, type IssueGroup } from "../groupIssues";

const SHOWN_ROWS = 200;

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

const POINTS_FIELDS = new Set([
  "ID_PUNTO_M",
  "ID_RELACIO",
  "LABORAT",
  "COD_LAB",
  "T_MUEST",
  "TIPO_PUNTO",
  "FC_MON_SUB",
]);

function targetOf(group: IssueGroup): "datos" | "alias" | null {
  if (HOME_FIELDS.has(group.field) || POINTS_FIELDS.has(group.field)) return "datos";
  if (group.field === "PARAMETRO") return "alias";
  return null;
}

/// The shared DataTable plus the required marker and the missing-value
/// highlight, so the preview and the main table cannot drift apart.
function TablePreview({ table }: { table: TableView }) {
  const rows = table.rows.slice(0, SHOWN_ROWS);
  const columns = table.columns.map((name, index) => ({
    key: `c${index}`,
    name,
  }));
  const required = (index: number) => Boolean(table.required[index]);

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
          cellClassName={(_row, index, value) =>
            value === "" && required(index)
              ? "bg-amber-100 font-semibold text-amber-900"
              : undefined
          }
          cellTitle={(_row, index, value) =>
            value === "" && required(index) ? "Obligatorio y vacío" : undefined
          }
        />
        </div>
      </div>
    </div>
  );
}

export default function Revision({
  result,
  onBack,
  onContinue,
  onStep,
  onAcceptAlias,
}: {
  result: BuildResult;
  onBack: () => void;
  onContinue: () => void;
  onStep: (step: number) => void;
  onAcceptAlias: (name: string, rule: string) => void;
}) {
  const [tab, setTab] = useState(0);
  const [open, setOpen] = useState<boolean | null>(null);

  const groups = useMemo(
    () => groupIssues(result.issues, result.tables.map((entry) => entry.name)),
    [result.issues, result.tables],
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
    () => pendingGroups.filter((group) => targetOf(group) !== null),
    [pendingGroups],
  );
  const otherPending = useMemo(
    () => pendingGroups.filter((group) => targetOf(group) === null),
    [pendingGroups],
  );
  const actionable = errorGroups.concat(fixablePending);

  const errors = errorGroups.length;
  const fixable = fixablePending.filter(
    (group) => !(targetOf(group) === "alias" && !group.suggestion),
  ).length;
  const others = otherPending.length;

  const help = useMemo(() => {
    const map = new Map<string, string>();
    for (const entry of result.tables) {
      entry.columns.forEach((name, position) => {
        const text = entry.descriptions?.[position];
        if (text) map.set(`${entry.name}\u0000${name}`, text);
      });
    }
    return map;
  }, [result.tables]);

  const index = Math.min(tab, result.tables.length - 1);
  const table = result.tables[index];

  const options = useMemo(
    () =>
      result.tables.map((entry) => ({
        name: entry.name,
        rows: entry.rows.length,
        errors: result.issues.filter(
          (issue) => issue.table === entry.name && issue.severity === "error",
        ).length,
        emptyRequired: entry.rows.reduce(
          (total, row) =>
            total +
            row.reduce(
              (count, cell, cellIndex) =>
                count + (Boolean(entry.required[cellIndex]) && cell === "" ? 1 : 0),
              0,
            ),
          0,
        ),
      })),
    [result],
  );

  if (!table) {
    return (
      <div className="fade-in flex h-full flex-col gap-4">
        <Card className="flex min-h-0 flex-1 items-center justify-center text-gray-500">
          Sin tablas para mostrar.
        </Card>
        <div className="flex shrink-0 justify-end gap-2">
          <Button variant="secondary" onClick={onBack}>
            Atrás
          </Button>
          <Button onClick={onContinue}>Continuar</Button>
        </div>
      </div>
    );
  }

  const showDetails = open ?? errors > 0;
  const tone = errors > 0 ? "error" : fixable > 0 ? "pending" : "ok";
  const headline =
    errors > 0
      ? errors === 1
        ? "Hay 1 error que impide exportar"
        : `Hay ${errors} errores que impiden exportar`
      : fixable > 0
        ? fixable === 1
          ? "Falta 1 cosa que puedes completar"
          : `Faltan ${fixable} cosas que puedes completar`
        : "Todo listo para exportar";

  const status = {
    error: {
      box: "border-red-200 bg-red-50 text-red-900",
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
          <div className="max-h-56 overflow-y-auto border-t border-current/10 bg-white text-gray-800">
            {actionable.length > 0 ? (
              <ul className="divide-y divide-gray-100">
                {actionable.map((group) => {
                  const target = targetOf(group);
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
                    <li key={itemKey(group)} className="break-words">
                      {itemText(group)}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </div>
        ) : null}
      </div>

      <div className="flex min-h-9 shrink-0 flex-wrap items-center gap-2">
        <TableSelector tables={options} selected={index} onSelect={setTab} />
        {table.rows.length > SHOWN_ROWS ? (
          <span className="ml-auto shrink-0 text-xs text-gray-500">
            Se ven {SHOWN_ROWS} de {table.rows.length} filas
          </span>
        ) : null}
      </div>

      <div className="relative flex min-h-0 min-w-0 flex-1 gap-3">
        <TablePreview table={table} />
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
