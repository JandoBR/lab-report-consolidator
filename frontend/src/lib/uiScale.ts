import { loadSavedScale, saveScaleValue } from "./persist";

const BASE_PX = 16;

export const SCALE_OPTIONS = [
  { value: 1, label: "Normal" },
  { value: 1.15, label: "Grande" },
  { value: 1.3, label: "Muy grande" },
  { value: 1.5, label: "Máximo" },
];

function adaptiveDefault(): number {
  const width = window.screen?.width ?? 1920;
  if (width >= 2400) return 1.3;
  if (width >= 1700) return 1.15;
  return 1;
}

export function loadScale(): number {
  const value = loadSavedScale();
  if (SCALE_OPTIONS.some((option) => option.value === value)) return value!;
  return adaptiveDefault();
}

export function applyScale(scale: number): void {
  // Compensates for WebKitGTK reporting a devicePixelRatio lower than 1
  // on Wayland, which leaves the content tiny.
  let factor = scale;
  const raw = window.devicePixelRatio;
  const dpr = Number.isFinite(raw) && raw > 0 ? raw : 1;
  if (dpr < 0.95) {
    factor = scale / dpr;
  }
  document.documentElement.style.fontSize = `${BASE_PX * factor}px`;
}

export function saveScale(scale: number): void {
  saveScaleValue(scale);
}
