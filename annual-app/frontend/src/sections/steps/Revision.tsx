import { useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronRight, X } from "lucide-react";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { DataTable } from "../../../../../frontend/src/components/DataTable";
import { cn } from "../../../../../frontend/src/lib/utils";
import { TableSelector } from "../../TableSelector";
import type { BuildResult, TableView } from "../anla-subterranea-api";
import { groupIssues, groupText, type IssueGroup } from "../groupIssues";

const SHOWN_ROWS = 200;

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
      <div className="min-h-0 min-w-0 flex-1">
        <DataTable
          columns={columns}
          rows={rows}
          headerTitle={(index) => table.descriptions?.[index] || undefined}
          headerSuffix={(index) =>
            required(index) ? (
              <span className="text-red-600" title="Obligatorio">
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
  );
}

function GroupRow({ group, description }: { group: IssueGroup; description?: string }) {
  const [open, setOpen] = useState(false);
  const files = group.files;
  const listed = open ? files.slice(0, 8) : [];
  const rest = files.length - listed.length;
  const counter =
    files.length > 1
      ? `en ${files.length} informes`
      : group.count > 1
        ? `× ${group.count}`
        : null;

  return (
    <div className="flex items-start gap-1.5">
      <button
        type="button"
        onClick={() => setOpen((value) => !value)}
        aria-expanded={open}
        disabled={files.length === 0}
        title={
          files.length === 0
            ? undefined
            : open
              ? "Ocultar los informes"
              : "Ver los informes"
        }
        className={cn(
          "mt-0.5 shrink-0 rounded p-0.5 text-gray-400 hover:bg-gray-100 hover:text-gray-700",
          files.length === 0 && "invisible",
        )}
      >
        {open ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
      </button>
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline gap-2">
          <p className="min-w-0 break-words text-sm text-gray-800">
            {group.field ? (
              <span
                className="font-semibold text-gray-900"
                title={[group.field, description].filter(Boolean).join(" · ")}
              >
                {group.label}{" "}
              </span>
            ) : null}
            {groupText(group)}
          </p>
          {counter ? (
            <span className="shrink-0 text-xs tabular-nums text-gray-400">{counter}</span>
          ) : null}
        </div>
        {open && listed.length > 0 ? (
          <ul className="mt-1 space-y-0.5 text-xs text-gray-500">
            {listed.map((file) => (
              <li key={file} className="break-all">
                {file}
              </li>
            ))}
            {rest > 0 ? <li>y {rest} más</li> : null}
          </ul>
        ) : null}
      </div>
    </div>
  );
}

function IssueList({ groups, help }: { groups: IssueGroup[]; help: Map<string, string> }) {
  return (
    <ul className="py-1">
      {groups.map((group) => (
        <li
          key={`${group.severity}\u0000${group.table}\u0000${group.field}\u0000${group.message}\u0000${group.count}`}
          className={cn(
            "border-l-2 px-3 py-2",
            group.severity === "error" ? "border-red-500" : "border-amber-500",
          )}
        >
          <GroupRow group={group} description={help.get(`${group.table}\u0000${group.field}`)} />
        </li>
      ))}
    </ul>
  );
}

function IssuePanel({
  groups,
  help,
  onClose,
}: {
  groups: IssueGroup[];
  help: Map<string, string>;
  onClose: () => void;
}) {
  const errors = groups.filter((group) => group.severity === "error");
  const pending = groups.filter((group) => group.severity === "pending");
  return (
    <aside
      aria-label="Qué corregir"
      className="absolute inset-y-0 right-0 z-20 flex w-[26rem] max-w-[90vw] flex-col overflow-hidden rounded-lg border border-gray-200 bg-white shadow-xl"
    >
      <button
        type="button"
        onClick={onClose}
        title="Cerrar la lista"
        aria-label="Cerrar la lista"
        className="absolute right-1.5 top-1.5 z-10 rounded p-1 text-gray-400 hover:bg-gray-100 hover:text-gray-700"
      >
        <X className="h-4 w-4" />
      </button>
      <div className="min-h-0 flex-1 overflow-y-auto pb-1">
        {groups.length === 0 ? (
          <p className="px-3 py-4 text-sm text-gray-500">Nada por corregir.</p>
        ) : null}
        {errors.length > 0 ? (
          <div className="border-t border-gray-100 pt-1 first:border-t-0">
            <div className="flex items-center gap-2 px-3 pb-1 pr-10">
              <span className="text-xs font-semibold text-gray-600">
                Qué corregir
              </span>
              <span className="rounded bg-gray-100 px-1.5 py-0.5 text-xs font-semibold tabular-nums text-gray-600">
                {errors.length}
              </span>
            </div>
            <IssueList groups={errors} help={help} />
          </div>
        ) : null}
        {pending.length > 0 ? (
          <div className="border-t border-gray-100 pt-1 first:border-t-0">
            <div className="flex items-center gap-2 px-3 pb-1 pr-10">
              <span className="text-xs font-semibold text-gray-600">
                Qué falta
              </span>
              <span className="rounded bg-gray-100 px-1.5 py-0.5 text-xs font-semibold tabular-nums text-gray-600">
                {pending.length}
              </span>
            </div>
            <IssueList groups={pending} help={help} />
          </div>
        ) : null}
      </div>
    </aside>
  );
}

export default function Revision({
  result,
  onBack,
  onContinue,
}: {
  result: BuildResult;
  onBack: () => void;
  onContinue: () => void;
}) {
  const [tab, setTab] = useState(0);
  const [panel, setPanel] = useState(false);

  const groups = useMemo(
    () => groupIssues(result.issues, result.tables.map((entry) => entry.name)),
    [result.issues, result.tables],
  );
  const errors = groups.filter((group) => group.severity === "error").length;
  const pending = groups.length - errors;

  useEffect(() => {
    if (!panel) return;
    const keys = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") setPanel(false);
    };
    document.addEventListener("keydown", keys);
    return () => document.removeEventListener("keydown", keys);
  }, [panel]);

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

  const notice =
    errors > 0
      ? {
          tone: "error" as const,
          text: `Hay ${errors} ${errors === 1 ? "error" : "errores"} que impiden exportar`,
          action: "Ver errores",
        }
      : pending > 0
        ? {
            tone: "pending" as const,
            text:
              pending === 1
                ? "Se puede exportar. Queda 1 campo vacío que los informes no traen."
                : `Se puede exportar. Quedan ${pending} campos vacíos que los informes no traen.`,
            action: "Ver cuáles",
          }
        : {
            tone: "ok" as const,
            text: "Todo listo para exportar.",
            action: null,
          };

  const tone = {
    error: {
      box: "border-red-200 bg-red-50 text-red-900",
      action: "border-red-300 bg-white text-red-800 hover:bg-red-100",
    },
    pending: {
      box: "border-amber-200 bg-amber-50 text-amber-900",
      action: "border-amber-300 bg-white text-amber-900 hover:bg-amber-100",
    },
    ok: { box: "border-green-200 bg-green-50 text-green-900", action: "" },
  }[notice.tone];

  return (
    <div className="fade-in flex h-full min-h-0 flex-col gap-2">
      <div
        className={cn(
          "flex h-11 shrink-0 items-center gap-3 rounded-lg border px-4 text-sm font-semibold",
          tone.box,
        )}
      >
        <span className="min-w-0 truncate">{notice.text}</span>
        {notice.action ? (
          <button
            type="button"
            onClick={() => setPanel(true)}
            className={cn(
              "ml-auto shrink-0 rounded-md border px-2.5 py-1 text-xs font-semibold",
              tone.action,
            )}
          >
            {notice.action}
          </button>
        ) : null}
      </div>

      <div className="flex h-9 shrink-0 items-center gap-2">
        <TableSelector tables={options} selected={index} onSelect={setTab} />
        {table.rows.length > SHOWN_ROWS ? (
          <span className="ml-auto shrink-0 text-xs text-gray-400">
            Vista previa de {SHOWN_ROWS} de {table.rows.length} filas; al exportar van todas.
          </span>
        ) : null}
      </div>

      <div className="relative flex min-h-0 min-w-0 flex-1 gap-3">
        <TablePreview table={table} />
        {panel ? (
          <IssuePanel groups={groups} help={help} onClose={() => setPanel(false)} />
        ) : null}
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
