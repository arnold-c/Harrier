// The banner above the Calendar and Activities tabs (an opt-in setting):
// the workouts on the calendar still to do today, or tomorrow's when
// today has none left. Only workouts on the calendar count, not the
// adaptive planner's unsaved suggestions.

import type { PlannedView } from "../api/bindings";
import { isoDate } from "./format";

/** What the banner shows: the day and its workouts. */
export type NextWorkout = { day: "today" | "tomorrow"; date: string; workouts: PlannedView[] };

/** Nothing left to do: an activity did it, or it was skipped. */
export function settled(v: PlannedView): boolean {
  return v.planned.status === "skipped" || v.planned.activity_id != null || v.compliance !== null;
}

/**
 * Today's workouts still to do; when today has none left (nothing
 * planned, or all done or skipped), tomorrow's not skipped. Null when
 * tomorrow has none either.
 */
export function nextWorkout(views: PlannedView[], today: string, tomorrow: string): NextWorkout | null {
  const on = (date: string) => views.filter((v) => v.planned.date === date);
  const pending = on(today).filter((v) => !settled(v));
  if (pending.length > 0) return { day: "today", date: today, workouts: pending };
  const next = on(tomorrow).filter((v) => v.planned.status !== "skipped");
  return next.length > 0 ? { day: "tomorrow", date: tomorrow, workouts: next } : null;
}

/** Today's and tomorrow's dates, in local time. */
export function todayAndTomorrow(now: Date = new Date()): [string, string] {
  const next = new Date(now);
  next.setDate(now.getDate() + 1);
  return [isoDate(now), isoDate(next)];
}

/** Whether two banners show the same, so a refresh leaves it alone. */
export function sameNext(a: NextWorkout | null, b: NextWorkout | null): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
