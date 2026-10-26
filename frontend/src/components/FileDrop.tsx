import { FileText, FolderOpen, Upload } from "lucide-react";
import { Button } from "./ui";
import { cn } from "../lib/utils";

export function FileDrop({
  dragging,
  onPick,
}: {
  dragging: boolean;
  onPick: () => void;
}) {
  return (
    <div
      className={cn(
        "flex flex-col items-center justify-center gap-5 rounded-2xl border-2 border-dashed p-16 text-center transition-colors",
        dragging ? "border-blue-600 bg-blue-50" : "border-gray-300 bg-white",
      )}
    >
      <Upload className="h-16 w-16 text-blue-700" />
      <div>
        <p className="text-3xl font-semibold text-gray-800">
          Arrastra aquí los archivos PDF
        </p>
        <p className="mt-2 text-lg text-gray-500">o búscalos en tu computador</p>
      </div>
      <Button onClick={onPick} className="px-7 py-3 text-lg">
        <FolderOpen className="h-6 w-6" />
        Elegir archivos
      </Button>
    </div>
  );
}

export function FileRow({
  name,
  note,
  onRemove,
}: {
  name: string;
  /// Notice to the right of the name (e.g. "Ya estaba agregado").
  note?: string;
  onRemove: () => void;
}) {
  return (
    <li className="flex items-center justify-between gap-2 rounded-lg border border-gray-200 bg-white px-4 py-3">
      <span className="flex min-w-0 items-center gap-3 truncate text-base text-gray-800">
        <FileText className="h-5 w-5 shrink-0 text-red-600" />
        <span className="truncate">{name}</span>
        {note ? (
          <span className="shrink-0 rounded-full bg-amber-100 px-2 py-0.5 text-xs font-semibold text-amber-800">
            {note}
          </span>
        ) : null}
      </span>
      <button
        type="button"
        onClick={onRemove}
        className="shrink-0 rounded px-2 py-1 text-sm font-semibold text-gray-500 hover:bg-gray-100 hover:text-red-700"
      >
        Quitar
      </button>
    </li>
  );
}

export function basename(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}
