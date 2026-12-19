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

const basename = (path: string) => path.split(/[\\/]/).pop() || path;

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
          <p className="min-w-0 flex-1 break-all rounded-lg border border-gray-200 bg-gray-50 px-3 py-2 text-base text-gray-700">
            {dest || "Sin carpeta"}
          </p>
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
        <div className="space-y-3 rounded-xl border border-green-200 bg-green-50 p-5">
          <p className="text-lg font-bold text-green-900">
            {saved.length === 1
              ? "Listo: se guardó 1 archivo."
              : `Listo: se guardaron ${saved.length} archivos.`}
          </p>
          <p className="break-all text-sm text-gray-600">{dest}</p>
          <Button className="w-full py-3 text-lg" onClick={() => onReveal(saved[0])}>
            Abrir la carpeta
          </Button>
          <ul className="space-y-2 border-t border-green-200 pt-3">
            {saved.map((file) => (
              <li key={file} className="flex items-center gap-2">
                <span className="min-w-0 flex-1 break-all text-sm text-gray-800">
                  {basename(file)}
                </span>
                <Button
                  variant="secondary"
                  className="shrink-0 px-3 py-1.5 text-sm"
                  onClick={() => onOpen(file)}
                >
                  <ExternalLink className="h-4 w-4" />
                  Abrir
                </Button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
