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

export type EffortSort = "time" | "date" | "activity" | "speed" | "power" | "hr" | "vam" | "start" | "power_hr";

/** Average power per beat of average heart rate, or null without both. */
export function powerPerBeat(e: SegmentEffort): number | null {
  return e.avg_power && e.avg_hr ? e.avg_power / e.avg_hr : null;
}

const SORT_VALUE: Record<EffortSort, (e: SegmentEffort) => number | string | null> = {
  time: (e) => e.elapsed_s,
  date: (e) => e.date,
  activity: (e) => e.activity_name?.toLowerCase() ?? null,
  speed: (e) => e.avg_speed,
  power: (e) => e.avg_power,
  hr: (e) => e.avg_hr,
  vam: (e) => e.vam,
  start: (e) => e.start_s,
  power_hr: powerPerBeat,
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

/** Columns the efforts table can show beside its ticks and anchors, in table order. */
export const EFFORT_COLUMNS = ["rank", "date", "activity", "time", "gap", "speed", "power", "hr", "power_hr", "vam", "start"] as const;
export type EffortColumn = (typeof EFFORT_COLUMNS)[number];

/** What each column is called in the table's settings and menu. */
export const EFFORT_COLUMN_TITLES: Record<EffortColumn, string> = {
  rank: "Rank",
  date: "Date",
  activity: "Activity",
  time: "Time",
  gap: "Gap to the anchor",
  speed: "Speed or pace",
  power: "Power",
  hr: "Heart rate",
  power_hr: "Power per heartbeat",
  vam: "VAM",
  start: "Starts into the activity",
};

export const DEFAULT_EFFORT_COLUMNS: EffortColumn[] = ["rank", "date", "activity", "time", "gap", "speed", "power", "hr", "vam"];

/** The columns a setting names, in table order; the defaults when it is not a list. */
export function effortColumns(setting: unknown): EffortColumn[] {
  if (!Array.isArray(setting)) return [...DEFAULT_EFFORT_COLUMNS];
  return EFFORT_COLUMNS.filter((c) => setting.includes(c));
}

/** The columns with `column` shown or hidden. */
export function withColumn(columns: EffortColumn[], column: EffortColumn, shown: boolean): EffortColumn[] {
  return effortColumns(shown ? [...columns, column] : columns.filter((c) => c !== column));
}

/** A colour per effort, stable for its position in a list. */
export function effortColour(i: number): string {
  return d3.schemeTableau10[i % d3.schemeTableau10.length];
}

/** An effort's line on the overlay: points `[x, y]` with x ascending, and the time into the effort at each. */
export type EffortLine = { colour: string; title: string; pts: [number, number][]; ts: number[]; anchor: boolean };

/** A line's point nearest an x. */
export type LinePoint = { line: EffortLine; x: number; y: number; t: number };

/**
 * Each line's point nearest `x`, for the overlay's tooltip; lines that do
 * not reach `x` (an effort already over, by time) are left out.
 */
export function linesAt(lines: EffortLine[], x: number): LinePoint[] {
  return lines.flatMap((line) => {
    const { pts } = line;
    if (pts.length === 0 || x < pts[0][0] || x > pts[pts.length - 1][0]) return [];
    return [pointOf(line, nearest(pts.length, (i) => pts[i][0], x))];
  });
}

/**
 * Each line's point `t` seconds into its effort, as a replay places it;
 * an effort already over stays at its end.
 */
export function linesAtTime(lines: EffortLine[], t: number): LinePoint[] {
  return lines.flatMap((line) => (line.ts.length === 0 ? [] : [pointOf(line, nearest(line.ts.length, (i) => line.ts[i], t))]));
}

/**
 * Which of `items` to label on a chart, at most `max`, none closer than
 * `spacing` to another (by `at`, such as their height in pixels): the two
 * ends first, so the range shows, then `first` (such as the anchor), then
 * items spread evenly between, then any others that fit. In order of `at`.
 */
export function spreadLabels<T>(items: T[], at: (item: T) => number, max: number, spacing: number, first: T[] = []): T[] {
  const sorted = [...items].sort((a, b) => at(a) - at(b));
  const n = sorted.length;
  if (n === 0 || max <= 0) return [];
  const spread = Array.from({ length: Math.max(0, max - 2) }, (_, k) => sorted[Math.round(((k + 1) * (n - 1)) / (max - 1))]);
  const chosen: T[] = [];
  for (const c of [sorted[0], sorted[n - 1], ...first.filter((f) => items.includes(f)), ...spread, ...sorted]) {
    if (chosen.length >= max) break;
    if (!chosen.includes(c) && chosen.every((o) => Math.abs(at(o) - at(c)) >= spacing)) chosen.push(c);
  }
  return chosen.sort((a, b) => at(a) - at(b));
}

function pointOf(line: EffortLine, i: number): LinePoint {
  return { line, x: line.pts[i][0], y: line.pts[i][1], t: line.ts[i] };
}

/** The index of `n` ascending values (`at(i)`) nearest `v`, the earlier on a tie. */
function nearest(n: number, at: (i: number) => number, v: number): number {
  let lo = 0;
  let hi = n - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (at(mid) < v) lo = mid + 1;
    else hi = mid;
  }
  return lo > 0 && v - at(lo - 1) <= at(lo) - v ? lo - 1 : lo;
}

export function effortLabel(e: SegmentEffort): string {
  return [e.date, e.activity_name].filter(Boolean).join(" · ");
}
