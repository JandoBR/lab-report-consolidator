import type { ReactNode } from "react";
import { cn } from "../../../frontend/src/lib/utils";
import type { DomainValue } from "./api";

export const input =
  "w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-base text-gray-800 focus:border-blue-600 focus:outline-none";

export const missingInput = "border-amber-400 bg-amber-50";

export function Field({
  label,
  hint,
  title,
  missing,
  children,
}: {
  label: string;
  hint?: string;
  title?: string;
  missing?: boolean;
  children: ReactNode;
}) {
  return (
    <label className="block" title={title}>
      <span className="mb-1 flex items-center gap-1.5 text-sm font-semibold text-gray-700">
        {label}
      </span>
      {children}
      {missing ? (
        <span className="mt-1 block text-xs font-semibold text-amber-700">Falta este dato</span>
      ) : null}
      {hint ? <span className="mt-1 block text-xs text-gray-500">{hint}</span> : null}
    </label>
  );
}

export function Select({
  value,
  onChange,
  values,
  placeholder = "— sin indicar —",
  className,
  disabled,
}: {
  value: string;
  onChange: (value: string) => void;
  values: DomainValue[];
  placeholder?: string;
  className?: string;
  disabled?: boolean;
}) {
  return (
    <select
      className={cn(input, disabled && "cursor-not-allowed bg-gray-100 text-gray-500", className)}
      value={value}
      disabled={disabled}
      onChange={(e) => onChange(e.target.value)}
    >
      <option value="">{placeholder}</option>
      {values.map((v) => (
        <option key={v.code} value={v.code}>
          {v.description}
        </option>
      ))}
    </select>
  );
}
