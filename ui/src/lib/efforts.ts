// Choosing, sorting and labelling segment efforts, shared by the segment
// tiles and the map's segment panel.

import * as d3 from "d3";
import type { SegmentEffort } from "../api/bindings";

/**
 * Inclusive local dates, average HR and power ranges, and a count of
 * fastest efforts; null fields do not filter. `season` only records which
 * season set the dates.
 */
export type EffortFilter = {
  from: string | null;
  to: string | null;
  top: number | null;
  season?: number | null;
  minHr?: number | null;
  maxHr?: number | null;
  minPower?: number | null;
  maxPower?: number | null;
};

export const NO_FILTER: EffortFilter = { from: null, to: null, top: null };

/**
 * The filter, the ids of efforts unticked within it, and the anchor effort
 * time gaps are measured from (null: the fastest ticked).
 */
export type EffortChoice = { filter: EffortFilter; dropped: number[]; anchor?: number | null };

export const NO_CHOICE: EffortChoice = { filter: NO_FILTER, dropped: [], anchor: null };

/** The efforts shown by a choice, fastest first, those ticked, and the anchor. */
export function chooseEfforts(
  efforts: SegmentEffort[],
  c: EffortChoice,
): { shown: SegmentEffort[]; ticked: SegmentEffort[]; anchor: SegmentEffort | null } {
  const shown = filterEfforts(efforts, c.filter);
  const ticked = shown.filter((e) => !c.dropped.includes(e.id ?? -1));
  const chosen = c.anchor == null ? undefined : efforts.find((e) => e.id === c.anchor);
  return { shown, ticked, anchor: chosen ?? ticked[0] ?? null };
}

/** Whether `v` lies in `[min, max]`; a missing value fails any bound. */
function within(v: number | null, min: number | null | undefined, max: number | null | undefined): boolean {
  if (min == null && max == null) return true;
  return v !== null && (min == null || v >= min) && (max == null || v <= max);
}

/** Efforts passing the filter, fastest first, cut to the fastest `top`. */
export function filterEfforts(efforts: SegmentEffort[], f: EffortFilter): SegmentEffort[] {
  const kept = efforts.filter(
    (e) =>
      (!f.from || (e.date ?? "") >= f.from) &&
      (!f.to || (e.date ?? "") <= f.to) &&
      within(e.avg_hr, f.minHr, f.maxHr) &&
      within(e.avg_power, f.minPower, f.maxPower),
  );
  const fastest = [...kept].sort((a, b) => a.elapsed_s - b.elapsed_s);
  return f.top && f.top > 0 ? fastest.slice(0, f.top) : fastest;
}

export type EffortSort = "time" | "date" | "activity" | "speed" | "power" | "hr" | "vam";

const SORT_VALUE: Record<EffortSort, (e: SegmentEffort) => number | string | null> = {
  time: (e) => e.elapsed_s,
  date: (e) => e.date,
  activity: (e) => e.activity_name?.toLowerCase() ?? null,
  speed: (e) => e.avg_speed,
  power: (e) => e.avg_power,
  hr: (e) => e.avg_hr,
  vam: (e) => e.vam,
};

/** Efforts sorted by a column; missing values go last either way. */
export function sortEfforts(efforts: SegmentEffort[], key: EffortSort, descending: boolean): SegmentEffort[] {
  const value = SORT_VALUE[key];
  return [...efforts].sort((a, b) => {
    const [va, vb] = [value(a), value(b)];
    if (va === null || vb === null) return va === vb ? 0 : va === null ? 1 : -1;
    const order = va < vb ? -1 : va > vb ? 1 : 0;
    return descending ? -order : order;
  });
}

/** A colour per effort, stable for its position in a list. */
export function effortColour(i: number): string {
  return d3.schemeTableau10[i % d3.schemeTableau10.length];
}

export function effortLabel(e: SegmentEffort): string {
  return [e.date, e.activity_name].filter(Boolean).join(" · ");
}
