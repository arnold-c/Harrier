// Plan editing helpers: new phases and slots, the week pattern as text,
// and a plan's weeks and dates. A plan's weeks run from its start day,
// whatever weekday that is, as in crates/harrier-workout/src/plan.rs.

import type { LiftingApp, LiftingExport, PhaseKind, PlanPhase, PlanSlot, PlanSpec, PlanTemplate } from "../api/bindings";
import { addDays, isoDate, parseDate } from "./format";

/** What the plan editor hands its save actions. */
export type PlanDraft = { spec: PlanSpec; start: string | null; eventId: number | null };

/** A save button the plan editor shows; the caller decides what it does. */
export type PlanAction = {
  label: string;
  title?: string;
  primary?: boolean;
  danger?: boolean;
  run: (d: PlanDraft) => Promise<void> | void;
};

export const PHASE_KINDS: { kind: PhaseKind; label: string }[] = [
  { kind: "base", label: "Base" },
  { kind: "build", label: "Build" },
  { kind: "peak", label: "Peak" },
  { kind: "taper", label: "Taper" },
  { kind: "race", label: "Race" },
  { kind: "recovery", label: "Recovery" },
  { kind: "transition", label: "Transition" },
];

export const DAY_NAMES = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

export function newSlot(workoutId: string, day = 1, week: number | null = null): PlanSlot {
  return { day, time: null, workout_id: workoutId, progress: true, week };
}

/** Weeks in a phase's rotation of slots; 1 when it repeats every week. */
export function cycleOf(phase: PlanPhase): number {
  return Math.max(1, phase.cycle ?? 1);
}

/** The week of the rotation a slot falls in, or null for every week. */
export function slotWeek(phase: PlanPhase, slot: PlanSlot): number | null {
  const w = slot.week ?? null;
  return cycleOf(phase) > 1 && w !== null && w >= 1 && w <= cycleOf(phase) ? w : null;
}

/** Whether a slot falls in week `week` of its phase (from 0), as the backend lays it out. */
export function runsIn(phase: PlanPhase, slot: PlanSlot, week: number): boolean {
  const w = slotWeek(phase, slot);
  return w === null || week % cycleOf(phase) === w - 1;
}

/**
 * The phase with a rotation of `cycle` weeks. Starting a rotation puts
 * every slot in its week 1; in a shorter rotation, slots for weeks past it
 * go to week 1; with none, slots fall every week.
 */
export function withCycle(phase: PlanPhase, cycle: number): PlanPhase {
  const n = Math.max(1, Math.floor(cycle) || 1);
  const week = (s: PlanSlot): number | null => {
    if (n === 1) return null;
    if (cycleOf(phase) === 1) return 1;
    const w = s.week ?? null;
    return w !== null && w > n ? 1 : w;
  };
  return { ...phase, cycle: n, slots: phase.slots.map((s) => ({ ...s, week: week(s) })) };
}

/** The phase with slots `slots` (indices) moved to rotation week `week`, or every week for null. */
export function moveToWeek(phase: PlanPhase, slots: number[], week: number | null): PlanPhase {
  return { ...phase, slots: phase.slots.map((s, i) => (slots.includes(i) ? { ...s, week } : s)) };
}

/** A phase's slots by rotation week: every week first, then week 1, 2…; indices into its slots. */
export function rotationGroups(phase: PlanPhase): { week: number | null; label: string; slots: number[] }[] {
  const weeks = cycleOf(phase) > 1 ? Array.from({ length: cycleOf(phase) }, (_, i) => i + 1) : [];
  return [null, ...weeks].map((week) => ({
    week,
    label: week === null ? "Every week" : `Week ${week}`,
    slots: phase.slots.flatMap((s, i) => (slotWeek(phase, s) === week ? [i] : [])),
  }));
}

export function newPhase(kind: PhaseKind = "base"): PlanPhase {
  return {
    name: PHASE_KINDS.find((k) => k.kind === kind)?.label ?? "Phase",
    kind,
    weeks: 4,
    pattern: [1, 1, 1, 0.6],
    volume_pct: 5,
    intensity_pct: 0,
    cycle: 1,
    slots: [],
  };
}

export function newSpec(name = "New plan"): PlanSpec {
  return { name, description: "", phases: [newPhase()] };
}

export function patternText(p: number[]): string {
  return p.join(", ");
}

/** "1, 1, 1, 0.6" as factors, or null when any is not a number of at least 0. */
export function parsePattern(text: string): number[] | null {
  const parts = text.split(",").map((s) => s.trim()).filter(Boolean);
  if (parts.length === 0) return null;
  const nums = parts.map(Number);
  return nums.every((n) => Number.isFinite(n) && n >= 0) ? nums : null;
}

export function totalWeeks(spec: PlanSpec): number {
  return spec.phases.reduce((n, p) => n + p.weeks, 0);
}

/** The Monday of a date's week. */
export function mondayOf(date: string): string {
  const d = parseDate(date);
  return addDays(date, -((d.getDay() + 6) % 7));
}

/** A plan's last day for a start. */
export function planEnd(spec: PlanSpec, start: string): string {
  return addDays(start, totalWeeks(spec) * 7 - 1);
}

/** The start that makes `end` (an event) the plan's last day. */
export function startForEnd(spec: PlanSpec, end: string): string {
  return addDays(end, -Math.max(0, totalWeeks(spec) * 7 - 1));
}

/** Weekday of a date as slots number them, 0 for Monday. */
export function weekdayOf(date: string): number {
  return (parseDate(date).getDay() + 6) % 7;
}

/** One row per week of the plan: its first day, phase and volume factor before progression. */
export function weeksOf(spec: PlanSpec, start: string): { start: string; phase: string; factor: number }[] {
  let first = start;
  const out: { start: string; phase: string; factor: number }[] = [];
  for (const p of spec.phases) {
    for (let w = 0; w < p.weeks; w++) {
      out.push({ start: first, phase: p.name, factor: p.pattern.length ? p.pattern[w % p.pattern.length] : 1 });
      first = addDays(first, 7);
    }
  }
  return out;
}

/** Labels for a plan's calendar: where each phase starts, and its easier weeks. */
export function phaseMarks(spec: PlanSpec, start: string): { date: string; text: string }[] {
  return weeksOf(spec, start).flatMap((w, i, all) => {
    const starts = i === 0 || all[i - 1].phase !== w.phase;
    const easy = w.factor < 1 ? `recovery week ×${w.factor}` : "";
    const text = [starts ? `${w.phase} starts` : "", easy].filter(Boolean).join(" · ");
    return text ? [{ date: w.start, text }] : [];
  });
}

/** What a template is: built in, a custom one saved over a built-in, or the user's own. */
export function templateKind(t: PlanTemplate): "built-in" | "edited built-in" | "custom" {
  return t.builtin ? "built-in" : t.replaces ? "edited built-in" : "custom";
}

/** The name offered for a copy of something named `original`, renamed `current` in its editor. */
export function copyName(original: string, current: string): string {
  return current.trim() && current !== original ? current : `${original} (copy)`;
}

/** The template with id `id`, or the one saved over it when `id` is a built-in's. */
export function findTemplate(templates: PlanTemplate[], id: string | null | undefined): PlanTemplate | undefined {
  return templates.find((t) => t.id === id) ?? templates.find((t) => t.replaces === id);
}

/** Where a phase's weekly slot sits in a plan's phases. */
export type SlotRef = { phase: number; slot: number };

/**
 * The slot a plan laid out from `start` puts workout `workoutId` on
 * `date` (at `time`) from, or null when none does.
 */
export function slotOf(spec: PlanSpec, start: string, date: string, workoutId: string, time: string | null): SlotRef | null {
  const days = Math.round((parseDate(date).getTime() - parseDate(start).getTime()) / 86_400_000);
  if (days < 0) return null;
  let week = Math.floor(days / 7);
  const day = weekdayOf(date);
  for (const [phase, p] of spec.phases.entries()) {
    if (week < p.weeks) {
      const slot = p.slots.findIndex(
        (s) => s.day === day && s.workout_id === workoutId && (s.time ?? null) === time && runsIn(p, s, week),
      );
      return slot >= 0 ? { phase, slot } : null;
    }
    week -= p.weeks;
  }
  return null;
}

export function today(): string {
  return isoDate(new Date());
}

/** The gym apps a plan's strength sessions export to, and how each imports the file. */
export const LIFTING_APPS: { app: LiftingApp; label: string; import: string }[] = [
  {
    app: "opengym",
    label: "openGym",
    import:
      "In openGym: Plan → share (top right) → Import a plan file, with the schedule. Then start the programme under Plan → Programmes.",
  },
  {
    app: "liftosaur",
    label: "Liftosaur",
    import: "In Liftosaur: Settings → Import program from JSON file.",
  },
];

/** The suggested file name for a plan exported to `app`, without characters file systems refuse. */
export function liftingFileName(planName: string, app: LiftingApp): string {
  const label = LIFTING_APPS.find((a) => a.app === app)?.label ?? app;
  const name = planName.replace(/[\\/:*?"<>|]/g, "-").trim() || "Plan";
  return `${name} (${label}).json`;
}

/** What to tell after an export: what was written, what the app could not take, and how to import it. */
export function liftingSummary(r: LiftingExport, app: LiftingApp): string {
  const how = LIFTING_APPS.find((a) => a.app === app)?.import ?? "";
  const s = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
  return [`${s(r.sessions, "session")} over ${s(r.weeks, "week")}, saved to ${r.path}.`, ...r.notes, how]
    .filter(Boolean)
    .join("\n\n");
}
