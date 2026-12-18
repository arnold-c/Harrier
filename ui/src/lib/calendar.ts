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

/**
 * How much a calendar shows: weeks from the anchor's week, which scroll a
 * week at a time, or the whole weeks covering months from the anchor's,
 * which scroll a month at a time.
 */
export type Span = "week" | "2w" | "4w" | "1mo" | "2mo" | "3mo";

export const SPANS: { span: Span; label: string }[] = [
  { span: "week", label: "Week" },
  { span: "2w", label: "2 weeks" },
  { span: "4w", label: "4 weeks" },
  { span: "1mo", label: "Month" },
  { span: "2mo", label: "2 months" },
  { span: "3mo", label: "3 months" },
];

const WEEKS: Partial<Record<Span, number>> = { week: 1, "2w": 2, "4w": 4 };
const MONTHS: Partial<Record<Span, number>> = { "1mo": 1, "2mo": 2, "3mo": 3 };

/** The first and the day after the last of the months a month span shows. */
function months(anchor: string, span: Span): { first: Date; next: Date } {
  const d = parseDate(anchor);
  const n = MONTHS[span] ?? 1;
  return { first: new Date(d.getFullYear(), d.getMonth(), 1), next: new Date(d.getFullYear(), d.getMonth() + n, 1) };
}

/** First and last day a calendar shows. */
export function spanRange(anchor: string, span: Span, start: WeekStart): { from: string; to: string } {
  const weeks = WEEKS[span];
  if (weeks) {
    const from = weekOf(anchor, start);
    return { from, to: addDays(from, 7 * weeks - 1) };
  }
  const { first, next } = months(anchor, span);
  return { from: weekOf(isoDate(first), start), to: addDays(weekOf(addDays(isoDate(next), -1), start), 6) };
}

/** The anchor `by` steps on: a week in week spans, a month in month spans. */
export function shiftSpan(anchor: string, span: Span, by: number): string {
  return shift(anchor, WEEKS[span] ? "week" : "month", by);
}

/** Whether a shown day is in the span itself, not a week's spill past its months. */
export function inSpan(date: string, anchor: string, span: Span): boolean {
  if (WEEKS[span]) return true;
  const { first, next } = months(anchor, span);
  return date >= isoDate(first) && date < isoDate(next);
}

/** Spans that can show days from more than one month, which shade alternate months to tell them apart. */
const SHADED: Span[] = ["2w", "4w", "2mo", "3mo"];

export type MonthShade = "active" | "other";

const monthIndex = (date: string) => {
  const d = parseDate(date);
  return d.getFullYear() * 12 + d.getMonth();
};

/**
 * How a shown day's month is shaded: like the anchor's (active) month, or
 * like the months between, alternating from it; null in spans that show
 * one month at most.
 */
export function monthShade(date: string, anchor: string, span: Span): MonthShade | null {
  if (!SHADED.includes(span)) return null;
  return (monthIndex(date) - monthIndex(anchor)) % 2 === 0 ? "active" : "other";
}

function shortDate(d: string, year: boolean): string {
  return parseDate(d).toLocaleDateString(undefined, { day: "numeric", month: "short", ...(year ? { year: "numeric" } : {}) });
}

function monthName(d: Date, year: boolean): string {
  return d.toLocaleDateString(undefined, { month: "long", ...(year ? { year: "numeric" } : {}) });
}

export function spanTitle(anchor: string, span: Span, start: WeekStart): string {
  if (WEEKS[span]) {
    const { from, to } = spanRange(anchor, span, start);
    return `${shortDate(from, from.slice(0, 4) !== to.slice(0, 4))} – ${shortDate(to, true)}`;
  }
  if (span === "1mo") return monthTitle(anchor);
  const { first, next } = months(anchor, span);
  const last = new Date(next.getFullYear(), next.getMonth() - 1, 1);
  return `${monthName(first, first.getFullYear() !== last.getFullYear())} – ${monthName(last, true)}`;
}

/** A day's number, with its month on the first day shown and on the 1st. */
export function dayLabel(date: string, first: boolean): string {
  const d = parseDate(date);
  return first || d.getDate() === 1 ? shortDate(date, false) : String(d.getDate());
}

/**
 * Horizontal wheel movement (a trackpad swipe, or shift and the wheel)
 * as whole steps through a calendar, carrying what is left over.
 */
export function wheelSteps(carried: number, delta: number, perStep = 80): { steps: number; carried: number } {
  const total = carried + delta;
  const steps = Math.trunc(total / perStep);
  return { steps, carried: total - steps * perStep };
}
