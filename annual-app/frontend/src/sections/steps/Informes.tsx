import { Button, Card } from "../../../../../frontend/src/components/ui";
import { FileDrop, FileRow } from "../../../../../frontend/src/components/FileDrop";
import type { FileError, ReportView } from "../anla-subterranea-api";

function Problems({
  problems,
  onDismiss,
  className,
}: {
  problems: FileError[];
  onDismiss: (file: string) => void;
  className?: string;
}) {
  return (
    <ul className={className}>
      {problems.map((problem) => (
        <li key={problem.file} className="flex items-start justify-between gap-2">
          <span className="min-w-0 break-words">{problem.message}</span>
          <button
            type="button"
            onClick={() => onDismiss(problem.file)}
            className="shrink-0 rounded px-2 py-0.5 text-xs font-semibold text-red-800 hover:bg-red-100"
          >
            Descartar
          </button>
        </li>
      ))}
    </ul>
  );
}

export default function Informes({
  sectionTitle,
  reports,
  problems,
  dragging,
  onPick,
  onRemove,
  onClear,
  onDismiss,
  onContinue,
}: {
  sectionTitle: string;
  reports: ReportView[];
  problems: FileError[];
  dragging: boolean;
  onPick: () => void;
  onRemove: (id: number) => void;
  onClear: () => void;
  onDismiss: (file: string) => void;
  onContinue: () => void;
}) {
  const has = reports.length > 0;

  return (
    <div
      className={`fade-in mx-auto w-full space-y-5 ${has ? "max-w-6xl" : "max-w-2xl"}`}
    >
      <h2 className={`text-2xl font-bold text-gray-800 ${has ? "" : "text-center"}`}>
        Agrega los informes del año
      </h2>

      {has ? (
        <div className="grid w-full gap-5 md:grid-cols-2 md:items-start">
          <div className="min-w-0">
            <FileDrop dragging={dragging} onPick={onPick} />
          </div>
          <Card className="min-w-0 p-4">
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <p className="text-lg font-semibold text-gray-800">
                {sectionTitle} · {reports.length} {reports.length === 1 ? "informe" : "informes"}
              </p>
              <Button
                variant="danger"
                className="px-3 py-1.5 text-sm"
                onClick={onClear}
              >
                Quitar todos
              </Button>
            </div>
            <ul className="max-h-[30rem] space-y-2 overflow-y-auto pr-1">
              {reports.map((report) => (
                <FileRow
                  key={report.id}
                  name={`${report.sample_id} · ${report.client_ref}`}
                  note={report.sample_date}
                  onRemove={() => onRemove(report.id)}
                />
              ))}
            </ul>
            {problems.length > 0 ? (
              <Problems
                problems={problems}
                onDismiss={onDismiss}
                className="mt-3 space-y-1 border-t border-gray-100 pt-2 text-sm text-red-700"
              />
            ) : null}
          </Card>
        </div>
      ) : (
        <div className="mx-auto w-full max-w-2xl">
          <FileDrop dragging={dragging} onPick={onPick} />
        </div>
      )}

      {!has && problems.length > 0 ? (
        <Problems
          problems={problems}
          onDismiss={onDismiss}
          className="space-y-1 rounded-lg border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-700"
        />
      ) : null}

      <div className={has ? "flex justify-end" : "flex justify-center"}>
        <Button onClick={onContinue} disabled={!has}>
          Continuar
        </Button>
      </div>
    </div>
  );
}
