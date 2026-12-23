// Zone bounds as rules: a percentage of a threshold (or of heart rate
// reserve, or CP30), or a fixed value. Works out values as
// `Profile::bound_value` does, so the zone editor can show and take bounds
// in bpm, W or pace.

import type { Sport, Threshold, ThresholdKind, ZoneBound, ZoneKind, ZoneRef } from "../api/bindings";
import type { Units } from "./format";
import type { PaceUnit } from "./pace";
import { THRESHOLD_KINDS, fromInput, inputUnit, thresholdInEffect, toInput } from "./thresholds";

/** What a kind's rules can take a percentage of. */
export const ZONE_REFS: Record<ZoneKind, ZoneRef[]> = {
  hr: ["lthr", "aet_hr", "max_hr", "hrr", "rest_hr"],
  power: ["ftp", "cp", "cp30", "aet_power"],
  pace: ["threshold_pace", "aet_pace"],
};

const DERIVED: Partial<Record<ZoneRef, { label: string; needs: ThresholdKind[] }>> = {
  hrr: { label: "HRR", needs: ["max_hr", "rest_hr"] },
  cp30: { label: "CP30", needs: ["cp", "w_prime"] },
};

export function refLabel(r: ZoneRef): string {
  return DERIVED[r]?.label ?? THRESHOLD_KINDS.find((t) => t.kind === r)?.label ?? r;
}

/** The thresholds a reference is worked out from. */
export function refThresholds(r: ZoneRef): ThresholdKind[] {
  return DERIVED[r]?.needs ?? [r as ThresholdKind];
}

/** Every threshold a set of bounds needs. */
export function neededThresholds(bounds: ZoneBound[]): ThresholdKind[] {
  return [...new Set(bounds.flatMap((b) => (isFixed(b) ? [] : refThresholds(b.of))))];
}

export function isFixed(b: ZoneBound): b is { value: number } {
  return typeof (b as { value?: number }).value === "number";
}

/** A threshold typed in the same unit as a kind's values. */
const UNIT_OF: Record<ZoneKind, ThresholdKind> = { hr: "lthr", power: "ftp", pace: "threshold_pace" };

/** A kind's unit; a pace in `pace`, the sport's (see `scopePaceUnit`), else per km or mile. */
export function kindUnit(kind: ZoneKind, units: Units, pace?: PaceUnit): string {
  return inputUnit(UNIT_OF[kind], units, pace);
}

/** A value as typed: bpm, W, or a pace; blank for a pace of nothing. */
export function valueText(kind: ZoneKind, value: number, units: Units, pace?: PaceUnit): string {
  return kind === "pace" && value <= 0 ? "" : toInput(UNIT_OF[kind], value, units, pace);
}

export function parseValue(kind: ZoneKind, text: string, units: Units, pace?: PaceUnit): number | null {
  return fromInput(UNIT_OF[kind], text, units, pace);
}

/** Where values are worked out: the thresholds in effect for a sport on a date. */
export type Where = { thresholds: Threshold[]; sport: Sport | null; sub: string | null; date: string };

function threshold(kind: ThresholdKind, w: Where): number | null {
  return thresholdInEffect(w.thresholds, kind, w.sport, w.sub, w.date)?.value ?? null;
}

/** A reference's value, or null when a threshold it needs is missing. */
export function refValue(r: ZoneRef, w: Where): number | null {
  const [a, b] = refThresholds(r).map((k) => threshold(k, w));
  if (a === null || (b !== undefined && b === null)) return null;
  if (r === "hrr") return a - b!;
  if (r === "cp30") return a + b! / 1800;
  return a;
}

/** What a percentage of a reference starts from: resting HR for the reserve. */
function base(r: ZoneRef, w: Where): number | null {
  return r === "hrr" ? threshold("rest_hr", w) : 0;
}

/** A bound's value, or null when a threshold it needs is missing. */
export function boundValue(b: ZoneBound, w: Where): number | null {
  if (isFixed(b)) return b.value;
  const ref = refValue(b.of, w);
  const from = base(b.of, w);
  return ref === null || from === null ? null : from + (b.percent / 100) * ref;
}

/** The percentage of `of` (to 0.1) that gives `value`, or null. */
export function percentFor(of: ZoneRef, value: number, w: Where): number | null {
  const ref = refValue(of, w);
  const from = base(of, w);
  return ref === null || from === null || ref <= 0 ? null : Math.round(((value - from) / ref) * 1000) / 10;
}

/** A bound in words: "80% AeT HR" or "150 bpm". */
export function boundText(b: ZoneBound, kind: ZoneKind, units: Units, pace?: PaceUnit): string {
  if (isFixed(b)) return b.value <= 0 ? "0" : `${valueText(kind, b.value, units, pace)} ${kindUnit(kind, units, pace)}`;
  return `${b.percent}% ${refLabel(b.of)}`;
}
