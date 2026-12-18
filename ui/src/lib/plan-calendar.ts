// Plan calendars: what a plan's calendar shows and how far the adaptive
// planner plans for it, and the Plan tab's sub-pages.

import type { PlannedView, Sport } from "../api/bindings";
import { SPANS, type Span } from "./calendar";
import { addDays, duration } from "./format";

/** The Plan tab's pages: the adaptive plan and the manual planner. */
export type PlanPage = "adaptive" | "manual";

export const PLAN_PAGES: { page: PlanPage; label: string }[] = [
  { page: "adaptive", label: "Adaptive plan" },
  { page: "manual", label: "Manual planner" },
];

/** Whether the adaptive planner is on, and the page the Plan tab opens on. */
export type PlannerPrefs = { adaptive: boolean; defaultPage: PlanPage };

export const DEFAULT_PLANNER_PREFS: PlannerPrefs = { adaptive: true, defaultPage: "adaptive" };

/** Preferences from their stored settings, the defaults where unset or unknown. */
export function parsePlannerPrefs(adaptive: unknown, defaultPage: unknown): PlannerPrefs {
  return {
    adaptive: typeof adaptive === "boolean" ? adaptive : DEFAULT_PLANNER_PREFS.adaptive,
    defaultPage: PLAN_PAGES.some((p) => p.page === defaultPage) ? (defaultPage as PlanPage) : DEFAULT_PLANNER_PREFS.defaultPage,
  };
}

/** The pages the Plan tab offers, the default first; only the manual planner with the adaptive one off. */
export function planPages(prefs: PlannerPrefs): { page: PlanPage; label: string }[] {
  const pages = prefs.adaptive ? PLAN_PAGES : PLAN_PAGES.filter((p) => p.page === "manual");
  return [...pages].sort((a, b) => Number(b.page === prefs.defaultPage) - Number(a.page === prefs.defaultPage));
}

/** The page the Plan tab shows for a chosen page id: that page if offered, else the default one offered. */
export function planPage(id: string | undefined, prefs: PlannerPrefs = DEFAULT_PLANNER_PREFS): PlanPage {
  const pages = planPages(prefs);
  return pages.find((p) => p.page === id)?.page ?? pages[0].page;
}

/** Spans a plan calendar offers: all but the main calendar's single week. */
export const PLAN_SPANS = SPANS.filter((s) => s.span !== "week");

/** Days the adaptive planner solves for a span: its four-week limit for month views, else its setting. */
export function solveDays(span: Span): number | null {
  return span.endsWith("mo") ? 28 : null;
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
