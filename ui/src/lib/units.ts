// Unit preferences: a general system, overridden for a sport or for one of
// its sub-sports. Saved as `units` (the general system) and
// `units_overrides` (a list of overrides).

import type { Sport } from "../api/bindings";
import type { Units } from "./format";

/** Units for a sport, or for one of its sub-sports when `sub_sport` is set. */
export type UnitOverride = { sport: Sport; sub_sport: string | null; units: Units };

export type UnitPrefs = { general: Units; overrides: UnitOverride[] };

/** Units for a sport and sub-sport, or the general units without a sport. */
export type UnitsFor = (sport?: Sport | null, subSport?: string | null) => Units;

export const DEFAULT_UNIT_PREFS: UnitPrefs = { general: "metric", overrides: [] };

export const isUnits = (v: unknown): v is Units => v === "metric" || v === "imperial";

/** The override set for exactly this sport and sub-sport, if any. */
export function overrideFor(overrides: UnitOverride[], sport: Sport, subSport: string | null): Units | undefined {
  return overrides.find((o) => o.sport === sport && o.sub_sport === subSport)?.units;
}

/**
 * The units to show for a sport and sub-sport: the sub-sport's override,
 * else the sport's, else the general units. Without a sport, the general
 * units, for what belongs to no sport such as body weight.
 */
export function unitsFor(prefs: UnitPrefs, sport?: Sport | null, subSport?: string | null): Units {
  if (!sport) return prefs.general;
  return (subSport ? overrideFor(prefs.overrides, sport, subSport) : undefined) ?? overrideFor(prefs.overrides, sport, null) ?? prefs.general;
}

/**
 * Sets the override for a sport or sub-sport, replacing any it had;
 * `null` units remove it. Overrides stay sorted by sport, the sport's own
 * override before its sub-sports'.
 */
export function withOverride(overrides: UnitOverride[], sport: Sport, subSport: string | null, units: Units | null): UnitOverride[] {
  const sub = subSport || null;
  const rest = overrides.filter((o) => !(o.sport === sport && o.sub_sport === sub));
  const next = units ? [...rest, { sport, sub_sport: sub, units }] : rest;
  return next.sort((a, b) => a.sport.localeCompare(b.sport) || (a.sub_sport ?? "").localeCompare(b.sub_sport ?? ""));
}

/** Overrides as saved, dropping any entry that is not one. */
export function parseOverrides(raw: unknown): UnitOverride[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((o): o is UnitOverride => typeof o?.sport === "string" && isUnits(o.units) && (o.sub_sport == null || typeof o.sub_sport === "string"))
    .reduce<UnitOverride[]>((acc, o) => withOverride(acc, o.sport, o.sub_sport ?? null, o.units), []);
}
