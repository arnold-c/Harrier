// Display formatting. Values arrive in SI units; these convert for display.

import type { Sport, Unit } from "../api/bindings";

export type Units = "metric" | "imperial";

const KM_PER_MI = 1.609344;
const KG_PER_LB = 0.45359237;

const dash = "–";

export function duration(seconds: number | null | undefined): string {
  if (seconds == null || !isFinite(seconds)) return dash;
  const s = Math.round(seconds);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  const mm = String(m).padStart(h > 0 ? 2 : 1, "0");
  return h > 0 ? `${h}:${mm}:${String(sec).padStart(2, "0")}` : `${mm}:${String(sec).padStart(2, "0")}`;
}

/** A time difference with its sign: "+4.2 s", "−1:05". */
export function signedDuration(seconds: number | null | undefined): string {
  if (seconds == null || !isFinite(seconds)) return dash;
  const sign = seconds > 0 ? "+" : seconds < 0 ? "−" : "";
  const abs = Math.abs(seconds);
  return abs < 60 ? `${sign}${abs.toFixed(1)} s` : `${sign}${duration(abs)}`;
}

export function distance(metres: number | null | undefined, units: Units, digits = 1): string {
  if (metres == null || !isFinite(metres)) return dash;
  return units === "imperial"
    ? `${(metres / 1000 / KM_PER_MI).toFixed(digits)} mi`
    : `${(metres / 1000).toFixed(digits)} km`;
}

export function elevation(metres: number | null | undefined, units: Units): string {
  if (metres == null || !isFinite(metres)) return dash;
  return units === "imperial" ? `${Math.round(metres * 3.28084)} ft` : `${Math.round(metres)} m`;
}

/** Pace for foot sports, speed otherwise. */
export function speed(mps: number | null | undefined, units: Units, sport?: Sport | null): string {
  if (mps == null || !isFinite(mps) || mps <= 0) return dash;
  const foot = sport === "run" || sport === "walk" || sport === "hike";
  if (foot) {
    const perUnit = units === "imperial" ? (KM_PER_MI * 1000) / mps : 1000 / mps;
    return `${duration(perUnit)} /${units === "imperial" ? "mi" : "km"}`;
  }
  return units === "imperial" ? `${((mps * 3.6) / KM_PER_MI).toFixed(1)} mph` : `${(mps * 3.6).toFixed(1)} km/h`;
}

/** Reps in reserve from which a log says only "at least" (openGym's "4+"); RIR_CEILING in harrier-core. */
export const RIR_CEILING = 4;

/** A set's reps in reserve: "4+" at the ceiling or beyond, "–" when not logged. */
export function rirText(rir: number | null | undefined): string {
  if (rir == null) return "–";
  return rir >= RIR_CEILING ? `${+rir.toFixed(1)}+` : String(+rir.toFixed(1));
}

export function weight(kg: number | null | undefined, units: Units, digits = 1): string {
  if (kg == null || !isFinite(kg)) return dash;
  return units === "imperial" ? `${(kg / KG_PER_LB).toFixed(digits)} lb` : `${kg.toFixed(digits)} kg`;
}

/** Converts a weight typed in the user's units to kg. */
export function toKg(value: number, units: Units): number {
  return units === "imperial" ? value * KG_PER_LB : value;
}

export function fromKg(kg: number, units: Units): number {
  return units === "imperial" ? kg / KG_PER_LB : kg;
}

const CM_PER_IN = 2.54;

/** A height as typed: centimetres, or feet and inches such as 5'11". */
export function heightText(cm: number | null | undefined, units: Units): string {
  if (cm == null || !isFinite(cm) || cm <= 0) return "";
  if (units === "metric") return String(Math.round(cm));
  const inches = Math.round(cm / CM_PER_IN);
  return `${Math.floor(inches / 12)}'${inches % 12}"`;
}

/**
 * A typed height in cm: centimetres, or in imperial units feet and inches
 * (5'11", 5 ft 11 in, 5' 11) or inches alone (71). `null` when it cannot be
 * read.
 */
export function parseHeight(text: string, units: Units): number | null {
  const t = text.trim().replace(",", ".");
  if (units === "metric") {
    const cm = Number(t);
    return t && Number.isFinite(cm) && cm > 0 ? cm : null;
  }
  const feet = /^(\d+(?:\.\d+)?)\s*(?:'|ft)\s*(?:(\d+(?:\.\d+)?)\s*(?:"|in)?)?$/.exec(t);
  const inches = feet ? Number(feet[1]) * 12 + Number(feet[2] ?? 0) : /^\d+(?:\.\d+)?$/.test(t) ? Number(t) : NaN;
  return Number.isFinite(inches) && inches > 0 ? inches * CM_PER_IN : null;
}

/** Formats a metric value by its unit. */
export function metric(value: number | null | undefined, unit: Unit, units: Units, sport?: Sport | null): string {
  if (value == null || !isFinite(value)) return dash;
  switch (unit) {
    case "seconds":
      return duration(value);
    case "metres":
      return value >= 1000 ? distance(value, units) : elevation(value, units);
    case "metres_per_second":
      return speed(value, units, sport);
    case "kilograms":
      return weight(value, units, value >= 1000 ? 0 : 1);
    case "watts":
      return `${Math.round(value)} W`;
    case "watts_per_kg":
      return `${value.toFixed(2)} W/kg`;
    case "bpm":
      return `${Math.round(value)} bpm`;
    case "rpm":
      return `${Math.round(value)} rpm`;
    case "celsius":
      return `${value.toFixed(1)} °C`;
    case "percent":
      return `${value.toFixed(1)} %`;
    case "kilojoules":
      return `${Math.round(value)} kJ`;
    case "kilojoules_per_kg":
      return `${value.toFixed(1)} kJ/kg`;
    case "joules":
      return `${(value / 1000).toFixed(1)} kJ`;
    case "ratio":
      return value.toFixed(2);
    case "count":
      return String(Math.round(value));
    default:
      return value >= 100 ? String(Math.round(value)) : value.toFixed(1);
  }
}

export const SPORT_LABELS: Record<Sport, string> = {
  bike: "Bike",
  run: "Run",
  swim: "Swim",
  walk: "Walk",
  hike: "Hike",
  row: "Row",
  ski: "Ski",
  strength: "Strength",
  other: "Other",
};

/**
 * Common sub-sports per sport, by their FIT names so they match imported
 * files and sub-sport thresholds and zones. Any other name is allowed too.
 */
export const SUB_SPORTS: Record<Sport, string[]> = {
  bike: [
    "road",
    "mountain",
    "gravel_cycling",
    "commuting",
    "indoor_cycling",
    "virtual_activity",
    "cyclocross",
    "track_cycling",
    "downhill",
    "e_bike_fitness",
    "e_bike_mountain",
  ],
  run: ["street", "trail", "track", "treadmill", "indoor_running", "virtual_activity"],
  swim: ["lap_swimming", "open_water"],
  walk: ["casual_walking", "speed_walking", "indoor_walking"],
  hike: [],
  row: ["indoor_rowing"],
  ski: ["skate_skiing", "backcountry", "resort", "indoor_skiing"],
  strength: ["strength_training", "cardio_training", "flexibility_training"],
  other: ["yoga", "pilates", "elliptical", "stair_climbing"],
};

const SUB_SPORT_LABELS: Record<string, string> = {
  mountain: "Mountain bike",
  gravel_cycling: "Gravel",
  e_bike_fitness: "E-bike",
  e_bike_mountain: "E-MTB",
  virtual_activity: "Virtual",
};

/** A readable name for a FIT-style sub-sport: `open_water` → “Open water”. */
export function subSportLabel(sub: string): string {
  const words = sub.replace(/_/g, " ").trim();
  return SUB_SPORT_LABELS[sub] ?? words.charAt(0).toUpperCase() + words.slice(1);
}

/** Stores a typed sub-sport the way FIT names them: `Open water` → `open_water`. */
export function subSportKey(text: string): string {
  return text.trim().toLowerCase().replace(/[\s-]+/g, "_");
}

/**
 * The training zones a workout can target, numbered from 1 at the bottom
 * as in every zone set (see docs/zones.md). An activity names them after
 * its zone set in effect where it has one.
 */
export const WORKOUT_ZONES: { zone: number; label: string }[] = [
  { zone: 1, label: "Z1 Recovery" },
  { zone: 2, label: "Z2 Endurance" },
  { zone: 3, label: "Z3 Tempo" },
  { zone: 4, label: "Z4 Threshold" },
  { zone: 5, label: "Z5 VO2max" },
  { zone: 6, label: "Z6 Anaerobic" },
  { zone: 7, label: "Z7 Sprint" },
];

/** The place itself, without region and country: “Toronto, Ontario, CA” → “Toronto”. */
export function placeName(place: string): string {
  return place.split(",")[0].trim();
}

/** The region and country of a place: “Toronto, Ontario, CA” → “Ontario, CA”. */
export function placeRegion(place: string): string {
  return place.split(",").slice(1).map((p) => p.trim()).filter(Boolean).join(", ");
}

/** The places a route passes, short: “North York → Toronto”. */
export function placesSummary(places: string[]): string {
  return places.map(placeName).join(" → ");
}

export const SPORT_COLOURS: Record<Sport, string> = {
  bike: "#4e79a7",
  run: "#e15759",
  swim: "#76b7b2",
  walk: "#59a14f",
  hike: "#8cd17d",
  row: "#b07aa1",
  ski: "#9c755f",
  strength: "#f28e2b",
  other: "#bab0ac",
};

/** `YYYY-MM-DD` of a local date. */
export function isoDate(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

/** Parses `YYYY-MM-DD` as a local date. */
export function parseDate(s: string): Date {
  const [y, m, d] = s.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export function addDays(s: string, days: number): string {
  const d = parseDate(s);
  d.setDate(d.getDate() + days);
  return isoDate(d);
}

/** The activity's local start as a Date (in a fixed zone). */
export function localStart(startUtc: string, tzOffsetS: number): Date {
  return new Date(new Date(startUtc).getTime() + tzOffsetS * 1000);
}

/** "Sat 1 Feb 2026, 11:07" in the activity's own zone. */
export function activityTime(startUtc: string, tzOffsetS: number): string {
  const d = localStart(startUtc, tzOffsetS);
  return d.toLocaleString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    timeZone: "UTC",
  });
}

export function activityDate(startUtc: string, tzOffsetS: number): string {
  return localStart(startUtc, tzOffsetS).toISOString().slice(0, 10);
}
