// Pace: time per distance, the reciprocal of speed. Foot sports read it per
// km or mile, rowing per 500 m and swimming per 100 m or 100 yd; a chart can
// pick any of these or follow the sport.

import type { Sport } from "../api/bindings";
import type { Units } from "./format";

/** A distance pace is given per; "auto" follows the sport and units. */
export type PaceUnit = "km" | "mi" | "500m" | "100m" | "100yd";
export type PaceChoice = PaceUnit | "auto";

export const PACE_UNITS: Readonly<Record<PaceUnit, { metres: number; label: string }>> = {
  km: { metres: 1000, label: "min/km" },
  mi: { metres: 1609.344, label: "min/mi" },
  "500m": { metres: 500, label: "min/500m" },
  "100m": { metres: 100, label: "min/100m" },
  "100yd": { metres: 91.44, label: "min/100yd" },
};

/** Choices in the order a setting offers them. */
export const PACE_CHOICES: readonly PaceChoice[] = ["auto", "km", "mi", "500m", "100m", "100yd"];

/** Slower than this (m/s) is standing still, and drawn as a gap. */
export const MIN_PACE_SPEED = 0.5;

/** The usual pace unit of a sport: per 500 m for rowing, per 100 m or yd for swimming, else per km or mile. */
export function defaultPaceUnit(sport: Sport | null | undefined, units: Units): PaceUnit {
  const imperial = units === "imperial";
  if (sport === "row") return "500m";
  if (sport === "swim") return imperial ? "100yd" : "100m";
  return imperial ? "mi" : "km";
}

/** The pace unit for a choice, following the sport for "auto" or an unknown choice. */
export function paceUnit(choice: PaceChoice | undefined, sport: Sport | null | undefined, units: Units): PaceUnit {
  return choice && choice !== "auto" && choice in PACE_UNITS ? choice : defaultPaceUnit(sport, units);
}

/** Seconds per unit distance from speeds in m/s; standing still is NaN. */
export function toPace(speed: Float32Array, unit: PaceUnit): Float32Array {
  const metres = PACE_UNITS[unit].metres;
  return speed.map((v) => (v >= MIN_PACE_SPEED ? metres / v : NaN));
}

/** A speed range (m/s) as a pace range, fastest first. */
export function paceRange(range: { from: number; to: number }, unit: PaceUnit): { from: number; to: number } {
  const metres = PACE_UNITS[unit].metres;
  return { from: metres / range.to, to: range.from > 0 ? metres / range.from : Infinity };
}
