// Grid layout state and persistence helpers for the Athlete tab's four
// movable, resizable tiles (Body metrics, Weight trend, Thresholds, Zones).

import { COLUMNS, type Rect } from "../layout/page";

export type AthleteTileId = "body_metrics" | "weight_trend" | "thresholds" | "zones";

export type AthleteTileRect = Rect & { id: AthleteTileId };

export const ATHLETE_LAYOUT_SETTING = "athlete_layout";

export const ATHLETE_TILE_IDS: AthleteTileId[] = [
  "body_metrics",
  "weight_trend",
  "thresholds",
  "zones",
];

export const ATHLETE_TILE_LABELS: Record<AthleteTileId, string> = {
  body_metrics: "Body metrics",
  weight_trend: "Weight trend",
  thresholds: "Thresholds",
  zones: "Zones",
};

/**
 * Default 12-column layout: Body metrics and Weight trend side by side on top,
 * with Thresholds and Zones stacked full-width below so multi-column tables
 * have room while remaining freely resizable and rearrangeable.
 */
export const DEFAULT_ATHLETE_LAYOUT: AthleteTileRect[] = [
  { id: "body_metrics", x: 0, y: 0, w: 6, h: 5 },
  { id: "weight_trend", x: 6, y: 0, w: 6, h: 5 },
  { id: "thresholds", x: 0, y: 5, w: 12, h: 6 },
  { id: "zones", x: 0, y: 11, w: 12, h: 7 },
];

export function cloneAthleteLayout(layout: AthleteTileRect[] = DEFAULT_ATHLETE_LAYOUT): AthleteTileRect[] {
  return layout.map((t) => ({ ...t }));
}

function clampInt(v: unknown, min: number, max: number, fallback: number): number {
  if (typeof v !== "number" || !Number.isFinite(v)) return fallback;
  return Math.min(max, Math.max(min, Math.round(v)));
}

/**
 * Validates and normalises a saved layout setting, clamping coordinates into
 * the 12-column grid and appending any missing canonical tiles below the rest.
 */
export function normalizeAthleteLayout(raw: unknown): AthleteTileRect[] {
  if (!Array.isArray(raw)) return cloneAthleteLayout();
  const byId = new Map<AthleteTileId, AthleteTileRect>();
  for (const item of raw) {
    if (!item || typeof item !== "object" || Array.isArray(item)) continue;
    const rec = item as Record<string, unknown>;
    const id = rec.id as AthleteTileId;
    if (!ATHLETE_TILE_IDS.includes(id) || byId.has(id)) continue;
    const def = DEFAULT_ATHLETE_LAYOUT.find((d) => d.id === id)!;
    const w = clampInt(rec.w, 2, COLUMNS, def.w);
    const x = clampInt(rec.x, 0, COLUMNS - w, Math.min(def.x, COLUMNS - w));
    const y = clampInt(rec.y, 0, 200, def.y);
    const h = clampInt(rec.h, 2, 40, def.h);
    byId.set(id, { id, x, y, w, h });
  }
  if (byId.size === 0) return cloneAthleteLayout();

  let bottom = 0;
  for (const t of byId.values()) bottom = Math.max(bottom, t.y + t.h);

  const out: AthleteTileRect[] = [];
  for (const def of DEFAULT_ATHLETE_LAYOUT) {
    const existing = byId.get(def.id);
    if (existing) {
      out.push(existing);
    } else {
      out.push({ ...def, x: 0, y: bottom });
      bottom += def.h;
    }
  }
  return out;
}

/** Applies positions reported by GridStack's `change` event. */
export function applyAthleteTileMoves(
  layout: AthleteTileRect[],
  moved: { id: string; x: number; y: number; w: number; h: number }[],
): AthleteTileRect[] {
  const byId = new Map(moved.map((m) => [m.id, m]));
  return layout.map((t) => {
    const m = byId.get(t.id);
    if (!m) return t;
    const w = clampInt(m.w, 2, COLUMNS, t.w);
    const x = clampInt(m.x, 0, COLUMNS - w, t.x);
    const y = clampInt(m.y, 0, 200, t.y);
    const h = clampInt(m.h, 2, 40, t.h);
    return { ...t, x, y, w, h };
  });
}

export function isDefaultAthleteLayout(layout: AthleteTileRect[]): boolean {
  if (layout.length !== DEFAULT_ATHLETE_LAYOUT.length) return false;
  return DEFAULT_ATHLETE_LAYOUT.every((d) => {
    const t = layout.find((x) => x.id === d.id);
    return !!t && t.x === d.x && t.y === d.y && t.w === d.w && t.h === d.h;
  });
}
