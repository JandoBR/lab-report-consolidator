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
        {missing ? <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-amber-500" /> : null}
      </span>
      {children}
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
}: {
  value: string;
  onChange: (value: string) => void;
  values: DomainValue[];
  placeholder?: string;
  className?: string;
}) {
  return (
    <select className={cn(input, className)} value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">{placeholder}</option>
      {values.map((v) => (
        <option key={v.code} value={v.code}>
          {v.description}
        </option>
      ))}
    </select>
  );
}
