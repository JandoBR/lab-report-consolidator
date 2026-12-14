/// Longer values wrap inside a fixed-width box instead of stretching the table.
const LONG_CELL = 60;

export function wrapsCell(value: string): boolean {
  return value.length > LONG_CELL;
}

export function CellText({ value }: { value: string }) {
  if (!wrapsCell(value)) return value;
  return <div className="w-96 whitespace-pre-line break-words">{value}</div>;
}
