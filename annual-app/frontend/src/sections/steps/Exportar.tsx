import { ExternalLink } from "lucide-react";
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { errorMessage } from "../../api";
import type { BuildResult } from "../anla-subterranea-api";

const basename = (path: string) => path.split(/[\\/]/).pop() || path;

export default function Exportar({
  sectionTitle,
  result,
  reports,
  dest,
  onDestChange,
  exporting,
  saved,
  onExport,
  onOpen,
  onReveal,
}: {
  sectionTitle: string;
  result: BuildResult;
  reports: number;
  dest: string;
  onDestChange: (value: string) => void;
  exporting: boolean;
  saved: string[];
  onExport: () => void;
  onOpen: (path: string) => void;
  onReveal: (path: string) => void;
}) {
  const [folderError, setFolderError] = useState("");
  const { history } = result;

  const reason =
    reports === 0
      ? "Agrega al menos un informe"
      : result.errors > 0
        ? `Hay ${result.errors} ${result.errors === 1 ? "error" : "errores"} por corregir (ver el paso Revisar)`
        : dest.trim() === ""
          ? "Elige la carpeta donde guardar los archivos"
          : "";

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
    <div className="fade-in mx-auto max-w-2xl space-y-5">
      <Card>
        <h2 className="mb-3 text-lg font-bold text-gray-800">Archivos que se van a generar</h2>
        <section>
          <p className="mb-1 text-sm font-semibold text-gray-500">{sectionTitle}</p>
          <ul className="space-y-1 text-base text-gray-800">
            {result.tables.map((table) => (
              <li key={table.name} className="flex items-baseline justify-between gap-3">
                <span className="min-w-0 break-all">{table.name}.xlsx</span>
                <span className="shrink-0 text-sm text-gray-500">
                  {table.rows.length} {table.rows.length === 1 ? "fila" : "filas"}
                </span>
              </li>
            ))}
            <li className="flex items-baseline justify-between gap-3">
              <span>LEAME.txt</span>
              <span className="shrink-0 text-sm text-gray-500">explica los datos vacíos</span>
            </li>
          </ul>
        </section>
        {history.wells > 0 || history.warnings.length > 0 ? (
          <section className="mt-4">
            <p className="mb-1 text-sm font-semibold text-gray-500">Histórico por pozo</p>
            {history.wells > 0 ? (
              <>
                <p className="flex items-baseline justify-between gap-3 text-base text-gray-800">
                  <span className="min-w-0 break-all">{history.file}</span>
                  <span className="shrink-0 text-sm text-gray-500">
                    {history.wells} {history.wells === 1 ? "pozo" : "pozos"}, {history.samples}{" "}
                    {history.samples === 1 ? "muestra" : "muestras"}
                  </span>
                </p>
                <p className="mt-1 text-sm text-gray-600">
                  Todos los resultados por año y trimestre, con los índices ICOMO, ICOSUS y BC WQI.
                </p>
              </>
            ) : null}
            {history.warnings.length > 0 ? (
              <div className="mt-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                <p className="font-semibold">Revisa estos informes para el histórico:</p>
                <ul className="mt-1 list-disc space-y-1 pl-5">
                  {history.warnings.map((warning, index) => (
                    <li key={index} className="break-words">
                      {warning}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </section>
        ) : null}
        <div className="mt-4 border-t border-gray-100 pt-4">
          <p className="mb-1 text-sm font-semibold text-gray-500">Se guardan en</p>
          <div className="flex items-center gap-2">
            <p className="min-w-0 flex-1 break-all text-base text-gray-800">{dest || "Sin carpeta"}</p>
            <Button variant="secondary" className="shrink-0" onClick={() => void changeFolder()}>
              Cambiar carpeta…
            </Button>
          </div>
          {folderError ? <p className="mt-2 text-sm text-red-700">{folderError}</p> : null}
        </div>
      </Card>

      <div className="space-y-2">
        <Button
          className="w-full py-3 text-lg"
          onClick={onExport}
          disabled={reason !== "" || exporting}
        >
          Exportar a Excel
        </Button>
        {reason ? <p className="text-sm text-gray-600">{reason}</p> : null}
      </div>

      {saved.length > 0 ? (
        <div className="space-y-2 text-green-700">
          <p>Guardado en:</p>
          {saved.map((file) => (
            <div key={file} className="flex items-center gap-2">
              <button
                type="button"
                className="min-w-0 flex-1 truncate text-left underline hover:text-green-900"
                title="Mostrar en la carpeta"
                onClick={() => onReveal(file)}
              >
                {basename(file)}
              </button>
              <Button variant="secondary" className="shrink-0" onClick={() => onOpen(file)}>
                <ExternalLink className="h-4 w-4" />
                Abrir
              </Button>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}
