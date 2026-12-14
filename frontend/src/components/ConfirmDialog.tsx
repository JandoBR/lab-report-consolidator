import { useEffect, useRef, useState } from "react";
import { AlertTriangle } from "lucide-react";

type Request = {
  message: string;
  okLabel: string;
  resolve: (confirmed: boolean) => void;
};

let show: ((request: Request) => void) | null = null;

/** Asks a yes/no question in the app's own dialog. `window.confirm` cannot be
 * used: in the app it is replaced by an asynchronous version that always
 * counts as "yes". */
export function askToConfirm(
  message: string,
  okLabel: string,
): Promise<boolean> {
  return new Promise((resolve) => {
    if (!show) {
      resolve(false);
      return;
    }
    show({ message, okLabel, resolve });
  });
}

/** Renders the dialog requested by `askToConfirm`. Mounted once in the app. */
export function ConfirmHost() {
  const [request, setRequest] = useState<Request | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    show = (next) =>
      setRequest((current) => {
        current?.resolve(false);
        return next;
      });
    return () => {
      show = null;
    };
  }, []);

  const close = (confirmed: boolean) => {
    request?.resolve(confirmed);
    setRequest(null);
  };

  useEffect(() => {
    if (!request) return;
    cancelRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        request.resolve(false);
        setRequest(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [request]);

  if (!request) return null;
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6"
      onClick={() => close(false)}
    >
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-title"
        aria-describedby="confirm-message"
        className="fade-in w-full max-w-xl rounded-2xl bg-white p-8 text-center shadow-2xl"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="mx-auto mb-4 flex h-16 w-16 items-center justify-center rounded-full bg-red-100 text-red-700">
          <AlertTriangle className="h-8 w-8" />
        </div>
        <h2 id="confirm-title" className="text-2xl font-bold text-gray-900">
          ¿Seguro?
        </h2>
        <p id="confirm-message" className="mt-2 text-lg text-gray-700">
          {request.message}
        </p>
        <div className="mt-6 flex flex-wrap justify-center gap-3">
          <button
            ref={cancelRef}
            type="button"
            onClick={() => close(false)}
            className="rounded-lg border border-gray-300 bg-white px-8 py-3 text-lg font-semibold text-gray-700 hover:bg-gray-100"
          >
            Cancelar
          </button>
          <button
            type="button"
            onClick={() => close(true)}
            className="rounded-lg bg-red-700 px-8 py-3 text-lg font-semibold text-white hover:bg-red-800"
          >
            {request.okLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
