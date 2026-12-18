// The sports the app offers: the built-in ones, which metrics, thresholds
// and zones know, and the user's own, each counting as a built-in sport.
// Every sport's name, colour and sub-sports can be changed, and built-in
// sports hidden from the pickers (they cannot be deleted, as activities and
// thresholds name them). Saved as the `sports` setting. Pure functions
// here; `sports.svelte.ts` holds the catalogue the app shows.

import type { Sport } from "../api/bindings";

export const BUILTIN_SPORTS: readonly Sport[] = ["bike", "run", "swim", "walk", "hike", "row", "ski", "strength", "other"];

export const DEFAULT_SPORT_LABELS: Readonly<Record<Sport, string>> = {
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

export const DEFAULT_SPORT_COLOURS: Readonly<Record<Sport, string>> = {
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

/**
 * Common sub-sports per sport, by their FIT names so they match imported
 * files and sub-sport thresholds and zones. Any other name is allowed too.
 */
export const DEFAULT_SUB_SPORTS: Readonly<Record<Sport, readonly string[]>> = {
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

/** Changes to a built-in sport; what is left out keeps its default. */
export type BuiltinChange = { label?: string; colour?: string; sub_sports?: string[]; hidden?: boolean };

/** A sport of the user's own, stored on activities by `key` beside its `base`. */
export type CustomSport = { key: string; label: string; colour: string; base: Sport; sub_sports: string[] };

/** The `sports` setting. */
export type SportSettings = { builtin: Partial<Record<Sport, BuiltinChange>>; custom: CustomSport[] };

export const NO_SPORT_SETTINGS: SportSettings = { builtin: {}, custom: [] };

/** A sport as the app shows it. `base` is the built-in sport it counts as (itself for a built-in one). */
export type SportDef = {
  key: string;
  label: string;
  colour: string;
  base: Sport;
  sub_sports: string[];
  builtin: boolean;
  hidden: boolean;
};

export function isBuiltinSport(key: string): key is Sport {
  return (BUILTIN_SPORTS as readonly string[]).includes(key);
}

const isColour = (v: unknown): v is string => typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v);
const strings = (v: unknown): string[] | undefined =>
  Array.isArray(v) ? [...new Set(v.filter((s): s is string => typeof s === "string" && s.trim() !== "").map((s) => s.trim()))] : undefined;

/** The setting as stored, keeping only what is well formed. */
export function parseSportSettings(raw: unknown): SportSettings {
  if (!raw || typeof raw !== "object") return NO_SPORT_SETTINGS;
  const r = raw as Record<string, unknown>;
  const builtin: Partial<Record<Sport, BuiltinChange>> = {};
  const given = r.builtin && typeof r.builtin === "object" ? (r.builtin as Record<string, unknown>) : {};
  for (const sport of BUILTIN_SPORTS) {
    const c = given[sport];
    if (!c || typeof c !== "object") continue;
    const g = c as Record<string, unknown>;
    const change: BuiltinChange = {};
    if (typeof g.label === "string" && g.label.trim()) change.label = g.label.trim();
    if (isColour(g.colour)) change.colour = g.colour;
    const subs = strings(g.sub_sports);
    if (subs) change.sub_sports = subs;
    if (g.hidden === true) change.hidden = true;
    if (Object.keys(change).length > 0) builtin[sport] = change;
  }
  const custom: CustomSport[] = [];
  for (const c of Array.isArray(r.custom) ? r.custom : []) {
    if (!c || typeof c !== "object") continue;
    const g = c as Record<string, unknown>;
    if (typeof g.key !== "string" || !g.key.trim() || isBuiltinSport(g.key) || custom.some((x) => x.key === g.key)) continue;
    if (typeof g.base !== "string" || !isBuiltinSport(g.base)) continue;
    custom.push({
      key: g.key,
      label: typeof g.label === "string" && g.label.trim() ? g.label.trim() : g.key,
      colour: isColour(g.colour) ? g.colour : DEFAULT_SPORT_COLOURS[g.base],
      base: g.base,
      sub_sports: strings(g.sub_sports) ?? [],
    });
  }
  return { builtin, custom };
}

/** Every sport, built-in ones first, with the user's changes applied. */
export function resolveSports(s: SportSettings): SportDef[] {
  const builtin = BUILTIN_SPORTS.map((key): SportDef => {
    const c = s.builtin[key] ?? {};
    return {
      key,
      label: c.label ?? DEFAULT_SPORT_LABELS[key],
      colour: c.colour ?? DEFAULT_SPORT_COLOURS[key],
      base: key,
      sub_sports: [...(c.sub_sports ?? DEFAULT_SUB_SPORTS[key])],
      builtin: true,
      hidden: c.hidden ?? false,
    };
  });
  const custom = s.custom.map((c): SportDef => ({ ...c, sub_sports: [...c.sub_sports], builtin: false, hidden: false }));
  return [...builtin, ...custom];
}

/** Changes a built-in sport; a change back to its default is dropped, so it follows later defaults. */
export function withBuiltinChange(s: SportSettings, sport: Sport, change: BuiltinChange): SportSettings {
  const next: BuiltinChange = { ...s.builtin[sport], ...change };
  if (next.label === DEFAULT_SPORT_LABELS[sport] || next.label === "") delete next.label;
  if (next.colour?.toLowerCase() === DEFAULT_SPORT_COLOURS[sport]) delete next.colour;
  if (next.sub_sports && sameList(next.sub_sports, DEFAULT_SUB_SPORTS[sport])) delete next.sub_sports;
  if (!next.hidden) delete next.hidden;
  const builtin = { ...s.builtin };
  if (Object.keys(next).length > 0) builtin[sport] = next;
  else delete builtin[sport];
  return { ...s, builtin };
}

/** A built-in sport back to its defaults. */
export function resetBuiltin(s: SportSettings, sport: Sport): SportSettings {
  const builtin = { ...s.builtin };
  delete builtin[sport];
  return { ...s, builtin };
}

const sameList = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** A key for a new sport from its name: "Sea kayak" → "sea_kayak", unique among `taken` and the built-in sports. */
export function sportKeyFor(label: string, taken: readonly string[]): string {
  const base = label.trim().toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "") || "sport";
  const used = new Set([...BUILTIN_SPORTS, ...taken]);
  if (!used.has(base)) return base;
  let n = 2;
  while (used.has(`${base}_${n}`)) n++;
  return `${base}_${n}`;
}

/** Adds a sport of the user's own, counting as `base`; returns the settings and its key. */
export function addCustomSport(s: SportSettings, label: string, base: Sport, colour?: string): { settings: SportSettings; key: string } {
  const key = sportKeyFor(label, s.custom.map((c) => c.key));
  const sport: CustomSport = { key, label: label.trim() || key, colour: colour ?? DEFAULT_SPORT_COLOURS[base], base, sub_sports: [] };
  return { settings: { ...s, custom: [...s.custom, sport] }, key };
}

export function updateCustomSport(s: SportSettings, key: string, change: Partial<Omit<CustomSport, "key">>): SportSettings {
  return { ...s, custom: s.custom.map((c) => (c.key === key ? { ...c, ...change, label: change.label?.trim() || c.label } : c)) };
}

export function removeCustomSport(s: SportSettings, key: string): SportSettings {
  return { ...s, custom: s.custom.filter((c) => c.key !== key) };
}

/** A sport's sub-sports with `sub` added at the end, or removed. */
export function withSubSport(list: readonly string[], sub: string, on: boolean): string[] {
  return on ? (list.includes(sub) || !sub ? [...list] : [...list, sub]) : list.filter((x) => x !== sub);
}

/** The settings with a sport's sub-sports replaced, for either kind of sport. */
export function withSubSports(s: SportSettings, key: string, subs: string[]): SportSettings {
  return isBuiltinSport(key) ? withBuiltinChange(s, key, { sub_sports: subs }) : updateCustomSport(s, key, { sub_sports: subs });
}

/** What an activity names its sport by. */
export type HasSport = { sport: Sport; custom_sport?: string | null };

/**
 * The key of an activity's sport among `defs`: its own sport while that is
 * defined, else its built-in one (a deleted own sport falls back to that).
 */
export function sportKeyOf(a: HasSport, defs: readonly SportDef[]): string {
  const own = a.custom_sport;
  return own && defs.some((d) => !d.builtin && d.key === own) ? own : a.sport;
}

/**
 * The patch that makes an activity of `key`'s sport: its built-in sport and
 * own sport, keeping a sub-sport only when the new sport lists it.
 */
export function sportPatch(
  key: string,
  defs: readonly SportDef[],
  subSport: string | null,
): { sport: Sport; custom_sport: string | null; sub_sport: string | null } | null {
  const def = defs.find((d) => d.key === key);
  if (!def) return null;
  return {
    sport: def.base,
    custom_sport: def.builtin ? null : def.key,
    sub_sport: subSport !== null && def.sub_sports.includes(subSport) ? subSport : null,
  };
}
