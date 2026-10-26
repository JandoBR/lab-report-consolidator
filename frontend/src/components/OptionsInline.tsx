import { useState } from "react";
import type { SettingsField, SettingsValue, SettingsValues } from "../lib/types";
import { Toggle } from "./ui";

export function OptionsInline({
  fields,
  values,
  onChange,
  applying,
}: {
  fields: SettingsField[];
  values: SettingsValues;
  onChange: (name: string, value: SettingsValue) => void;
  applying: boolean;
}) {
  const [showAdvanced, setShowAdvanced] = useState(false);
  const basic = fields.filter((field) => !field.advanced);
  const advanced = fields.filter((field) => field.advanced);
  const activeLabels = basic
    .filter((field) => Boolean(values[field.name]))
    .map((field) => field.label);

  return (
    <details className="rounded-xl border border-gray-200 bg-white">
      <summary className="flex cursor-pointer list-none items-center gap-3 px-5 py-3 marker:hidden [&::-webkit-details-marker]:hidden">
        <span className="shrink-0 text-sm font-semibold text-gray-800">
          Ajustes de extracción
        </span>
        <span className="min-w-0 flex-1 truncate text-sm text-gray-500">
          {activeLabels.join(" · ") || "Sin opciones activas"}
        </span>
        {applying ? (
          <span className="shrink-0 text-sm font-medium text-blue-700">
            Aplicando…
          </span>
        ) : null}
        <span className="shrink-0 text-sm font-semibold text-blue-700">
          Cambiar ▾
        </span>
      </summary>
      <div className="border-t border-gray-100 px-5 py-3">
        <div className="flex flex-wrap items-center gap-x-8 gap-y-1">
          {basic.map((field) => (
            <InlineBool
              key={field.name}
              field={field}
              value={values[field.name]}
              onChange={onChange}
            />
          ))}
          <button
            type="button"
            onClick={() => setShowAdvanced((value) => !value)}
            className="ml-auto text-sm font-semibold text-blue-700 hover:underline"
          >
            {showAdvanced ? "Ocultar opciones" : "Más opciones"}
          </button>
        </div>

        {showAdvanced ? (
          <div className="mt-3 grid grid-cols-1 gap-x-8 gap-y-2 border-t border-gray-100 pt-3 sm:grid-cols-2 lg:grid-cols-3">
            {advanced.map((field) => (
              <Field
                key={field.name}
                field={field}
                value={values[field.name]}
                onChange={onChange}
              />
            ))}
          </div>
        ) : null}
      </div>
    </details>
  );
}

function InlineBool({
  field,
  value,
  onChange,
}: {
  field: SettingsField;
  value: SettingsValue | undefined;
  onChange: (name: string, value: SettingsValue) => void;
}) {
  return (
    <label className="flex cursor-pointer items-center gap-2 py-1" title={field.help}>
      <input
        type="checkbox"
        checked={Boolean(value)}
        onChange={(event) => onChange(field.name, event.target.checked)}
        className="h-5 w-5 accent-blue-700"
      />
      <span className="text-base text-gray-800">{field.label}</span>
    </label>
  );
}

function Field({
  field,
  value,
  onChange,
}: {
  field: SettingsField;
  value: SettingsValue | undefined;
  onChange: (name: string, value: SettingsValue) => void;
}) {
  if (field.type === "bool") {
    return (
      <Toggle
        label={field.label}
        help={field.help}
        checked={Boolean(value)}
        onChange={(next) => onChange(field.name, next)}
      />
    );
  }
  if (field.type === "choice") {
    return (
      <label className="block py-2">
        <span className="block text-base text-gray-800">{field.label}</span>
        <span className="mb-1 block text-sm text-gray-500">{field.help}</span>
        <select
          value={String(value ?? "")}
          onChange={(event) => onChange(field.name, event.target.value)}
          className="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-base"
        >
          {(field.choices ?? []).map((choice) => (
            <option key={choice} value={choice}>
              {choice}
            </option>
          ))}
        </select>
      </label>
    );
  }
  return (
    <label className="block py-2">
      <span className="block text-base text-gray-800">{field.label}</span>
      <span className="mb-1 block text-sm text-gray-500">{field.help}</span>
      <input
        type="number"
        value={Number(value ?? 0)}
        min={1}
        onChange={(event) => onChange(field.name, Number(event.target.value))}
        className="w-28 rounded-lg border border-gray-300 bg-white px-3 py-2 text-base"
      />
    </label>
  );
}
