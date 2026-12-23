// A backup schedule picked field by field: minute, hour, day of the
// month, month and day of the week, each from a list of values cron
// accepts (crates/harrier-service/src/cron.rs), joined into the cron
// schedule the backend reads and described in words.

export type FieldKey = "minute" | "hour" | "day" | "month" | "weekday";

export interface Choice {
  value: string;
  label: string;
}

export type Fields = Record<FieldKey, string>;

export const FIELD_KEYS: FieldKey[] = ["minute", "hour", "day", "month", "weekday"];

export const FIELD_LABELS: Record<FieldKey, string> = {
  minute: "Minute",
  hour: "Hour",
  day: "Day of the month",
  month: "Month",
  weekday: "Day of the week",
};

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/** What the schedule starts as when turned on: every day at 03:00. */
export const DEFAULT_SCHEDULE = "0 3 * * *";

const pad = (n: number) => String(n).padStart(2, "0");
const range = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => from + i);

function ordinal(n: number): string {
  const tens = n % 100;
  if (tens >= 11 && tens <= 13) return `${n}th`;
  return `${n}${["th", "st", "nd", "rd"][n % 10] ?? "th"}`;
}

/** Each field's choices, all of them valid cron. */
export const CHOICES: Record<FieldKey, Choice[]> = {
  minute: [
    ...[5, 10, 15, 30].map((n) => ({ value: `*/${n}`, label: `Every ${n} minutes` })),
    ...range(0, 59).map((m) => ({ value: String(m), label: `:${pad(m)}` })),
  ],
  hour: [
    { value: "*", label: "Every hour" },
    ...[2, 3, 4, 6, 12].map((n) => ({ value: `*/${n}`, label: `Every ${n} hours` })),
    ...range(0, 23).map((h) => ({ value: String(h), label: `${pad(h)}:00–${pad(h)}:59` })),
  ],
  day: [
    { value: "*", label: "Every day" },
    ...range(1, 31).map((d) => ({ value: String(d), label: d > 28 ? `${ordinal(d)} (months that have one)` : ordinal(d) })),
  ],
  month: [{ value: "*", label: "Every month" }, ...MONTHS.map((m, i) => ({ value: String(i + 1), label: m }))],
  weekday: [
    { value: "*", label: "Any day of the week" },
    { value: "1-5", label: "Weekdays (Monday–Friday)" },
    { value: "0,6", label: "Weekends (Saturday, Sunday)" },
    ...WEEKDAYS.map((d, i) => ({ value: String(i), label: d })),
  ],
};

const MACROS: Record<string, string> = {
  "@hourly": "0 * * * *",
  "@daily": "0 0 * * *",
  "@midnight": "0 0 * * *",
  "@weekly": "0 0 * * 0",
  "@monthly": "0 0 1 * *",
  "@yearly": "0 0 1 1 *",
  "@annually": "0 0 1 1 *",
};

/** A schedule's five fields; null when it does not have five. */
export function splitCron(cron: string): Fields | null {
  const text = cron.trim();
  const parts = (MACROS[text.toLowerCase()] ?? text).split(/\s+/);
  if (parts.length !== 5) return null;
  const [minute, hour, day, month, weekday] = parts;
  return { minute, hour, day, month, weekday };
}

export function joinCron(fields: Fields): string {
  return FIELD_KEYS.map((k) => fields[k]).join(" ");
}

/**
 * A field's choices, with `current` among them: a schedule set before,
 * or on the server, may hold a value the lists don't offer.
 */
export function choicesFor(key: FieldKey, current: string): Choice[] {
  const choices = CHOICES[key];
  return choices.some((c) => c.value === current) ? choices : [{ value: current, label: `Custom (${current})` }, ...choices];
}

const label = (key: FieldKey, value: string) => CHOICES[key].find((c) => c.value === value)?.label;

/** When the minute and hour fields run, in words; null when they are not plain. */
function times(f: Fields): string | null {
  const minute = Number(f.minute);
  const plainMinute = /^\d+$/.test(f.minute);
  if (f.minute === "*" && f.hour === "*") return "every minute";
  if (f.minute.startsWith("*/") && f.hour === "*") return `every ${f.minute.slice(2)} minutes`;
  if (!plainMinute) return null;
  if (/^\d+$/.test(f.hour)) return `at ${pad(Number(f.hour))}:${pad(minute)}`;
  if (f.hour === "*") return `every hour at :${pad(minute)}`;
  if (f.hour.startsWith("*/")) return `every ${f.hour.slice(2)} hours at :${pad(minute)}`;
  return null;
}

/** Which days the schedule runs on, in words. */
function days(f: Fields): string | null {
  const day = f.day === "*" ? null : /^\d+$/.test(f.day) ? `on the ${ordinal(Number(f.day))}` : null;
  const weekday =
    f.weekday === "*" ? null : f.weekday === "1-5" ? "on weekdays" : f.weekday === "0,6" ? "at weekends" : /^[0-6]$/.test(f.weekday) ? `on ${WEEKDAYS[Number(f.weekday)]}s` : null;
  if ((f.day !== "*" && !day) || (f.weekday !== "*" && !weekday)) return null;
  // Cron runs on either when both are limited.
  const which = [day, weekday].filter(Boolean).join(" or ");
  return which || "every day";
}

/** The schedule in words, such as "Every day at 03:00"; null when it is too unusual to say. */
export function describe(cron: string): string | null {
  const f = splitCron(cron);
  if (!f) return null;
  const when = times(f);
  const on = days(f);
  const month = f.month === "*" ? "" : label("month", f.month);
  if (!when || !on || month === undefined) return null;
  // "Every hour at :00", not "Every day every hour at :00".
  const which = on === "every day" && !when.startsWith("at ") ? "" : on;
  const sentence = [which, month ? `in ${month}` : "", when].filter(Boolean).join(" ");
  return sentence[0].toUpperCase() + sentence.slice(1);
}
