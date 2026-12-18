// Plan calendars: the days a plan's calendar shows, two weeks or a month
// at a time, and its sub-pages on the Plan tab.

import type { PlannedView, Sport } from "../api/bindings";
import { shiftSpan as shiftCalendar, spanRange as calendarRange, spanTitle as calendarTitle, type WeekStart } from "./calendar";
import { addDays, duration, parseDate } from "./format";

/** The Plan tab's pages: the adaptive plan, then the manual planner. */
export type PlanPage = "adaptive" | "manual";

export const PLAN_PAGES: { page: PlanPage; label: string }[] = [
  { page: "adaptive", label: "Adaptive plan" },
  { page: "manual", label: "Manual planner" },
];

/** A page id as the Plan tab shows it, the adaptive plan unless another is chosen. */
export function planPage(id: string | undefined): PlanPage {
  return PLAN_PAGES.some((p) => p.page === id) ? (id as PlanPage) : "adaptive";
}

/** How much a plan calendar shows: two weeks from its anchor, or the anchor's month. */
export type PlanSpan = "2w" | "1mo";

export const PLAN_SPANS: { span: PlanSpan; label: string }[] = [
  { span: "2w", label: "2 weeks" },
  { span: "1mo", label: "Month" },
];

/** Days the adaptive planner solves for a span: four weeks for a month, else its setting. */
export function solveDays(span: PlanSpan): number | null {
  return span === "1mo" ? 28 : null;
}

/** One thing on a plan calendar's day. */
export type CalendarEntry = {
  key: string;
  date: string;
  label: string;
  /** A second line, such as a second session. */
  sub?: string;
  /** Duration or load. */
  detail?: string;
  sport: Sport | null;
  /** Suggested rather than fixed. */
  dashed?: boolean;
  tags?: { text: string; kind: string }[];
  title?: string;
};

/** Every day from `from` to `to`. */
export function daysBetween(from: string, to: string): string[] {
  const out: string[] = [];
  for (let d = from; d <= to; d = addDays(d, 1)) out.push(d);
  return out;
}

/** First and last day shown: 14 days from `anchor`, or whole weeks covering its month. */
export function spanRange(anchor: string, span: PlanSpan, weekStart: WeekStart): { from: string; to: string } {
  return span === "2w" ? { from: anchor, to: addDays(anchor, 13) } : calendarRange(anchor, "1mo", weekStart);
}

/** The anchor `by` spans on. */
export function shiftSpan(anchor: string, span: PlanSpan, by: number): string {
  return span === "2w" ? addDays(anchor, 14 * by) : shiftCalendar(anchor, "1mo", by);
}

export function spanTitle(anchor: string, span: PlanSpan, weekStart: WeekStart): string {
  if (span === "1mo") return calendarTitle(anchor, "1mo", weekStart);
  const { from, to } = spanRange(anchor, span, weekStart);
  const day = (d: string) => parseDate(d).toLocaleDateString(undefined, { day: "numeric", month: "short" });
  return `${day(from)} – ${day(to)}`;
}

/** Planned workouts as calendar entries, keyed by day, workout and place in the day. */
export function plannedEntries(views: PlannedView[]): CalendarEntry[] {
  const seen = new Map<string, number>();
  return views.map((v) => {
    const base = `${v.planned.date}|${v.planned.workout_id ?? v.workout.name}`;
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    const e = v.estimate;
    const load = v.workout.sport === "strength" ? e.session_rpe_load : e.tss;
    const time = v.planned.time ? `${v.planned.time.slice(0, 5)} ` : "";
    return {
      key: `${base}|${n}`,
      date: v.planned.date,
      label: `${time}${v.workout.name}`,
      detail: `${duration(e.duration_s)}${load > 0 ? ` · ${Math.round(load)}` : ""}`,
      sport: v.workout.sport,
      title: `${v.workout.name}: click to see the workout`,
    };
  });
}

/** `items` by their date. */
export function byDate<T extends { date: string }>(items: T[]): Map<string, T[]> {
  const out = new Map<string, T[]>();
  for (const it of items) out.set(it.date, [...(out.get(it.date) ?? []), it]);
  return out;
}
