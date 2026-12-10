// Chart types by id. Built-ins register here; plugins register at runtime
// as "plugin:<id>".

import { writable } from "svelte/store";
import { activitySeries } from "./activity-series";
import { activitySummary } from "./activity-summary";
import { distribution, meanMax } from "./curves";
import { kalmanCp } from "./kalman-cp";
import { capacityForecast, planLoad, predictionActual } from "./planner";
import { routeMap } from "./route-map";
import { segmentEfforts, segmentMap, segmentOverlay, segmentProgression } from "./segment";
import { activityTable, lapsTable, setsTable } from "./tables";
import { metricTrend, pmc, scatter, strengthProgress, weightTrend } from "./trends";
import { zoneHistory } from "./zone-history";
import type { PageTab } from "../state/context";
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
  kalmanCp,
  zoneHistory,
  metricTrend,
  scatter,
  weightTrend,
  strengthProgress,
  capacityForecast,
  predictionActual,
  planLoad,
  routeMap,
  segmentMap,
  segmentProgression,
  segmentEfforts,
  segmentOverlay,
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
export function chartsFor(tab: PageTab): AnyChart[] {
  if (tab === "segments") return [...charts.values()].filter((c) => c.scope === "segment");
  const scope = tab === "activities" ? "activity" : "overview";
  return [...charts.values()].filter((c) => c.scope === "both" || c.scope === scope);
}
