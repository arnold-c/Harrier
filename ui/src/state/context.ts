// The shared context store. Charts never talk to each other; they read and
// write these stores, which is what links hover, selection and ranges.

import { derived, get, writable } from "svelte/store";
import type { Readable, Writable } from "svelte/store";
import type { ActivityDetail, Season, Sport, XAxis } from "../api/bindings";
import { api, inTauri } from "../api/client";
import type { Value } from "../api/client";
import { currentTheme } from "../lib/appearance";
import { NO_CHOICE } from "../lib/efforts";
import type { EffortChoice } from "../lib/efforts";
import { addDays, isoDate } from "../lib/format";
import type { Units } from "../lib/format";
import { DEFAULT_UNIT_PREFS, unitsFor } from "../lib/units";
import { padRange } from "../charts/laps";
import type { ChosenRange } from "../charts/types";
import type { UnitPrefs, UnitsFor } from "../lib/units";

export type Tab = "activities" | "overview" | "calendar" | "plan" | "segments" | "athlete";
/** Tabs whose right side is a page of tiles. */
export type PageTab = "activities" | "overview" | "segments";
export type Theme = "light" | "dark";
export type DateRange = { from: string; to: string };

/**
 * A user-defined custom overview range, saved in the library's settings
 * (and cached in localStorage for start-up).
 */
export type CustomRangeDef =
  | { id: string; name: string; kind: "rolling"; days: number }
  | { id: string; name: string; kind: "fixed"; from: string; to: string };

/** A named range in the season pane: a stored season, built-in rolling range, or custom range. */
export type RangeChoice =
  | { type: "season"; id: number; name: string; range: DateRange }
  | { type: "rolling"; key: string; name: string; range: DateRange }
  | { type: "custom"; id: string | null; name: string; range: DateRange };

/** Persisted default selection for the Overview tab. */
export type DefaultOverviewRange =
  | { type: "rolling"; key: string }
  | { type: "custom"; id: string }
  | { type: "season"; id: number };

export const FALLBACK_OVERVIEW_DEFAULT: DefaultOverviewRange = { type: "rolling", key: "6w" };

/** Rolling ranges ending today. */
export const ROLLING: { key: string; name: string; days: number | null }[] = [
  { key: "6w", name: "Last 6 weeks", days: 42 },
  { key: "3m", name: "Last 3 months", days: 91 },
  { key: "12m", name: "Last 12 months", days: 365 },
  { key: "all", name: "All time", days: null },
];

export function parseDefaultOverviewRange(raw: unknown): DefaultOverviewRange {
  if (!raw || typeof raw !== "object") return FALLBACK_OVERVIEW_DEFAULT;
  const r = raw as Record<string, unknown>;
  if (r.type === "rolling" && typeof r.key === "string" && ROLLING.some((x) => x.key === r.key)) {
    return { type: "rolling", key: r.key };
  }
  if (r.type === "custom" && typeof r.id === "string" && r.id.length > 0) {
    return { type: "custom", id: r.id };
  }
  if (r.type === "season" && typeof r.id === "number" && Number.isInteger(r.id) && r.id > 0) {
    return { type: "season", id: r.id };
  }
  return FALLBACK_OVERVIEW_DEFAULT;
}

export function defaultOverviewRangeKey(def: DefaultOverviewRange): string {
  if (def.type === "rolling") return `rolling:${def.key}`;
  if (def.type === "custom") return `custom:${def.id}`;
  return `season:${def.id}`;
}

export function parseDefaultOverviewRangeKey(value: string): DefaultOverviewRange {
  if (value.startsWith("rolling:")) {
    const key = value.slice("rolling:".length);
    return ROLLING.some((r) => r.key === key) ? { type: "rolling", key } : FALLBACK_OVERVIEW_DEFAULT;
  }
  if (value.startsWith("custom:")) {
    const id = value.slice("custom:".length);
    return id ? { type: "custom", id } : FALLBACK_OVERVIEW_DEFAULT;
  }
  if (value.startsWith("season:")) {
    const id = Number(value.slice("season:".length));
    return Number.isInteger(id) && id > 0 ? { type: "season", id } : FALLBACK_OVERVIEW_DEFAULT;
  }
  return FALLBACK_OVERVIEW_DEFAULT;
}

export function resolveDefaultOverviewRange(
  def: DefaultOverviewRange,
  seasons: Season[] = [],
  customList: CustomRangeDef[] = get(customRanges),
  today: Date = new Date(),
): RangeChoice {
  if (def.type === "rolling") return rolling(def.key, today);
  if (def.type === "custom") {
    const found = customList.find((c) => c.id === def.id);
    return found ? resolveCustomRange(found, today) : rolling("6w", today);
  }
  const found = seasons.find((s) => s.id === def.id);
  if (found && found.id !== null) {
    return { type: "season", id: found.id, name: found.name, range: { from: found.start_date, to: found.end_date } };
  }
  return rolling("6w", today);
}

const CUSTOM_RANGES_KEY = "harrier.customRanges.v1";
const CUSTOM_RANGES_SETTING = "overview_custom_ranges";

function isCustomRange(x: unknown): x is CustomRangeDef {
  if (!x || typeof x !== "object") return false;
  const r = x as Record<string, unknown>;
  if (typeof r.id !== "string" || typeof r.name !== "string") return false;
  if (r.kind === "rolling") return typeof r.days === "number" && r.days > 0;
  return r.kind === "fixed" && typeof r.from === "string" && typeof r.to === "string";
}

/** The well-formed custom ranges in a saved value. */
export function parseCustomRanges(raw: unknown): CustomRangeDef[] {
  return Array.isArray(raw) ? raw.filter(isCustomRange) : [];
}

function loadCustomRanges(): CustomRangeDef[] {
  if (typeof localStorage === "undefined") return [];
  try {
    return parseCustomRanges(JSON.parse(localStorage.getItem(CUSTOM_RANGES_KEY) ?? "[]"));
  } catch {
    return [];
  }
}

const initialCustomRanges = loadCustomRanges();
export const customRanges: Writable<CustomRangeDef[]> = writable(initialCustomRanges);
customRanges.subscribe((list) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(CUSTOM_RANGES_KEY, JSON.stringify(list));
  } catch {
    // Ignore storage quota / privacy mode errors.
  }
});

/** Sets the custom ranges and saves them in the library, so backups keep them. */
export async function saveCustomRanges(list: CustomRangeDef[]): Promise<void> {
  customRanges.set(list);
  if (inTauri()) await api.settingsSet(CUSTOM_RANGES_SETTING, list as unknown as Value);
}

/**
 * Loads the library's custom ranges. A library without any saved takes
 * those cached here, which is how ranges kept only in localStorage (before
 * they were library settings) move into the library.
 */
export async function restoreCustomRanges(): Promise<void> {
  const raw = await api.settingsGet(CUSTOM_RANGES_SETTING);
  if (raw !== null && raw !== undefined) customRanges.set(parseCustomRanges(raw));
  else if (get(customRanges).length > 0) await saveCustomRanges(get(customRanges));
}

const OVERVIEW_DEFAULT_KEY = "harrier.overviewDefaultRange.v1";

function loadDefaultOverviewRange(): DefaultOverviewRange {
  if (typeof localStorage === "undefined") return FALLBACK_OVERVIEW_DEFAULT;
  try {
    const raw = localStorage.getItem(OVERVIEW_DEFAULT_KEY);
    if (!raw) return FALLBACK_OVERVIEW_DEFAULT;
    return parseDefaultOverviewRange(JSON.parse(raw));
  } catch {
    return FALLBACK_OVERVIEW_DEFAULT;
  }
}

const initialDefaultOverviewRange = loadDefaultOverviewRange();
/** Default range/season selected when opening Overview. */
export const defaultOverviewRange: Writable<DefaultOverviewRange> = writable(initialDefaultOverviewRange);
defaultOverviewRange.subscribe((v) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(OVERVIEW_DEFAULT_KEY, JSON.stringify(v));
  } catch {
    // Ignore storage errors.
  }
});

export const tab: Writable<Tab> = writable("activities");
export const unitPrefs: Writable<UnitPrefs> = writable(DEFAULT_UNIT_PREFS);
/** The general units, for what belongs to no sport: body weight, height. */
export const units: Readable<Units> = derived(unitPrefs, (p) => p.general);
/** Units for a sport and sub-sport, with their overrides: `$sportUnits(a.sport, a.sub_sport)`. */
export const sportUnits: Readable<UnitsFor> = derived(unitPrefs, (p): UnitsFor => (sport, subSport) => unitsFor(p, sport, subSport));
/** Whether the current colour theme is light or dark. */
export const theme: Readable<Theme> = derived(currentTheme, (t) => t.scheme);

/** The selected activity id and its loaded detail. */
export const selectedActivity: Writable<number | null> = writable(null);
export const activityDetail: Writable<ActivityDetail | null> = writable(null);
/**
 * Activities picked together in the list with Cmd- or Shift-click, for
 * grouping; empty when only the selected activity is.
 */
export const pickedActivities: Writable<number[]> = writable([]);

/**
 * Which activities the list shows: active ones (in the library) and those
 * hidden for a merge, either or both. Active only by default; Settings →
 * Data handling → Merging opens the list on hidden ones only.
 */
export type ActivityStages = { active: boolean; hidden: boolean };
export const ACTIVE_ONLY: ActivityStages = { active: true, hidden: false };
export const activityStages: Writable<ActivityStages> = writable(ACTIVE_ONLY);

/** The overview date range, set by choosing a season or rolling range. */
export const rangeChoice: Writable<RangeChoice> = writable(
  resolveDefaultOverviewRange(initialDefaultOverviewRange, [], initialCustomRanges),
);
export const range: Readable<DateRange> = derived(rangeChoice, (c) => c.range);
export const seasonId: Readable<number | null> = derived(rangeChoice, (c) => (c.type === "season" ? c.id : null));

let userPickedRange = false;

/** Sets `rangeChoice` from an explicit user action so async default hydration won't overwrite it. */
export function selectRangeChoice(choice: RangeChoice): void {
  userPickedRange = true;
  rangeChoice.set(choice);
}

/** Whether the user has manually picked an overview range in this session. */
export function hasUserPickedRange(): boolean {
  return userPickedRange;
}

/** Resets the user-picked flag (primarily for tests). */
export function resetUserPickedRange(): void {
  userPickedRange = false;
}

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
/** The lap, part or segment effort the pointer is over in a list, in seconds. */
export const hoverRange: Writable<{ start_s: number; end_s: number } | null> = writable(null);
/** The laps and segments chosen in any list of the activity's pages; their span is the selection. */
export const chosenRanges: Writable<ChosenRange[]> = writable([]);

/** Chooses laps or segments, selecting their span `range` (x-axis units) and zooming the plots to it. */
export function chooseRanges(items: ChosenRange[], range: [number, number] | null): void {
  const span = items.length > 0 ? range : null;
  chosenRanges.set(items);
  selection.set(span);
  zoomRange.set(span ? padRange(span) : null);
}

/** Clears the selection, the laps chosen and the zoom to them. */
export function clearSelection(): void {
  chooseRanges([], null);
}

// The selection and zoom are in x-axis units, so switching the axis clears them.
let shownAxis: XAxis | null = null;
xAxis.subscribe((x) => {
  if (shownAxis !== null && x !== shownAxis) clearSelection();
  shownAxis = x;
});

/** The segment shown on the Segments tab. */
export const selectedSegment: Writable<number | null> = writable(null);
/** Which of that segment's efforts are shown and ticked. */
export const effortChoice: Writable<EffortChoice> = writable(NO_CHOICE);

/** The page shown on each tab, by page id. */
export const selectedPages: Writable<Record<string, string>> = writable({});

/** Bumped when data changes (import finished, metrics recomputed). */
export const dataVersion: Writable<number> = writable(0);

/**
 * The activity whose samples are being edited: its streams load with the
 * editor's draft on every chart, so they follow the edits as they are
 * made. `draftVersion` counts the draft's changes, for charts to reload.
 */
export const draftActivity: Writable<number | null> = writable(null);
export const draftVersion: Writable<number> = writable(0);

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

const LIST_EQUIPMENT_KEY = "harrier.activityListEquipment.v1";

/** Whether the Activities list shows each activity's equipment (off by default). */
export const showEquipmentInList: Writable<boolean> = writable(
  typeof localStorage !== "undefined" && localStorage.getItem(LIST_EQUIPMENT_KEY) === "1",
);
showEquipmentInList.subscribe((v) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(LIST_EQUIPMENT_KEY, v ? "1" : "0");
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

const WORKOUT_STEPS_KEY = "harrier.workoutStepsShown.v1";

function loadWorkoutStepsShown(): boolean {
  if (typeof localStorage === "undefined") return true;
  try {
    return localStorage.getItem(WORKOUT_STEPS_KEY) !== "false";
  } catch {
    return true;
  }
}

/** Whether the workout editor shows the step editor beside the text, or folds it away. */
export const workoutStepsShown: Writable<boolean> = writable(loadWorkoutStepsShown());
workoutStepsShown.subscribe((v) => {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(WORKOUT_STEPS_KEY, v ? "true" : "false");
  } catch {
    // Ignore storage errors.
  }
});

export function bumpData(): void {
  dataVersion.update((v) => v + 1);
}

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
  hoverRange.set(null);
  chosenRanges.set([]);
}

/** Snapshot helper for code outside components. */
export function current<T>(store: Readable<T>): T {
  return get(store);
}
