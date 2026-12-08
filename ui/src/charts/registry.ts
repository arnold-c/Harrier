// Chart types by id. Built-ins register here; plugins register at runtime
// as "plugin:<id>".

import { writable } from "svelte/store";
import { activitySeries } from "./activity-series";
import { activitySummary } from "./activity-summary";
import { distribution, meanMax } from "./curves";
import { routeMap } from "./route-map";
import { activityTable, lapsTable, setsTable } from "./tables";
import { metricTrend, pmc, scatter, strengthProgress, weightTrend } from "./trends";
import type { AnyChart } from "./types";

const builtins: AnyChart[] = [
  activitySeries,
  activitySummary,
  lapsTable,
  setsTable,
  activityTable,
  distribution,
  meanMax,
  pmc,
  metricTrend,
  scatter,
  weightTrend,
  strengthProgress,
  routeMap,
];

const charts = new Map<string, AnyChart>(builtins.map((c) => [c.id, c]));

/** Bumped when the set of chart types changes (plugins loaded). */
export const chartVersion = writable(0);

export function chartType(id: string): AnyChart | undefined {
  return charts.get(id);
}

export function registerChart(chart: AnyChart): void {
  charts.set(chart.id, chart);
  chartVersion.update((v) => v + 1);
}

export function unregisterChart(id: string): void {
  charts.delete(id);
  chartVersion.update((v) => v + 1);
}

/** Chart types usable on a tab. */
export function chartsFor(tab: "activities" | "overview"): AnyChart[] {
  const scope = tab === "activities" ? "activity" : "overview";
  return [...charts.values()].filter((c) => c.scope === "both" || c.scope === scope);
}
