// Display settings:
// - zoom scales the whole webview (text, charts and tiles together), saved
//   as `ui_zoom`;
// - text size scales only text, through the `--font-scale` CSS variable,
//   saved as `ui_font_scale`;
// - units, metric or imperial, saved as `units`, with overrides for
//   sports and sub-sports saved as `units_overrides` (see units.ts);
// - how each sport's speed reads, as speed or pace, saved as
//   `speed_display` (see pace.ts).

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { get, writable } from "svelte/store";
import { api, inTauri } from "../api/client";
import type { Sport } from "../api/bindings";
import { bumpData, unitPrefs } from "../state/context";
import type { Units } from "./format";
import { parseSpeedOverrides, speedOverrides, withSpeedOverride } from "./pace";
import type { SpeedShow } from "./pace";
import { isUnits, parseOverrides, withOverride } from "./units";

export const ZOOM_STEPS = [0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];
export const FONT_STEPS = [0.85, 0.9, 1, 1.1, 1.2, 1.35, 1.5, 1.75];

export const zoom = writable(1);
export const fontScale = writable(1);

/** The step nearest `v`, so stored values always land on a step. */
export function nearestStep(v: number, steps: number[] = ZOOM_STEPS): number {
  return steps.reduce((best, s) => (Math.abs(s - v) < Math.abs(best - v) ? s : best), 1);
}

/** The step `by` steps away from `v`, clamped to the range. */
export function stepFrom(v: number, by: number, steps: number[] = ZOOM_STEPS): number {
  const i = steps.indexOf(nearestStep(v, steps));
  return steps[Math.min(steps.length - 1, Math.max(0, i + by))];
}

export async function setZoom(z: number, save = true): Promise<void> {
  const step = nearestStep(z, ZOOM_STEPS);
  zoom.set(step);
  if (!inTauri()) return;
  await getCurrentWebview().setZoom(step);
  if (save) await api.settingsSet("ui_zoom", step);
}

export async function setFontScale(s: number, save = true): Promise<void> {
  const step = nearestStep(s, FONT_STEPS);
  fontScale.set(step);
  document.documentElement.style.setProperty("--font-scale", String(step));
  if (save && inTauri()) await api.settingsSet("ui_font_scale", step);
}

/** Sets the general units, used wherever no override applies. */
export async function setUnits(u: Units): Promise<void> {
  unitPrefs.update((p) => ({ ...p, general: u }));
  if (inTauri()) await api.settingsSet("units", u);
}

/** Sets or, with `null`, removes the units of a sport or one of its sub-sports. */
export async function setUnitOverride(sport: Sport, subSport: string | null, u: Units | null): Promise<void> {
  const overrides = withOverride(get(unitPrefs).overrides, sport, subSport, u);
  unitPrefs.update((p) => ({ ...p, overrides }));
  if (inTauri()) await api.settingsSet("units_overrides", overrides);
}

/**
 * Sets or, with `null`, removes how a sport (by its key, built-in or the
 * user's own) or one of its sub-sports reads speed. Charts draw again.
 */
export async function setSpeedOverride(sport: string, subSport: string | null, show: SpeedShow | null): Promise<void> {
  const list = withSpeedOverride(get(speedOverrides), sport, subSport, show);
  speedOverrides.set(list);
  bumpData();
  if (inTauri()) await api.settingsSet("speed_display", list);
}

export async function restoreUnits(): Promise<void> {
  const [general, overrides, speeds] = await Promise.all([
    api.settingsGet("units"),
    api.settingsGet("units_overrides"),
    api.settingsGet("speed_display"),
  ]);
  unitPrefs.update((p) => ({ general: isUnits(general) ? general : p.general, overrides: parseOverrides(overrides) }));
  speedOverrides.set(parseSpeedOverrides(speeds));
}

export async function restoreDisplay(): Promise<void> {
  const [z, f] = await Promise.all([api.settingsGet("ui_zoom"), api.settingsGet("ui_font_scale")]);
  if (typeof z === "number" && z !== 1) await setZoom(z, false);
  if (typeof f === "number" && f !== 1) await setFontScale(f, false);
}

/** The current text scale, for code that sizes things in pixels. */
export function currentFontScale(): number {
  if (typeof getComputedStyle === "undefined") return 1;
  const v = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--font-scale"));
  return Number.isFinite(v) && v > 0 ? v : 1;
}
