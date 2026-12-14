import { ExternalLink } from "lucide-react";
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Button, Card } from "../../../../../frontend/src/components/ui";
import { errorMessage } from "../../api";
import type { BuildResult } from "../anla-subterranea-api";

const FILES = [
  { name: "PuntoMuestreoAguaSubter.xlsx", table: "PuntoMuestreoAguaSubter" },
  { name: "MuestreoFisicoquimSubterTB.xlsx", table: "MuestreoFisicoquimSubterTB" },
  { name: "ParamFisicoquimSubterTB.xlsx", table: "ParamFisicoquimSubterTB" },
];

export default function Exportar({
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

  const rowsOf = (table: string) =>
    result.tables.find((entry) => entry.name === table)?.rows.length ?? 0;

  const reason =
    reports === 0
      ? "Agrega al menos un informe"
      : result.errors > 0
        ? `Hay ${result.errors} ${result.errors === 1 ? "error" : "errores"} por corregir (ver el paso Revisar)`
        : dest.trim() === ""
          ? "Escribe la carpeta donde guardar los archivos"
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
        <h2 className="mb-3 text-lg font-bold text-gray-800">¿Qué se va a generar?</h2>
        <ul className="space-y-2 text-base text-gray-800">
          {FILES.map((file) => (
            <li key={file.name} className="flex items-baseline justify-between gap-3">
              <span className="min-w-0 break-all">{file.name}</span>
              <span className="shrink-0 text-sm text-gray-500">
                {rowsOf(file.table)} {rowsOf(file.table) === 1 ? "fila" : "filas"}
              </span>
            </li>
          ))}
          <li className="flex items-baseline justify-between gap-3">
            <span>LEAME.txt</span>
            <span className="shrink-0 text-sm text-gray-500">explica los campos vacíos</span>
          </li>
        </ul>
      </Card>

      <Card>
        <h2 className="mb-3 text-lg font-bold text-gray-800">¿Dónde se guarda?</h2>
        <div className="flex items-start gap-2">
          <input
            value={dest}
            onChange={(event) => onDestChange(event.target.value)}
            spellCheck={false}
            aria-label="Carpeta donde guardar los archivos"
            className="min-w-0 flex-1 rounded-lg border border-gray-300 bg-gray-50 px-3 py-2 text-base text-gray-800 focus:border-blue-600 focus:outline-none"
          />
          <Button variant="secondary" className="shrink-0" onClick={() => void changeFolder()}>
            Cambiar carpeta…
          </Button>
        </div>
        {folderError ? <p className="mt-2 text-sm text-red-700">{folderError}</p> : null}
      </Card>

      <div className="space-y-2">
        <Button
          className="w-full py-3 text-lg"
          onClick={onExport}
          disabled={reason !== "" || exporting}
        >
          Exportar tablas ANLA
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
                className="min-w-0 truncate text-left underline hover:text-green-900"
                title="Mostrar en la carpeta"
                onClick={() => onReveal(file)}
              >
                {file}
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
