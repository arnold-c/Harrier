// The sports catalogue the app shows (see sports.ts): reactive, so lists,
// pickers and chips follow changes made in Settings → Sports at once.
// `SPORT_LABELS`, `SPORT_COLOURS` and `SUB_SPORTS` hold the built-in
// sports with the user's changes; the activity helpers also know the
// user's own sports.

import { api, inTauri } from "../api/client";
import type { Sport, Value } from "../api/client";
import { bumpPalette } from "./palette";
import {
  BUILTIN_SPORTS,
  DEFAULT_SPORT_COLOURS,
  DEFAULT_SPORT_LABELS,
  DEFAULT_SUB_SPORTS,
  NO_SPORT_SETTINGS,
  parseSportSettings,
  resolveSports,
  sportKeyOf,
} from "./sports";
import type { HasSport, SportDef, SportSettings } from "./sports";

export const SPORT_LABELS: Record<Sport, string> = $state({ ...DEFAULT_SPORT_LABELS });
export const SPORT_COLOURS: Record<Sport, string> = $state({ ...DEFAULT_SPORT_COLOURS });
export const SUB_SPORTS: Record<Sport, string[]> = $state(
  Object.fromEntries(BUILTIN_SPORTS.map((s) => [s, [...DEFAULT_SUB_SPORTS[s]]])) as Record<Sport, string[]>,
);

/** The saved settings and every sport resolved from them, built-in ones first. */
export const sports: { settings: SportSettings; all: SportDef[] } = $state({
  settings: NO_SPORT_SETTINGS,
  all: resolveSports(NO_SPORT_SETTINGS),
});

/** Shows `s` everywhere from now on. */
export function applySportSettings(s: SportSettings): void {
  const all = resolveSports(s);
  sports.settings = s;
  sports.all = all;
  for (const d of all) {
    if (!d.builtin) continue;
    SPORT_LABELS[d.base] = d.label;
    SPORT_COLOURS[d.base] = d.colour;
    SUB_SPORTS[d.base] = d.sub_sports;
  }
  bumpPalette();
}

export async function restoreSports(): Promise<void> {
  applySportSettings(parseSportSettings(await api.settingsGet("sports")));
}

export async function saveSports(s: SportSettings): Promise<void> {
  applySportSettings(s);
  if (inTauri()) await api.settingsSet("sports", s as unknown as Value);
}

export function sportDef(key: string): SportDef | undefined {
  return sports.all.find((d) => d.key === key);
}

/** The key of an activity's sport: its own sport, else its built-in one. */
export function activitySportKey(a: HasSport): string {
  return sportKeyOf(a, sports.all);
}

export function activitySportLabel(a: HasSport): string {
  return sportDef(activitySportKey(a))?.label ?? SPORT_LABELS[a.sport] ?? a.sport;
}

export function activitySportColour(a: HasSport): string {
  return sportDef(activitySportKey(a))?.colour ?? SPORT_COLOURS[a.sport] ?? "var(--muted)";
}

/** A sport's sub-sports, by its key. */
export function subSportsOf(key: string): string[] {
  return sportDef(key)?.sub_sports ?? [];
}

/** The sports a picker offers: those not hidden, and `current` even when it is. */
export function pickableSports(current?: string | null): SportDef[] {
  return sports.all.filter((d) => !d.hidden || d.key === current);
}
