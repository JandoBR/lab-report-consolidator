import { AlertTriangle, CheckCircle2, ChevronRight, ExternalLink } from "lucide-react";
import { useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { basename } from "../../../../../frontend/src/components/FileDrop";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { cn } from "../../../../../frontend/src/lib/utils";
import { errorMessage } from "../../api";
import {
  ANLA_SUBTERRANEA_TITLE,
  type BuildResult,
  type Exported,
} from "../anla-subterranea-api";
import { groupIssues } from "../groupIssues";
import { PLAN_TITLE, type Plan } from "../plan-manejo-api";

type Topic = {
  title: string;
  files: { name: string; detail: string }[];
  warnings: string[];
};

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export default function Exportar({
  result,
  plan,
  dest,
  onDestChange,
  exporting,
  exported,
  onReview,
  onExport,
  onOpen,
  onReveal,
}: {
  result: BuildResult | null;
  plan: Plan | null;
  dest: string;
  onDestChange: (value: string) => void;
  exporting: boolean;
  exported: Exported | null;
  onReview: () => void;
  onExport: () => void;
  onOpen: (path: string) => void;
  onReveal: (path: string) => void;
}) {
  const [folderError, setFolderError] = useState("");
  const [collapsed, setCollapsed] = useState<string[]>([]);

  const errors = useMemo(
    () =>
      result
        ? groupIssues(result.issues, []).filter((group) => group.severity === "error").length
        : 0,
    [result],
  );
  const topics = useMemo<Topic[]>(() => {
    const list: Topic[] = [];
    if (result) {
      const { history } = result;
      list.push({
        title: ANLA_SUBTERRANEA_TITLE,
        files: [
          ...result.tables.map((table) => ({
            name: `${table.name}.xlsx`,
            detail: count(table.rows.length, "fila", "filas"),
          })),
          { name: "LEAME.txt", detail: "explica los datos vacíos" },
          ...(history.wells > 0
            ? [
                {
                  name: history.file,
                  detail: `${count(history.wells, "pozo", "pozos")}, ${count(history.samples, "muestra", "muestras")}`,
                },
              ]
            : []),
        ],
        warnings: history.warnings,
      });
    }
    if (plan) {
      list.push({
        title: PLAN_TITLE,
        files: [
          {
            name: plan.export_file,
            detail: `${count(plan.cards.length, "ficha", "fichas")}, ${count(plan.actions, "acción", "acciones")}`,
          },
        ],
        warnings: [],
      });
    }
    return list;
  }, [result, plan]);

  const saved = new Map((exported?.files ?? []).map((path) => [basename(path), path]));
  const failures = exported?.failures ?? [];
  const total = topics.reduce((sum, topic) => sum + topic.files.length, 0);

  const toggle = (title: string) =>
    setCollapsed((current) =>
      current.includes(title) ? current.filter((item) => item !== title) : [...current, title],
    );

  const changeFolder = async () => {
    try {
      const chosen = await open({ directory: true, title: "Carpeta donde guardar los archivos" });
      if (typeof chosen === "string") {
        onDestChange(chosen);
        setFolderError("");
      }
    } catch (e) {
      setFolderError(`No se pudo abrir el selector de carpetas: ${errorMessage(e)}`);
    }
  };

  return (
    <div className="fade-in mx-auto grid min-h-0 w-full max-w-6xl flex-1 grid-cols-[1fr_21rem] grid-rows-[minmax(0,1fr)] gap-5">
      <section className="flex min-h-0 min-w-0 flex-col">
        <h2 className="mb-3 shrink-0 text-lg font-bold text-gray-800">
          Archivos del informe ({total})
        </h2>
        <div className="min-h-0 flex-1 overflow-y-auto pr-1">
          {topics.map((topic) => {
            const isOpen = !collapsed.includes(topic.title);
            const failure = failures.find((item) => item.topic === topic.title);
            return (
              <div key={topic.title} className="mb-4">
                <button
                  type="button"
                  aria-expanded={isOpen}
                  onClick={() => toggle(topic.title)}
                  className="sticky top-0 z-10 flex w-full items-center gap-2 rounded-lg border border-gray-200 bg-white px-3 py-2.5 text-left text-base font-semibold text-gray-700 hover:bg-gray-100"
                >
                  <ChevronRight
                    className={cn(
                      "h-4 w-4 shrink-0 text-gray-400 transition-transform",
                      isOpen && "rotate-90",
                    )}
                  />
                  {topic.title}
                  {failure ? (
                    <span className="rounded bg-red-100 px-2 py-0.5 text-sm text-red-800">
                      No se exportó
                    </span>
                  ) : null}
                  <span className="ml-auto shrink-0 text-sm font-normal text-gray-500">
                    {count(topic.files.length, "archivo", "archivos")}
                  </span>
                </button>
                {isOpen ? (
                  <ul className="mt-1">
                    {topic.files.map((file) => {
                      const path = saved.get(file.name);
                      return (
                        <li
                          key={file.name}
                          className="flex min-h-12 items-center gap-3 border-b border-gray-200 px-3 py-1.5 text-base text-gray-800"
                        >
                          {path ? (
                            <>
                              <CheckCircle2 className="h-5 w-5 shrink-0 text-green-600" />
                              <button
                                type="button"
                                title="Mostrar en la carpeta"
                                onClick={() => onReveal(path)}
                                className="min-w-0 flex-1 break-all text-left text-green-700 underline hover:text-green-900"
                              >
                                {file.name}
                              </button>
                              <Button
                                variant="secondary"
                                className="shrink-0 px-3 py-1 text-sm"
                                onClick={() => onOpen(path)}
                              >
                                <ExternalLink className="h-4 w-4" />
                                Abrir
                              </Button>
                            </>
                          ) : (
                            <>
                              <span className="min-w-0 flex-1 break-all">{file.name}</span>
                              <span className="shrink-0 text-sm text-gray-500">{file.detail}</span>
                            </>
                          )}
                        </li>
                      );
                    })}
                  </ul>
                ) : null}
                {isOpen && topic.warnings.length > 0 ? (
                  <div className="mt-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                    <p className="font-semibold">Revisa estos informes para el histórico:</p>
                    <ul className="mt-1 list-disc space-y-1 pl-5">
                      {topic.warnings.map((warning, index) => (
                        <li key={index} className="break-words">
                          {warning}
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      </section>

      <div className="min-h-0 min-w-0 space-y-4 overflow-y-auto">
        <Card className="space-y-3 p-5">
          <div>
            <p className="text-sm font-semibold text-gray-500">Se guardan en</p>
            <p className="mt-1 text-base text-gray-800 [overflow-wrap:anywhere]">
              {dest || "Sin carpeta"}
            </p>
          </div>
          <Button variant="secondary" className="w-full" onClick={() => void changeFolder()}>
            Cambiar carpeta…
          </Button>
          {folderError ? <p className="text-sm text-red-700">{folderError}</p> : null}
          <Button
            className="w-full py-3 text-lg"
            onClick={onExport}
            disabled={dest.trim() === "" || exporting}
          >
            Exportar a Excel
          </Button>
          {dest.trim() === "" ? (
            <p className="text-sm text-gray-600">Elige la carpeta donde guardar los archivos</p>
          ) : null}
        </Card>

        {failures.map((failure) => (
          <div
            key={failure.topic}
            role="alert"
            className="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-red-800"
          >
            <p className="font-semibold">No se exportó: {failure.topic}</p>
            <p className="break-words">{failure.message}</p>
          </div>
        ))}
        {saved.size > 0 ? (
          <p
            role="status"
            className="flex items-center gap-2 rounded-lg border border-green-200 bg-green-50 px-4 py-3 font-semibold text-green-800"
          >
            <CheckCircle2 className="h-5 w-5 shrink-0" />
            {saved.size === 1 ? "Se guardó 1 archivo." : `Se guardaron ${saved.size} archivos.`}
          </p>
        ) : null}
        {errors > 0 ? (
          <div className="space-y-3 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-amber-900">
            <div className="flex items-start gap-3">
              <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-amber-600" />
              <p className="min-w-0">
                {ANLA_SUBTERRANEA_TITLE}: hay {count(errors, "dato", "datos")} por corregir. Puedes
                exportar de todos modos; en LEAME.txt queda la lista.
              </p>
            </div>
            <Button variant="secondary" className="px-3 py-1 text-sm" onClick={onReview}>
              Ver cuáles
            </Button>
          </div>
        ) : null}
      </div>
    </div>
  );
}
