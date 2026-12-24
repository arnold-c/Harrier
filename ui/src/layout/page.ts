// The page model. A page is a JSON document: the tab, a name and a grid of
// tiles, each with a chart type, its config and a grid position. Built-in
// pages are the same JSON. Every page carries a schema version, upgraded
// here before use.

import type { Value } from "../api/bindings";
import type { AnyChart, JSONSchema } from "../charts/types";
import type { PageTab } from "../state/context";

export const PAGE_TABS: PageTab[] = ["activities", "overview", "segments"];

export const PAGE_SCHEMA = 1;
export const COLUMNS = 12;

export type Tile = {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  chart: string;
  config: Record<string, unknown>;
};

export type PageSpec = {
  schema: number;
  tab: PageTab;
  name: string;
  tiles: Tile[];
};

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** Problems with a page document, empty when it is valid. */
export function validatePage(spec: unknown): string[] {
  if (!isObject(spec)) return ["page must be an object"];
  const errors: string[] = [];
  if (spec.schema !== PAGE_SCHEMA) errors.push(`page schema must be ${PAGE_SCHEMA}`);
  if (!PAGE_TABS.includes(spec.tab as PageTab)) errors.push(`tab must be one of ${PAGE_TABS.join(", ")}`);
  if (typeof spec.name !== "string" || !spec.name.trim()) errors.push("page needs a name");
  if (!Array.isArray(spec.tiles)) return [...errors, "page needs tiles"];
  spec.tiles.forEach((t, i) => {
    if (!isObject(t)) return errors.push(`tile ${i} must be an object`);
    if (typeof t.chart !== "string") errors.push(`tile ${i} needs a chart`);
    for (const [k, min] of [["x", 0], ["y", 0], ["w", 1], ["h", 1]] as const) {
      const v = t[k];
      if (typeof v !== "number" || !Number.isInteger(v) || v < min) errors.push(`tile ${i} needs integer ${k} ≥ ${min}`);
    }
    if (typeof t.x === "number" && typeof t.w === "number" && t.x + t.w > COLUMNS) errors.push(`tile ${i} is wider than the grid`);
    if (t.config !== undefined && !isObject(t.config)) errors.push(`tile ${i} config must be an object`);
  });
  return errors;
}

/**
 * A deep copy of plain JSON data. Unlike `structuredClone`, this also
 * works on Svelte `$state` proxies, which cannot be cloned.
 */
export function plain<T>(value: T): T {
  return value === undefined ? value : (JSON.parse(JSON.stringify(value)) as T);
}

let counter = 0;
export function tileId(): string {
  return `t${Date.now().toString(36)}${(counter++).toString(36)}`;
}

/**
 * Tiles with a config and an id unique within the page: a tile without an
 * id, or repeating an earlier tile's, gets a new one, so no two tiles share
 * moves, sizes or settings.
 */
function withUniqueIds(tiles: unknown[]): unknown[] {
  const seen = new Set<string>();
  return tiles.map((t) => {
    if (!isObject(t)) return t;
    const id = typeof t.id === "string" && !seen.has(t.id) ? t.id : tileId();
    seen.add(id);
    return { config: {}, ...t, id };
  });
}

/**
 * Upgrades an older page document to the current schema and fills in
 * defaults (unique tile ids, empty configs). Throws when it cannot be read.
 */
export function migratePage(raw: Value | unknown): PageSpec {
  if (!isObject(raw)) throw new Error("page must be an object");
  const spec = plain(raw) as Record<string, unknown>;
  if (spec.schema === undefined) spec.schema = 1;
  if (typeof spec.schema === "number" && spec.schema > PAGE_SCHEMA) {
    throw new Error(`page schema ${spec.schema} is newer than this app understands (${PAGE_SCHEMA})`);
  }
  // Schema 1 is the first; later versions add upgrade steps here.
  spec.tiles = withUniqueIds(Array.isArray(spec.tiles) ? spec.tiles : []);
  const errors = validatePage(spec);
  if (errors.length) throw new Error(errors.join("; "));
  return spec as unknown as PageSpec;
}

/** A chart's default config with the tile's values on top. */
export function withDefaults<C>(chart: AnyChart, config: Record<string, unknown>): C {
  return { ...(chart.defaultConfig as object), ...config } as C;
}

/**
 * A number typed into a setting: rounded for an integer setting and kept
 * within its minimum and maximum; null when the text is not a number.
 */
export function settingNumber(s: JSONSchema, raw: string): number | null {
  const v = Number(raw.trim().replace(",", "."));
  if (raw.trim() === "" || !Number.isFinite(v)) return null;
  const n = s.type === "integer" ? Math.round(v) : v;
  return Math.min(s.maximum ?? Infinity, Math.max(s.minimum ?? -Infinity, n));
}

/** Adds a tile below the existing ones. */
export function addTile(spec: PageSpec, chart: AnyChart, w = 6, h = 4): PageSpec {
  const y = spec.tiles.reduce((m, t) => Math.max(m, t.y + t.h), 0);
  const tile: Tile = { id: tileId(), x: 0, y, w, h, chart: chart.id, config: plain(chart.defaultConfig) as Record<string, unknown> };
  return { ...spec, tiles: [...spec.tiles, tile] };
}

export function removeTile(spec: PageSpec, id: string): PageSpec {
  return { ...spec, tiles: spec.tiles.filter((t) => t.id !== id) };
}

export type Rect = { x: number; y: number; w: number; h: number };

/** Rows the page's tiles use. */
export function pageRows(tiles: Rect[]): number {
  return tiles.reduce((m, t) => Math.max(m, t.y + t.h), 0);
}

/**
 * The largest empty rectangle that contains the tile, within the grid's
 * columns and `rows`: where the tile grows to fill the space around it.
 * The tile's own rectangle when no other tile leaves room.
 */
export function fillSpace(tiles: (Rect & { id: string })[], id: string, rows: number, columns = COLUMNS): Rect | null {
  const t = tiles.find((x) => x.id === id);
  if (!t) return null;
  const others = tiles.filter((x) => x.id !== id);
  const free = (x0: number, x1: number, y0: number, y1: number) =>
    others.every((o) => o.x >= x1 || o.x + o.w <= x0 || o.y >= y1 || o.y + o.h <= y0);
  const bottom = Math.max(rows, t.y + t.h);
  let best: Rect = { x: t.x, y: t.y, w: t.w, h: t.h };
  // Every span of columns around the tile, each grown up and down as far as it is free.
  for (let x0 = t.x; x0 >= 0 && free(x0, t.x + t.w, t.y, t.y + t.h); x0--) {
    for (let x1 = t.x + t.w; x1 <= columns && free(x0, x1, t.y, t.y + t.h); x1++) {
      let y0 = t.y;
      while (y0 > 0 && free(x0, x1, y0 - 1, y0)) y0--;
      let y1 = t.y + t.h;
      while (y1 < bottom && free(x0, x1, y1, y1 + 1)) y1++;
      if ((x1 - x0) * (y1 - y0) > best.w * best.h) best = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    }
  }
  return best;
}

/** Applies grid positions reported by the grid editor. */
export function moveTiles(spec: PageSpec, moves: { id: string; x: number; y: number; w: number; h: number }[]): PageSpec {
  const byId = new Map(moves.map((m) => [m.id, m]));
  return {
    ...spec,
    tiles: spec.tiles.map((t) => {
      const m = byId.get(t.id);
      return m ? { ...t, x: m.x, y: m.y, w: m.w, h: m.h } : t;
    }),
  };
}

/** A config value checked against a schema; returns problems. */
export function checkConfig(schema: JSONSchema, value: unknown, path = "config"): string[] {
  if (value === undefined || value === null) return [];
  switch (schema.type) {
    case "object": {
      if (!isObject(value)) return [`${path} must be an object`];
      return Object.entries(schema.properties ?? {}).flatMap(([k, s]) => checkConfig(s, value[k], `${path}.${k}`));
    }
    case "array":
      return Array.isArray(value) ? value.flatMap((v, i) => (schema.items ? checkConfig(schema.items, v, `${path}[${i}]`) : [])) : [`${path} must be a list`];
    case "string":
      if (typeof value !== "string") return [`${path} must be text`];
      return schema.enum && !schema.enum.includes(value) ? [`${path} must be one of ${schema.enum.join(", ")}`] : [];
    case "number":
    case "integer":
      if (typeof value !== "number") return [`${path} must be a number`];
      if (schema.enum && !schema.enum.includes(value)) return [`${path} must be one of ${schema.enum.join(", ")}`];
      if (value < (schema.minimum ?? -Infinity) || value > (schema.maximum ?? Infinity)) {
        return [`${path} must be from ${schema.minimum ?? "any"} to ${schema.maximum ?? "any"}`];
      }
      return [];
    case "boolean":
      return typeof value === "boolean" ? [] : [`${path} must be true or false`];
    default:
      return [];
  }
}
