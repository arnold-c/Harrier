// Interface size: zooms the whole webview, so text, charts and tiles scale
// together. Saved as the `ui_zoom` setting.

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { writable } from "svelte/store";
import { api, inTauri } from "../api/client";

export const ZOOM_STEPS = [0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

export const zoom = writable(1);

/** The step nearest `z`, so stored values always land on a step. */
export function nearestStep(z: number): number {
  return ZOOM_STEPS.reduce((best, s) => (Math.abs(s - z) < Math.abs(best - z) ? s : best), 1);
}

/** The step `by` steps away from `z`, clamped to the range. */
export function stepFrom(z: number, by: number): number {
  const i = ZOOM_STEPS.indexOf(nearestStep(z));
  return ZOOM_STEPS[Math.min(ZOOM_STEPS.length - 1, Math.max(0, i + by))];
}

export async function setZoom(z: number, save = true): Promise<void> {
  const step = nearestStep(z);
  zoom.set(step);
  if (!inTauri()) return;
  await getCurrentWebview().setZoom(step);
  if (save) await api.settingsSet("ui_zoom", step);
}

export async function restoreZoom(): Promise<void> {
  const saved = await api.settingsGet("ui_zoom");
  if (typeof saved === "number" && saved !== 1) await setZoom(saved, false);
}
