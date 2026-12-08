// The metric catalogue (built-in and custom), loaded once and refreshed
// when custom metrics change.

import { get, writable } from "svelte/store";
import type { MetricInfo, Unit } from "../api/bindings";

export const metricInfos = writable<MetricInfo[]>([]);

export function unitOf(key: string): Unit {
  if (key === "duration" || key === "moving_time") return "seconds";
  if (key === "distance") return "metres";
  return get(metricInfos).find((m) => m.key === key)?.unit ?? "score";
}

export function nameOf(key: string): string {
  return get(metricInfos).find((m) => m.key === key)?.name ?? key;
}
