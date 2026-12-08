// Calendar date ranges. Weeks start on Monday by default, with a setting to
// start them on Sunday or Saturday.

import { addDays, isoDate, parseDate } from "./format";

export type WeekStart = "mon" | "sun" | "sat";

const START_DAY: Record<WeekStart, number> = { sun: 0, mon: 1, sat: 6 };

/** The first day of the week holding `date`. */
export function weekOf(date: string, start: WeekStart): string {
  const d = parseDate(date);
  const back = (7 + d.getDay() - START_DAY[start]) % 7;
  return addDays(date, -back);
}

/** Whole weeks covering the month of `anchor`. */
export function monthRange(anchor: string, start: WeekStart): { from: string; to: string } {
  const d = parseDate(anchor);
  const first = isoDate(new Date(d.getFullYear(), d.getMonth(), 1));
  const last = isoDate(new Date(d.getFullYear(), d.getMonth() + 1, 0));
  return { from: weekOf(first, start), to: addDays(weekOf(last, start), 6) };
}

export function weekRange(anchor: string, start: WeekStart): { from: string; to: string } {
  const from = weekOf(anchor, start);
  return { from, to: addDays(from, 6) };
}

/** Short weekday names in display order. */
export function weekdayNames(start: WeekStart): string[] {
  const names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  return Array.from({ length: 7 }, (_, i) => names[(START_DAY[start] + i) % 7]);
}

/** Moves the anchor by months (month view) or weeks (week view). */
export function shift(anchor: string, mode: "month" | "week", by: number): string {
  if (mode === "week") return addDays(anchor, 7 * by);
  const d = parseDate(anchor);
  return isoDate(new Date(d.getFullYear(), d.getMonth() + by, 1));
}

export function monthTitle(anchor: string): string {
  return parseDate(anchor).toLocaleDateString(undefined, { month: "long", year: "numeric" });
}
