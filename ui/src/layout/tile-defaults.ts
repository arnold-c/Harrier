// Tile settings per kind of activity. A tile on an activity page can keep
// its own settings for one sport, or one sport and sub-sport (say, power and
// cadence for indoor rides), which win over the page's settings for those
// activities. Stored in the `tile_defaults` setting as
// `{ "<sport>" | "<sport>/<sub-sport>": { "<page>#<tile>": config } }`.

import { get, writable } from "svelte/store";
import { api, inTauri } from "../api/client";
import type { Sport, Value } from "../api/bindings";
import { plain } from "./page";

export type TileConfig = Record<string, unknown>;
export type TileDefaults = Record<string, Record<string, TileConfig>>;

/** Who a tile's settings apply to: every activity (the page), a sport, or a sport and sub-sport. */
export type ConfigScope = "page" | "sport" | "sub_sport";

const SETTING = "tile_defaults";

const SUMMARY_SERIES = "builtin:activity-summary#tmxmmhw6ni";
const PLOTS_SERIES = "builtin:activity-plots#series";

/** Series settings of a built-in page's tile, without the lap table. */
function series(panels: string[][], extra: TileConfig = {}): TileConfig {
  return {
    colours: {},
    lap_table: false,
    layout: "stacked",
    pace_unit: "auto",
    panels,
    shade_zones: true,
    smoothing: 0,
    units: "watts",
    ...extra,
  };
}

/** Tile settings until the user saves their own: pace and power streams for runs and rows. */
export const DEFAULT_TILE_DEFAULTS: Readonly<TileDefaults> = {
  row: {
    [SUMMARY_SERIES]: series([["hr"], ["power", "xpower"], ["pace"], ["alt"], ["speed"]]),
  },
  run: {
    [PLOTS_SERIES]: series(
      [
        ["hr"],
        ["power", "xpower"],
        ["pace", "gap_pace"],
        ["alt"],
        ["cadence"],
        ["speed", "gap_speed"],
        ["grade"],
        ["stance_time"],
        ["stance_time_percent"],
        ["vertical_oscillation"],
      ],
      { lap_table: true, x_axis: "time" },
    ),
    [SUMMARY_SERIES]: series([["hr"], ["power", "xpower"], ["pace", "gap_pace"], ["alt"]]),
  },
};

export const tileDefaults = writable<TileDefaults>(plain(DEFAULT_TILE_DEFAULTS));

export async function loadTileDefaults(): Promise<void> {
  if (!inTauri()) return;
  const v = await api.settingsGet(SETTING);
  if (v && typeof v === "object" && !Array.isArray(v)) tileDefaults.set(v as unknown as TileDefaults);
}

/** The settings key of a tile: built-in pages and their user copies share one. */
export function tileKey(pageId: string, baseId: string | null, tileId: string): string {
  return `${baseId ?? pageId}#${tileId}`;
}

/** The kind key for a scope, or null when it does not apply to the activity. */
export function kindKey(scope: ConfigScope, a: { sport: Sport; sub_sport?: string | null }): string | null {
  if (scope === "sport") return a.sport;
  if (scope === "sub_sport") return a.sub_sport ? `${a.sport}/${a.sub_sport}` : null;
  return null;
}

/** The scope whose settings a tile uses for an activity. */
export function activeScope(defaults: TileDefaults, key: string, a: { sport: Sport; sub_sport?: string | null } | null): ConfigScope {
  if (!a) return "page";
  for (const scope of ["sub_sport", "sport"] as const) {
    const kind = kindKey(scope, a);
    if (kind && defaults[kind]?.[key]) return scope;
  }
  return "page";
}

/** A tile's settings for an activity: its sub-sport's, else its sport's, else the page's. */
export function effectiveConfig(defaults: TileDefaults, key: string, a: { sport: Sport; sub_sport?: string | null } | null, page: TileConfig): TileConfig {
  const scope = activeScope(defaults, key, a);
  const kind = a ? kindKey(scope, a) : null;
  return (kind && defaults[kind]?.[key]) || page;
}

/** Saves (or with null, clears) a tile's settings for one kind of activity. */
export async function setTileDefault(kind: string, key: string, config: TileConfig | null): Promise<void> {
  const next = plain(get(tileDefaults));
  const forKind = { ...(next[kind] ?? {}) };
  if (config) forKind[key] = plain(config);
  else delete forKind[key];
  if (Object.keys(forKind).length) next[kind] = forKind;
  else delete next[kind];
  tileDefaults.set(next);
  if (inTauri()) await api.settingsSet(SETTING, next as unknown as Value);
}
