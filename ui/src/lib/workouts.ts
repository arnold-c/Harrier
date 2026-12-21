// Workout library helpers: new items, labels, the step tree's pure
// updates, and filtering the library. The text format itself lives in
// Rust (crates/harrier-workout/src/text.rs) and is reached by command.

import type {
  LibraryWorkout,
  PlannedView,
  PlannedWorkout,
  ResolvedTarget,
  Sport,
  StepIntensity,
  StepLength,
  StepTarget,
  TargetKind,
  Workout,
  WorkoutBlock,
  WorkoutItem,
  WorkoutStep,
  ZoneRef,
} from "../api/bindings";
import { SPORT_LABELS, duration, type Units } from "./format";

/** A save button the workout editor shows; the caller decides what it does. */
export type EditorAction = {
  label: string;
  title?: string;
  primary?: boolean;
  danger?: boolean;
  run: (w: LibraryWorkout) => Promise<void> | void;
};

export const INTENSITIES: StepIntensity[] = ["active", "warmup", "cooldown", "recovery", "rest"];

export const INTENSITY_LABELS: Record<StepIntensity, string> = {
  active: "Work",
  warmup: "Warm-up",
  cooldown: "Cool-down",
  recovery: "Recovery",
  rest: "Rest",
};

export const INTENSITY_COLOURS: Record<StepIntensity, string> = {
  active: "#e15759",
  warmup: "#f28e2b",
  cooldown: "#76b7b2",
  recovery: "#59a14f",
  rest: "#bab0ac",
};

export type TargetType = TargetKind["type"];

export const TARGET_TYPES: { type: TargetType; label: string }[] = [
  { type: "zone", label: "Zone" },
  { type: "percent", label: "% of" },
  { type: "power", label: "Power (W)" },
  { type: "heart_rate", label: "Heart rate (bpm)" },
  { type: "speed", label: "Pace / speed" },
  { type: "rpe", label: "RPE" },
  { type: "rir", label: "Reps in reserve" },
  { type: "weight", label: "Load (kg)" },
];

/** What a percentage target can be of, with the text format's names. */
export const TARGET_REFS: { ref: ZoneRef; label: string }[] = [
  { ref: "ftp", label: "FTP" },
  { ref: "cp", label: "CP" },
  { ref: "cp30", label: "CP30" },
  { ref: "aet_power", label: "AeT power" },
  { ref: "lthr", label: "LTHR" },
  { ref: "max_hr", label: "Max HR" },
  { ref: "hrr", label: "HRR" },
  { ref: "aet_hr", label: "AeT HR" },
  { ref: "threshold_pace", label: "Threshold pace" },
  { ref: "aet_pace", label: "AeT pace" },
];

export function newStep(intensity: StepIntensity = "active"): WorkoutStep {
  return { label: null, length: { kind: "time", seconds: 600 }, intensity, target: null, cadence: null, note: null };
}

export function stepItem(step: WorkoutStep = newStep()): WorkoutItem {
  return { type: "step", ...step };
}

export function blockItem(repeat = 4, items: WorkoutItem[] = [stepItem(), stepItem(newStep("recovery"))]): WorkoutItem {
  return { type: "block", label: null, repeat, items };
}

/** An empty custom workout for a sport. */
export function newWorkout(sport: Sport): LibraryWorkout {
  return {
    id: "",
    version: 0,
    builtin: false,
    derived_from: null,
    tags: [],
    workout: {
      name: `New ${SPORT_LABELS[sport].toLowerCase()} workout`,
      sport,
      sub_sport: null,
      description: "",
      pool_length_m: sport === "swim" ? 25 : null,
      items: [stepItem()],
    },
  };
}

/** A target of `type` with a sensible starting range for the sport. */
export function newTarget(type: TargetType, sport: Sport): StepTarget {
  const range = (low: number, high = low) => ({ low, high });
  switch (type) {
    case "zone":
      return { kind: { type, zone_kind: sport === "bike" || sport === "row" || sport === "ski" ? "power" : "hr" }, range: range(2), ramp: false };
    case "percent":
      return {
        kind: { type, of: sport === "run" || sport === "swim" || sport === "walk" || sport === "hike" ? "threshold_pace" : "ftp" },
        range: range(90, 95),
        ramp: false,
      };
    case "power":
      return { kind: { type }, range: range(200), ramp: false };
    case "heart_rate":
      return { kind: { type }, range: range(140), ramp: false };
    case "speed":
      return { kind: { type }, range: range(sport === "swim" ? 1.2 : sport === "bike" ? 8.3 : 3.5), ramp: false };
    case "rpe":
      return { kind: { type }, range: range(6), ramp: false };
    case "rir":
      return { kind: { type }, range: range(2), ramp: false };
    case "weight":
      return { kind: { type }, range: range(60), ramp: false };
  }
}

// ---- labels -------------------------------------------------------------------

/** A step length for display: "10:00", "5 km", "400 m", "8 reps", "lap". */
export function lengthText(l: StepLength): string {
  switch (l.kind) {
    case "time":
      return duration(l.seconds);
    case "distance":
      return l.metres >= 1000 ? `${+(l.metres / 1000).toFixed(2)} km` : `${+l.metres.toFixed(0)} m`;
    case "reps":
      return `${l.reps} reps`;
    case "open":
      return "lap";
  }
}

/** Seconds per `per` metres as `m:ss`. */
export function paceText(speed: number, per: number): string {
  return speed > 0 ? duration(per / speed) : "–";
}

/** `m:ss` or `h:mm:ss` (or plain seconds) as seconds, or null. */
export function parseClock(text: string): number | null {
  const parts = text.trim().split(":");
  if (parts.some((p) => p === "" || !/^\d+(\.\d+)?$/.test(p))) return null;
  return parts.reduce((acc, p) => acc * 60 + Number(p), 0);
}

/** Metres a pace is given per for a sport: 100 m for swims, else 1 km. */
export function pacePer(sport: Sport): number {
  return sport === "swim" ? 100 : 1000;
}

function range(lo: number, hi: number, f: (v: number) => string, unit: string): string {
  return lo === hi ? `${f(lo)} ${unit}` : `${f(lo)}–${f(hi)} ${unit}`;
}

/** A resolved target in the user's terms: "200–250 W", "4:20–4:40 /km". */
export function resolvedText(t: ResolvedTarget, sport: Sport, _units: Units = "metric"): string {
  const { low, high } = t.range;
  const r = (f: (v: number) => string, unit: string) => (t.ramp ? `${f(low)} → ${f(high)} ${unit}` : range(low, high, f, unit));
  const whole = (v: number) => String(Math.round(v));
  switch (t.measure) {
    case "power":
      return r(whole, "W");
    case "heart_rate":
      return r(whole, "bpm");
    case "rpe":
      return r((v) => String(+v.toFixed(1)), "RPE");
    case "rir":
      return `RIR ${t.ramp ? `${+low.toFixed(1)} → ${+high.toFixed(1)}` : low === high ? +low.toFixed(1) : `${+low.toFixed(1)}–${+high.toFixed(1)}`}`;
    case "weight":
      return r((v) => String(+v.toFixed(1)), "kg");
    case "speed": {
      if (sport === "bike") return r((v) => (v * 3.6).toFixed(1), "km/h");
      const per = pacePer(sport);
      const unit = per === 100 ? "/100m" : "/km";
      // Faster pace first.
      return t.ramp ? `${paceText(low, per)} → ${paceText(high, per)} ${unit}` : range(high, low, (v) => paceText(v, per), unit);
    }
  }
}

// ---- tree updates ---------------------------------------------------------------

/** Index path from the top items down to one item. */
export type Path = number[];

function children(item: WorkoutItem): WorkoutItem[] {
  return item.type === "block" ? item.items : [];
}

function withChildren(item: WorkoutItem, items: WorkoutItem[]): WorkoutItem {
  return item.type === "block" ? { ...(item as WorkoutBlock & { type: "block" }), items } : item;
}

/** `items` with the item at `path` replaced by `f(item)`. */
export function updateAt(items: WorkoutItem[], path: Path, f: (item: WorkoutItem) => WorkoutItem): WorkoutItem[] {
  const [i, ...rest] = path;
  return items.map((item, j) => (j !== i ? item : rest.length === 0 ? f(item) : withChildren(item, updateAt(children(item), rest, f))));
}

/** `items` without the item at `path`. */
export function removeAt(items: WorkoutItem[], path: Path): WorkoutItem[] {
  const [i, ...rest] = path;
  if (rest.length === 0) return items.filter((_, j) => j !== i);
  return items.map((item, j) => (j === i ? withChildren(item, removeAt(children(item), rest)) : item));
}

/** `items` with `item` appended to the block at `path` (the top level for []). */
export function appendAt(items: WorkoutItem[], path: Path, item: WorkoutItem): WorkoutItem[] {
  if (path.length === 0) return [...items, item];
  return updateAt(items, path, (b) => withChildren(b, [...children(b), item]));
}

/** The item at `path`, or undefined when there is none. */
export function itemAt(items: WorkoutItem[], path: Path): WorkoutItem | undefined {
  const [i, ...rest] = path;
  const item = items[i];
  return item && rest.length > 0 ? itemAt(children(item), rest) : item;
}

/** `items` with `item` put right after the item at `path`, among its siblings. */
export function insertAfter(items: WorkoutItem[], path: Path, item: WorkoutItem): WorkoutItem[] {
  const parent = path.slice(0, -1);
  const i = path[path.length - 1];
  const insert = (list: WorkoutItem[]) => [...list.slice(0, i + 1), item, ...list.slice(i + 1)];
  return parent.length === 0 ? insert(items) : updateAt(items, parent, (b) => withChildren(b, insert(children(b))));
}

/** `items` with the item at `path` moved `by` places among its siblings. */
export function moveAt(items: WorkoutItem[], path: Path, by: number): WorkoutItem[] {
  const parent = path.slice(0, -1);
  const i = path[path.length - 1];
  const move = (list: WorkoutItem[]) => {
    const j = i + by;
    if (j < 0 || j >= list.length) return list;
    const out = [...list];
    [out[i], out[j]] = [out[j], out[i]];
    return out;
  };
  return parent.length === 0 ? move(items) : updateAt(items, parent, (b) => withChildren(b, move(children(b))));
}

// ---- library ----------------------------------------------------------------------

/** Workouts whose name, tags or description hold every word of `text`, of `sport` if set. */
export function filterWorkouts(list: LibraryWorkout[], text: string, sport: Sport | null): LibraryWorkout[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return list.filter((w) => {
    if (sport && w.workout.sport !== sport) return false;
    const hay = [w.workout.name, w.workout.description ?? "", ...(w.tags ?? [])].join(" ").toLowerCase();
    return words.every((word) => hay.includes(word));
  });
}

/** The id a workout's family of variants is named after. */
export function familyOf(w: LibraryWorkout): string {
  return w.variant_of ?? w.id;
}

/**
 * Workouts grouped by sport in the app's sport order, custom families
 * first in each, each variant right after the workout it varies.
 */
export function groupBySport(list: LibraryWorkout[]): [Sport, LibraryWorkout[]][] {
  const order = Object.keys(SPORT_LABELS) as Sport[];
  const byId = new Map(list.map((w) => [w.id, w]));
  const head = (w: LibraryWorkout) => byId.get(familyOf(w)) ?? w;
  return order
    .map((s): [Sport, LibraryWorkout[]] => {
      const ws = list.filter((w) => w.workout.sport === s);
      const firstIndex = new Map<string, number>();
      ws.forEach((w, i) => {
        if (!firstIndex.has(familyOf(w))) firstIndex.set(familyOf(w), i);
      });
      return [
        s,
        ws.sort(
          (a, b) =>
            Number(head(a).builtin) - Number(head(b).builtin) ||
            firstIndex.get(familyOf(a))! - firstIndex.get(familyOf(b))! ||
            Number(a.variant_of != null) - Number(b.variant_of != null),
        ),
      ];
    })
    .filter(([, ws]) => ws.length > 0);
}

/** A deep copy of a workout to edit. */
export function cloneWorkout<T extends Workout | LibraryWorkout>(w: T): T {
  return JSON.parse(JSON.stringify(w)) as T;
}

// ---- planned workouts -------------------------------------------------------------

/** Whether two workouts are the same, ignoring key order. */
export function sameWorkout(a: Workout, b: Workout): boolean {
  const canon = (v: unknown): unknown =>
    Array.isArray(v)
      ? v.map(canon)
      : v && typeof v === "object"
        ? Object.fromEntries(
            Object.entries(v as Record<string, unknown>)
              .filter(([, x]) => x !== undefined)
              .sort(([x], [y]) => x.localeCompare(y))
              .map(([k, x]) => [k, canon(x)]),
          )
        : v;
  return JSON.stringify(canon(a)) === JSON.stringify(canon(b));
}

/** What a planned workout follows, for the editor's note. */
export function describePlanned(v: PlannedView): string {
  if (!v.library) return "A workout for this day only (not in the library).";
  const name = `“${v.library.name}”`;
  if (v.linked) {
    const scaled = (v.planned.volume_scale ?? 1) !== 1 || (v.planned.intensity_scale ?? 1) !== 1;
    return `Follows ${name} from the library${scaled ? ", scaled by its plan" : ""}. Saving changes this day only unless you save to the workout.`;
  }
  return `This day has its own copy of ${name}${v.library_newer ? "; the library workout has changed since" : ""}.`;
}

/** The day's fields as the editor holds them. */
export type PlannedMeta = { date: string; time: string; notes: string; skipped: boolean };

/** `p` with the editor's day fields applied. */
export function plannedPatch(p: PlannedWorkout, meta: PlannedMeta): PlannedWorkout {
  return {
    ...p,
    date: meta.date,
    time: meta.time ? `${meta.time.slice(0, 5)}:00` : null,
    notes: meta.notes,
    status: meta.skipped ? "skipped" : "planned",
  };
}

/** A calendar chip's text: name, duration and load, and how closely it was done. */
export function plannedChipText(v: PlannedView): string {
  const e = v.estimate;
  const load = v.workout.sport === "strength" ? e.session_rpe_load : e.tss;
  const done = v.compliance ? ` ✓ ${Math.round(v.compliance.score * 100)}%` : "";
  return `${v.workout.name} · ${duration(e.duration_s)}${load > 0 ? ` · ${Math.round(load)}` : ""}${done}`;
}
