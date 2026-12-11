// The shared context store. Charts never talk to each other; they read and
// write these stores, which is what links hover, selection and ranges.

import { derived, get, writable } from "svelte/store";
import type { Readable, Writable } from "svelte/store";
import type { ActivityDetail, Sport, XAxis } from "../api/bindings";
import { NO_CHOICE } from "../lib/efforts";
import type { EffortChoice } from "../lib/efforts";
import { addDays, isoDate } from "../lib/format";
import type { Units } from "../lib/format";

export type Tab = "activities" | "overview" | "calendar" | "plan" | "segments" | "athlete";
/** Tabs whose right side is a page of tiles. */
export type PageTab = "activities" | "overview" | "segments";
export type Theme = "light" | "dark";
export type DateRange = { from: string; to: string };

/** A user-defined custom overview range (saved in localStorage). */
export type CustomRangeDef =
  | { id: string; name: string; kind: "rolling"; days: number }
  | { id: string; name: string; kind: "fixed"; from: string; to: string };

/** A named range in the season pane: a stored season, built-in rolling range, or custom range. */
export type RangeChoice =
  | { type: "season"; id: number; name: string; range: DateRange }
  | { type: "rolling"; key: string; name: string; range: DateRange }
  | { type: "custom"; id: string | null; name: string; range: DateRange };

/** Rolling ranges ending today. */
export const ROLLING: { key: string; name: string; days: number | null }[] = [
  { key: "6w", name: "Last 6 weeks", days: 42 },
  { key: "3m", name: "Last 3 months", days: 91 },
  { key: "12m", name: "Last 12 months", days: 365 },
  { key: "all", name: "All time", days: null },
];

export const tab: Writable<Tab> = writable("activities");
export const units: Writable<Units> = writable("metric");
export const theme: Writable<Theme> = writable(prefersDark() ? "dark" : "light");

/** The selected activity id and its loaded detail. */
export const selectedActivity: Writable<number | null> = writable(null);
export const activityDetail: Writable<ActivityDetail | null> = writable(null);

/** The overview date range, set by choosing a season or rolling range. */
export const rangeChoice: Writable<RangeChoice> = writable(rolling("6w"));
export const range: Readable<DateRange> = derived(rangeChoice, (c) => c.range);
export const seasonId: Readable<number | null> = derived(rangeChoice, (c) => (c.type === "season" ? c.id : null));

/** Shared x axis of the activity plots. */
export const xAxis: Writable<XAxis> = writable("time");
/** Hover position in x-axis units, shared by every plot and the map. */
export const hover: Writable<number | null> = writable(null);
/** Extra hover positions in x-axis units: every pass of the route under the map's cursor. */
export const hoverMarks: Writable<number[]> = writable([]);
/** Brushed range in x-axis units. */
export const selection: Writable<[number, number] | null> = writable(null);
/** Range the activity plots zoom to, in x-axis units (the map sets it). */
export const zoomRange: Writable<[number, number] | null> = writable(null);

/** The segment shown on the Segments tab. */
export const selectedSegment: Writable<number | null> = writable(null);
/** Which of that segment's efforts are shown and ticked. */
export const effortChoice: Writable<EffortChoice> = writable(NO_CHOICE);

/** The page shown on each tab, by page id. */
export const selectedPages: Writable<Record<string, string>> = writable({});

/** Bumped when data changes (import finished, metrics recomputed). */
export const dataVersion: Writable<number> = writable(0);

const ACTIVITY_LIMIT_KEY = "harrier.activityListLimit.v1";

function loadActivityListLimit(): number | null {
  if (typeof localStorage === "undefined") return 200;
  try {
    const raw = localStorage.getItem(ACTIVITY_LIMIT_KEY);
    if (raw === null) return 200;
    if (raw === "all") return null;
    const n = Number(raw);
    return Number.isFinite(n) && n > 0 ? Math.round(n) : 200;
  } catch {
    return 200;
  }
}

/** Max activities shown per load in the Activities list (`null` = All). */
export const activityListLimit: Writable<number | null> = writable(loadActivityListLimit());
activityListLimit.subscribe((v) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(ACTIVITY_LIMIT_KEY, v === null ? "all" : String(v));
  } catch {
    // Ignore storage errors.
  }
});

export type CpAnchor = "start" | "end";
const CP_ANCHOR_KEY = "harrier.cpDefaultAnchor.v1";

function loadCpAnchor(): CpAnchor {
  if (typeof localStorage === "undefined") return "start";
  try {
    return localStorage.getItem(CP_ANCHOR_KEY) === "end" ? "end" : "start";
  } catch {
    return "start";
  }
}

/** Default date anchor when activating a CP fit ("start" or "end" of fit range). */
export const cpDefaultAnchor: Writable<CpAnchor> = writable(loadCpAnchor());
cpDefaultAnchor.subscribe((v) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(CP_ANCHOR_KEY, v);
  } catch {
    // Ignore storage errors.
  }
});

const SEASONS_REVERSED_KEY = "harrier.seasonsReversed.v1";

function loadSeasonsReversed(): boolean {
  if (typeof localStorage === "undefined") return false;
  try {
    return localStorage.getItem(SEASONS_REVERSED_KEY) === "true";
  } catch {
    return false;
  }
}

/** Whether seasons on the Overview page are displayed in reverse order (most recent first). */
export const seasonsReversed: Writable<boolean> = writable(loadSeasonsReversed());
seasonsReversed.subscribe((v) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(SEASONS_REVERSED_KEY, v ? "true" : "false");
  } catch {
    // Ignore storage errors.
  }
});

export function bumpData(): void {
  dataVersion.update((v) => v + 1);
}

function prefersDark(): boolean {
  return typeof window !== "undefined" && !!window.matchMedia?.("(prefers-color-scheme: dark)").matches;
}

const CUSTOM_RANGES_KEY = "harrier.customRanges.v1";

function loadCustomRanges(): CustomRangeDef[] {
  if (typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(CUSTOM_RANGES_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export const customRanges: Writable<CustomRangeDef[]> = writable(loadCustomRanges());
customRanges.subscribe((list) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(CUSTOM_RANGES_KEY, JSON.stringify(list));
  } catch {
    // Ignore storage quota / privacy mode errors.
  }
});

export function resolveCustomRange(def: CustomRangeDef, today: Date = new Date()): RangeChoice {
  if (def.kind === "rolling") {
    const to = isoDate(today);
    const days = Math.max(1, Math.round(def.days));
    const from = addDays(to, -(days - 1));
    return { type: "custom", id: def.id, name: def.name, range: { from, to } };
  }
  const [from, to] = def.from <= def.to ? [def.from, def.to] : [def.to, def.from];
  return { type: "custom", id: def.id, name: def.name, range: { from, to } };
}

export function customDateRange(from: string, to: string, name?: string): RangeChoice {
  const [a, b] = from <= to ? [from, to] : [to, from];
  return { type: "custom", id: null, name: name?.trim() || `${a} – ${b}`, range: { from: a, to: b } };
}

export function rolling(key: string, today: Date = new Date()): RangeChoice {
  const r = ROLLING.find((x) => x.key === key) ?? ROLLING[0];
  const to = isoDate(today);
  const from = r.days === null ? "2000-01-01" : addDays(to, -(r.days - 1));
  return { type: "rolling", key: r.key, name: r.name, range: { from, to } };
}

/** The activity a chart is looking at, if any. */
export type ActivityInfo = { id: number; sport: Sport; date: string };

export function clearActivitySelection(): void {
  hover.set(null);
  hoverMarks.set([]);
  selection.set(null);
  zoomRange.set(null);
}

/** Snapshot helper for code outside components. */
export function current<T>(store: Readable<T>): T {
  return get(store);
}
