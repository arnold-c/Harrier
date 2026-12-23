// Pace: time per distance, the reciprocal of speed. Foot sports read it per
// km or mile, rowing per 500 m and swimming per 100 m or 100 yd; a chart can
// pick any of these or follow the sport.
//
// How each sport's speed reads (as speed, or as pace per a distance) can be
// set per sport and sub-sport, the user's own sports included, saved as
// `speed_display`. Without a setting a sport reads as above, or as speed.

import { writable } from "svelte/store";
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

/** How a sport's speed reads: as speed, or as pace per a distance. */
export type SpeedShow = "speed" | PaceUnit;

/** Every way a sport's speed can read, in the order a setting offers them. */
export const SPEED_SHOWS: readonly SpeedShow[] = ["speed", "km", "mi", "500m", "100m", "100yd"];

/** How a sport, or one of its sub-sports, reads; `sport` is a sport's key, built-in or the user's own. */
export type SpeedOverride = { sport: string; sub_sport: string | null; show: SpeedShow };

/** What decides how a speed reads: a built-in sport, or an activity's sports. */
export type SpeedOf = Sport | { sport: Sport; sub_sport?: string | null; custom_sport?: string | null } | null | undefined;

const isSpeedShow = (v: unknown): v is SpeedShow => typeof v === "string" && (SPEED_SHOWS as readonly string[]).includes(v);

/** The saved settings, kept here as well so formatting reads them without a store. */
export const speedOverrides = writable<SpeedOverride[]>([]);
let current: SpeedOverride[] = [];
speedOverrides.subscribe((list) => (current = list));

/** The usual pace unit of a sport: per 500 m for rowing, per 100 m or yd for swimming, else per km or mile. */
export function defaultPaceUnit(sport: Sport | null | undefined, units: Units): PaceUnit {
  const imperial = units === "imperial";
  if (sport === "row") return "500m";
  if (sport === "swim") return imperial ? "100yd" : "100m";
  return imperial ? "mi" : "km";
}

/** How a built-in sport reads without a setting: foot sports, swimming and rowing as pace, others as speed. */
export function defaultSpeedShow(sport: Sport | null | undefined, units: Units): SpeedShow {
  const pace = sport === "run" || sport === "walk" || sport === "hike" || sport === "swim" || sport === "row";
  return pace ? defaultPaceUnit(sport, units) : "speed";
}

function parts(of: SpeedOf): { keys: string[]; sub: string | null; base: Sport | null } {
  if (!of) return { keys: [], sub: null, base: null };
  if (typeof of === "string") return { keys: [of], sub: null, base: of };
  const keys = of.custom_sport ? [of.custom_sport, of.sport] : [of.sport];
  return { keys, sub: of.sub_sport ?? null, base: of.sport };
}

/**
 * How a speed reads: the setting for the sport's sub-sport, else for the
 * sport; for one of the user's own sports, then those of the built-in
 * sport it counts as; else the built-in sport's default.
 */
export function speedShow(of: SpeedOf, units: Units, overrides: readonly SpeedOverride[] = current): SpeedShow {
  const { keys, sub, base } = parts(of);
  const find = (key: string, s: string | null) => overrides.find((o) => o.sport === key && o.sub_sport === s)?.show;
  for (const key of keys) {
    const found = (sub ? find(key, sub) : undefined) ?? find(key, null);
    if (found) return found;
  }
  return defaultSpeedShow(base, units);
}

/** The pace unit of a sport: its setting when it reads as pace, else its usual pace unit. */
export function sportPaceUnit(of: SpeedOf, units: Units, overrides: readonly SpeedOverride[] = current): PaceUnit {
  const show = speedShow(of, units, overrides);
  return show === "speed" ? defaultPaceUnit(parts(of).base, units) : show;
}

/** The pace unit of a sport and sub-sport, as thresholds and zone sets name them (`null` for every sport). */
export function scopePaceUnit(sport: Sport | null, subSport: string | null, units: Units): PaceUnit {
  return sportPaceUnit(sport ? { sport, sub_sport: subSport } : null, units);
}

/** The pace unit for a choice, following the sport for "auto" or an unknown choice. */
export function paceUnit(choice: PaceChoice | undefined, of: SpeedOf, units: Units): PaceUnit {
  return choice && choice !== "auto" && choice in PACE_UNITS ? choice : sportPaceUnit(of, units);
}

/**
 * Sets the setting for a sport or sub-sport, replacing any it had; `null`
 * removes it. Settings stay sorted by sport, the sport's own before its
 * sub-sports'.
 */
export function withSpeedOverride(list: readonly SpeedOverride[], sport: string, subSport: string | null, show: SpeedShow | null): SpeedOverride[] {
  const sub = subSport || null;
  const rest = list.filter((o) => !(o.sport === sport && o.sub_sport === sub));
  const next = show ? [...rest, { sport, sub_sport: sub, show }] : rest;
  return next.sort((a, b) => a.sport.localeCompare(b.sport) || (a.sub_sport ?? "").localeCompare(b.sub_sport ?? ""));
}

/** Settings as saved, dropping any entry that is not one. */
export function parseSpeedOverrides(raw: unknown): SpeedOverride[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((o): o is SpeedOverride => typeof o?.sport === "string" && isSpeedShow(o.show) && (o.sub_sport == null || typeof o.sub_sport === "string"))
    .reduce<SpeedOverride[]>((acc, o) => withSpeedOverride(acc, o.sport, o.sub_sport ?? null, o.show), []);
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
