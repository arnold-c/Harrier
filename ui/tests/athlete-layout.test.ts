import { describe, expect, it } from "vitest";
import {
  DEFAULT_ATHLETE_LAYOUT,
  applyAthleteTileMoves,
  isDefaultAthleteLayout,
  normalizeAthleteLayout,
} from "../src/lib/athlete-layout";

describe("athlete tile layout", () => {
  it("falls back to the default layout for empty or invalid input", () => {
    expect(normalizeAthleteLayout(null)).toEqual(DEFAULT_ATHLETE_LAYOUT);
    expect(normalizeAthleteLayout("bad")).toEqual(DEFAULT_ATHLETE_LAYOUT);
    expect(normalizeAthleteLayout([])).toEqual(DEFAULT_ATHLETE_LAYOUT);
    expect(isDefaultAthleteLayout(normalizeAthleteLayout(null))).toBe(true);
  });

  it("clamps coordinates into the 12-column grid and fills missing tiles", () => {
    const partial = [
      { id: "thresholds", x: 10, y: 0, w: 6, h: 8 },
      { id: "zones", x: -2, y: 8, w: 1, h: 1 },
    ];
    const normalized = normalizeAthleteLayout(partial);
    expect(normalized).toHaveLength(4);
    const th = normalized.find((t) => t.id === "thresholds")!;
    expect(th).toEqual({ id: "thresholds", x: 6, y: 0, w: 6, h: 8 });
    const zo = normalized.find((t) => t.id === "zones")!;
    expect(zo).toEqual({ id: "zones", x: 0, y: 8, w: 2, h: 2 });
    // Missing tiles are appended cleanly below the lowest saved tile.
    const bm = normalized.find((t) => t.id === "body_metrics")!;
    const wt = normalized.find((t) => t.id === "weight_trend")!;
    expect(bm.y).toBe(10);
    expect(wt.y).toBe(10 + bm.h);
    expect(isDefaultAthleteLayout(normalized)).toBe(false);
  });

  it("applies GridStack drag/resize moves cleanly", () => {
    const moved = applyAthleteTileMoves(DEFAULT_ATHLETE_LAYOUT, [
      { id: "thresholds", x: 0, y: 5, w: 6, h: 7 },
      { id: "zones", x: 6, y: 5, w: 6, h: 7 },
    ]);
    expect(moved.find((t) => t.id === "thresholds")).toEqual({ id: "thresholds", x: 0, y: 5, w: 6, h: 7 });
    expect(moved.find((t) => t.id === "zones")).toEqual({ id: "zones", x: 6, y: 5, w: 6, h: 7 });
    expect(isDefaultAthleteLayout(moved)).toBe(false);
  });
});
