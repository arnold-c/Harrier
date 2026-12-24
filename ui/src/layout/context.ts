// Builds the ChartContext handed to every tile from the shared stores.

import { get } from "svelte/store";
import { api, inTauri, resolve } from "../api/client";
import { createClock } from "../lib/clock";
import { thresholdProposal } from "../app/athlete";
import { unitsFor } from "../lib/units";
import type { ActivityPatch, XAxis } from "../api/client";
import { withDraft } from "../lib/data-edit";
import type { ActivityInfo, ChartContext, HostActions, SegmentScope } from "../charts/types";
import {
  activityDetail,
  bumpData,
  chooseRanges,
  chosenRanges,
  draftActivity,
  effortChoice,
  hover,
  hoverMarks,
  hoverRange,
  selectedActivity,
  selection,
  tab,
  theme,
  unitPrefs,
  xAxis,
  zoomRange,
} from "../state/context";

export type ContextScope = {
  activity: ActivityInfo | null;
  range: { from: string; to: string } | null;
  season: number | null;
  segment?: SegmentScope | null;
};

export function openActivity(id: number): void {
  selectedActivity.set(id);
  tab.set("activities");
}

/** Patch fields the activity list shows or filters by, so it reloads when they change. */
const LISTED: (keyof ActivityPatch)[] = [
  "name",
  "sport",
  "sub_sport",
  "is_test",
  "rpe",
  "weight_kg",
  "workout_zone",
  "workout_code",
  "keywords",
  "notes_md",
];

/** Writes for built-in charts on the activity page. */
export function activityActions(id: number): HostActions {
  const reload = async () => {
    activityDetail.set(await api.getActivity(id));
  };
  return {
    detail: activityDetail,
    async updateActivity(patch: ActivityPatch) {
      await api.updateActivity(id, patch);
      await reload();
      if (LISTED.some((k) => patch[k] !== undefined)) bumpData();
    },
    workoutCodes: () => api.workoutCodes(),
    proposeThresholds: (p) => thresholdProposal.set(p),
    rangeStats: (startS, endS) => api.rangeStats(id, startS, endS),
    async addTestIntervalRange(startS, endS) {
      const t = await api.testIntervalAddRange(id, startS, endS);
      await reload();
      return t;
    },
    async addTestIntervalLap(lap) {
      const t = await api.testIntervalAddLap(id, lap);
      await reload();
      return t;
    },
    async deleteTestInterval(intervalId) {
      await api.testIntervalDelete(intervalId);
      await reload();
    },
  };
}

/**
 * A tile's context: the page's, with `saveConfig` keeping the tile's own
 * settings. Copies property descriptors, so getters such as `theme` are
 * still read when used.
 */
export function withSaveConfig(ctx: ChartContext, save: (config: Record<string, unknown>) => void): ChartContext {
  const out = Object.defineProperties({}, Object.getOwnPropertyDescriptors(ctx)) as ChartContext;
  out.saveConfig = save;
  return out;
}

export function makeContext(scope: ContextScope, opts: { builtin: boolean } = { builtin: true }): ChartContext {
  const prefs = get(unitPrefs);
  const page = scope.activity ?? scope.segment;
  return {
    units: unitsFor(prefs, page?.sport, page?.sub_sport),
    unitsFor: (sport, subSport) => unitsFor(prefs, sport, subSport),
    // Read when a chart mounts; tiles remount when the colour theme changes.
    get theme() {
      return get(theme);
    },
    xAxis: get(xAxis),
    hover,
    selection,
    setHover: (x) => hover.set(x),
    // A range of one's own is no longer the chosen laps.
    setSelection: (r) => {
      chosenRanges.set([]);
      selection.set(r);
    },
    chosen: chosenRanges,
    choose: chooseRanges,
    // The selection and zoom are in x-axis units, so they clear (state/context.ts).
    setXAxis: (m: XAxis) => xAxis.set(m),
    zoom: zoomRange,
    hoverMarks,
    setHoverMarks: (xs) => hoverMarks.set(xs),
    hoverRange,
    setHoverRange: (r) => hoverRange.set(r),
    setZoom: (r) => zoomRange.set(r),
    openActivity,
    activity: scope.activity,
    segment: scope.segment ?? null,
    effortChoice: opts.builtin ? effortChoice : undefined,
    replay: opts.builtin ? createClock() : undefined,
    range: scope.range,
    season: scope.season,
    fetch: (requests) =>
      inTauri()
        ? resolve(withDraft(requests, get(draftActivity)))
        : Promise.resolve(requests.map(() => ({ kind: "error" as const, message: "Not running in the app" }))),
    actions: opts.builtin && scope.activity ? activityActions(scope.activity.id) : undefined,
  };
}
