// Editing a workout on its chart: what dragging a step's right edge does
// to its length and dragging its body does to its target, the steps drawn
// while dragging, the steps the chart's menu adds, and the axis ticks.
// Pure, so the chart itself only handles the pointer.

import type { PreviewStep, Sport, StepLength, StepTarget, TargetKind, TargetScale, ValueRange, WorkoutItem, WorkoutStep } from "../api/bindings";
import { TARGET_REFS, newStep, newTarget, pacePer, resolvedText, updateAt, type Path } from "./workouts";

/**
 * A step being reshaped: its new length and target, with the duration and
 * shift in intensity factor every repeat of it is drawn with meanwhile.
 */
export type StepEdit = {
  path: Path;
  length?: StepLength;
  target?: StepTarget;
  durationS?: number;
  ifShift?: number;
};

export const pathKey = (p: Path): string => p.join(".");

// ---- length ---------------------------------------------------------------------

/** Steps with a time or distance can be dragged longer or shorter; reps and lap steps cannot. */
export const resizable = (l: StepLength): boolean => l.kind === "time" || l.kind === "distance";

/** Seconds a dragged time step snaps to: 5 s under a minute, 15 s under 20 minutes, else whole minutes. */
export function snapSeconds(s: number): number {
  const unit = s < 60 ? 5 : s < 1200 ? 15 : 60;
  return Math.max(5, Math.round(s / unit) * unit);
}

/** Metres a dragged distance step snaps to: the pool for swims, else 50 m, 100 m from a kilometre. */
export function snapMetres(m: number, sport: Sport, pool: number | null): number {
  const unit = sport === "swim" ? pool || 25 : m < 1000 ? 50 : 100;
  return Math.max(unit, Math.round(m / unit) * unit);
}

/**
 * The length a step of `length`, drawn `fromS` long, takes when dragged
 * to `toS`: distances scale with the time. Null for reps and lap steps.
 */
export function lengthForDuration(length: StepLength, fromS: number, toS: number, sport: Sport, pool: number | null): StepLength | null {
  if (length.kind === "time") return { kind: "time", seconds: snapSeconds(toS) };
  if (length.kind === "distance" && fromS > 0) return { kind: "distance", metres: snapMetres((length.metres * toS) / fromS, sport, pool) };
  return null;
}

/** Seconds a step drawn `fromS` long with `prev` lasts with `next`. */
export function durationForLength(prev: StepLength, next: StepLength, fromS: number): number {
  if (next.kind === "time") return next.seconds;
  if (next.kind === "distance" && prev.kind === "distance" && prev.metres > 0) return (fromS * next.metres) / prev.metres;
  return fromS;
}

// ---- intensity --------------------------------------------------------------------

const mid = (r: ValueRange): number => 0.5 * (r.low + r.high);
const sameRange = (a: ValueRange, b: ValueRange): boolean => Math.abs(a.low - b.low) < 1e-9 && Math.abs(a.high - b.high) < 1e-9;

/** The step's mean intensity factor with target `t`, or null when `scale` does not hold it. */
export function meanIf(t: StepTarget, scale: TargetScale): number | null {
  if (scale.kind === "linear") return scale.offset + scale.slope * mid(t.range);
  return scale.levels.find((l) => sameRange(l.range, t.range))?.intensity_factor ?? null;
}

/** A value of a continuous target rounded as it is written: whole %, 5 W, whole bpm, 5 s of pace or 0.5 km/h. */
export function roundTargetValue(kind: TargetKind, v: number, sport: Sport): number {
  switch (kind.type) {
    case "percent":
      return Math.max(1, Math.round(v));
    case "power":
      return Math.max(5, Math.round(v / 5) * 5);
    case "heart_rate":
      return Math.max(30, Math.round(v));
    case "speed": {
      if (sport === "bike") return Math.max(0.5, Math.round(v * 3.6 * 2) / 2) / 3.6;
      const per = pacePer(sport);
      return per / Math.max(5, Math.round(per / Math.max(0.2, v) / 5) * 5);
    }
    default:
      return Math.max(0, Math.round(v * 2) / 2);
  }
}

/**
 * `t` moved, keeping its width, so the step's mean intensity factor comes
 * nearest `want`: to the nearest level for zones, RPE and RIR, else
 * rounded as its kind is written.
 */
export function targetForIntensity(t: StepTarget, scale: TargetScale, want: number, sport: Sport): StepTarget {
  if (scale.kind === "levels") {
    const best = scale.levels.reduce((a, b) => (Math.abs(b.intensity_factor - want) < Math.abs(a.intensity_factor - want) ? b : a));
    return { ...t, range: { ...best.range } };
  }
  const shift = (want - scale.offset) / scale.slope - mid(t.range);
  const width = t.range.high - t.range.low;
  const low = roundTargetValue(t.kind, t.range.low + shift, sport);
  return { ...t, range: { low, high: width === 0 ? low : roundTargetValue(t.kind, low + width, sport) } };
}

// ---- drawing and applying -----------------------------------------------------------

/** `steps` with `edit` applied to every repeat of its step, laid end to end again. */
export function editedSteps(steps: PreviewStep[], edit: StepEdit | null): PreviewStep[] {
  if (!edit) return steps;
  const key = pathKey(edit.path);
  let start = 0;
  return steps.map((s) => {
    const mine = pathKey(s.path) === key;
    const duration_s = mine && edit.durationS != null ? edit.durationS : s.duration_s;
    const shift = mine ? (edit.ifShift ?? 0) : 0;
    const out = { ...s, start_s: start, duration_s, if_start: Math.max(0, s.if_start + shift), if_end: Math.max(0, s.if_end + shift) };
    start += duration_s;
    return out;
  });
}

/** `items` with the edited step's new length and target. */
export function applyEdit(items: WorkoutItem[], edit: StepEdit): WorkoutItem[] {
  return updateAt(items, edit.path, (item) =>
    item.type === "step" ? { ...item, ...(edit.length ? { length: edit.length } : {}), ...(edit.target ? { target: edit.target } : {}) } : item,
  );
}

// ---- labels ----------------------------------------------------------------------------

const ZONE_KIND_LABELS = { power: "power", hr: "HR", pace: "pace" } as const;

const num = (v: number): string => String(+v.toFixed(1));

/** A target as it was written: "Z3 power", "95–100% FTP", "250 W", "4:30 /km". */
export function targetText(t: StepTarget, sport: Sport): string {
  const { low, high } = t.range;
  const span = (f: (v: number) => string): string => (low === high ? f(low) : t.ramp ? `${f(low)} → ${f(high)}` : `${f(low)}–${f(high)}`);
  const k = t.kind;
  switch (k.type) {
    case "zone":
      return `Z${span(num)} ${ZONE_KIND_LABELS[k.zone_kind]}`;
    case "percent":
      return `${span(num)}% ${TARGET_REFS.find((r) => r.ref === k.of)?.label ?? k.of}`;
    default:
      return resolvedText({ measure: k.type, range: t.range, ramp: t.ramp ?? false }, sport);
  }
}

// ---- adding steps ------------------------------------------------------------------------

export type StepPreset = { label: string; step: WorkoutStep };

const ZONE_NAMES = ["Recovery", "Endurance", "Tempo", "Threshold", "VO2 max"];

/**
 * The steps the chart's menu adds: one per zone, in the zone kind the
 * sport trains by (power for bikes, rowing and skiing, else HR). Strength
 * has no zones, so none.
 */
export function zonePresets(sport: Sport): StepPreset[] {
  if (sport === "strength") return [];
  const kind = newTarget("zone", sport).kind;
  return ZONE_NAMES.map((name, i) => {
    const z = i + 1;
    const step: WorkoutStep = {
      ...newStep(z === 1 ? "recovery" : "active"),
      length: { kind: "time", seconds: z <= 2 ? 600 : 300 },
      target: { kind, range: { low: z, high: z }, ramp: false },
    };
    return { label: `Z${z} · ${name}`, step };
  });
}

// ---- axes ----------------------------------------------------------------------------------

const TIME_STEPS = [60, 120, 300, 600, 900, 1200, 1800, 3600, 7200];

/** Time ticks from 0, at a round spacing giving at most `max` over `total` seconds. */
export function timeTicks(total: number, max: number): number[] {
  const every = TIME_STEPS.find((s) => total / s <= max) ?? 7200 * Math.ceil(total / 7200 / max);
  return Array.from({ length: Math.floor(total / every) + 1 }, (_, i) => i * every);
}

/** Seconds as h:mm for a time axis. */
export function clockLabel(s: number): string {
  const m = Math.round(s / 60);
  return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;
}

/** Intensity factor ticks from 0 up to `top`: every 25 %, or 50 % on a tall scale. */
export function intensityTicks(top: number): number[] {
  const every = top > 1.6 ? 0.5 : 0.25;
  return Array.from({ length: Math.floor(top / every + 1e-9) + 1 }, (_, i) => i * every);
}
