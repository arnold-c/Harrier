// Threshold kinds with their display units and input conversion, and the
// threshold in effect for a sport and date.

import type { Sport, Threshold, ThresholdKind } from "../api/bindings";

/**
 * Thresholds measured on an activity, offered for saving together (from
 * the same date and source, so they stay linked): an AeT test's heart rate
 * with the power and pace at it, or an AnT test's.
 */
export type ThresholdProposal = {
  title: string;
  detail: string;
  values: { kind: ThresholdKind; value: number }[];
  sport: Sport;
  sub_sport: string | null;
  date: string;
  /** Such as "aet_test:12" for activity 12. */
  source: string;
};
import type { Units } from "./format";

export const THRESHOLD_KINDS: { kind: ThresholdKind; label: string }[] = [
  { kind: "ftp", label: "FTP" },
  { kind: "cp", label: "Critical power" },
  { kind: "w_prime", label: "W′" },
  { kind: "lthr", label: "LTHR" },
  { kind: "max_hr", label: "Max HR" },
  { kind: "rest_hr", label: "Resting HR" },
  { kind: "threshold_pace", label: "Threshold pace" },
  { kind: "aet_hr", label: "AeT heart rate" },
  { kind: "aet_power", label: "AeT power" },
  { kind: "aet_pace", label: "AeT pace" },
];

/** Thresholds stored as a speed and typed as a pace. */
const isPace = (kind: ThresholdKind) => kind === "threshold_pace" || kind === "aet_pace";

/** The unit a threshold is typed in. */
export function inputUnit(kind: ThresholdKind, units: Units): string {
  switch (kind) {
    case "ftp":
    case "cp":
    case "aet_power":
      return "W";
    case "w_prime":
      return "kJ";
    case "threshold_pace":
    case "aet_pace":
      return units === "imperial" ? "min/mi" : "min/km";
    default:
      return "bpm";
  }
}

const METRES = { metric: 1000, imperial: 1609.344 };

/** Stored value (W, J, bpm, m/s) as typed text. */
export function toInput(kind: ThresholdKind, value: number, units: Units): string {
  if (kind === "w_prime") return (value / 1000).toFixed(1);
  if (isPace(kind)) {
    const secs = Math.round(METRES[units] / value);
    return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
  }
  return String(Math.round(value));
}

/** Typed text to the stored value; `null` when it cannot be read. */
export function fromInput(kind: ThresholdKind, text: string, units: Units): number | null {
  const t = text.trim();
  if (isPace(kind)) {
    const m = /^(\d+):(\d{1,2})$/.exec(t);
    const secs = m ? Number(m[1]) * 60 + Number(m[2]) : Number(t) * 60;
    return Number.isFinite(secs) && secs > 0 ? METRES[units] / secs : null;
  }
  const v = Number(t.replace(",", "."));
  if (!Number.isFinite(v) || v <= 0) return null;
  return kind === "w_prime" ? v * 1000 : v;
}

/** How well a threshold's sport fits: 2 for sport and sub-sport, 1 for the sport, 0 for all sports. */
function specificity(t: Threshold, sport: Sport | null, sub: string | null): number | null {
  if (t.sport === null) return 0;
  if (t.sport !== sport) return null;
  if (t.sub_sport === null) return 1;
  return t.sub_sport === sub ? 2 : null;
}

/**
 * The threshold of `kind` in effect on `date` for a sport (`null` for every
 * sport) and sub-sport, picked as the backend does: the most specific, then
 * the latest.
 */
export function thresholdInEffect(list: Threshold[], kind: ThresholdKind, sport: Sport | null, sub: string | null, date: string): Threshold | null {
  let best: { t: Threshold; spec: number } | null = null;
  for (const t of list) {
    const spec = t.kind === kind && t.valid_from <= date ? specificity(t, sport, sub) : null;
    if (spec === null) continue;
    if (!best || spec > best.spec || (spec === best.spec && t.valid_from > best.t.valid_from)) best = { t, spec };
  }
  return best?.t ?? null;
}

