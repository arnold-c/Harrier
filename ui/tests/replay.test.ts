import { describe, expect, it } from "vitest";
import { boundsOf, cumulative, effortProgress, fractionAt, passesNear, pointAlong, routeSlice, timeAt } from "../src/map/replay";
import type { LngLat } from "../src/map/replay";

describe("route slices", () => {
  const route = {
    coordinates: [[0, 0], [1, 0], [2, 0], [3, 0], [4, 0]] as LngLat[],
    index: [0, 10, 20, 30, 40],
    bounds: null,
  };

  it("keeps the points covering a time range", () => {
    expect(routeSlice(route, 12, 28)).toEqual([[1, 0], [2, 0], [3, 0]]);
    expect(routeSlice(route, 10, 20)).toEqual([[1, 0], [2, 0]]);
    expect(routeSlice({ ...route, index: [], coordinates: [] }, 0, 5)).toEqual([]);
  });

  it("finds the corners", () => {
    expect(boundsOf([[1, 5], [-2, 3], [4, 4]])).toEqual([[-2, 3], [4, 5]]);
    expect(boundsOf([])).toBeNull();
  });
});

describe("passes near a point", () => {
  // Out along the equator and back 0.0001° (~11 m) north of it.
  const outAndBack: LngLat[] = [[0, 0], [0.01, 0], [0.01, 0.0001], [0, 0.0001]];

  it("finds each pass, mid-segment", () => {
    const p = passesNear(outAndBack, [0.005, 0.00005], 20);
    expect(p.map((x) => x.i)).toEqual([0, 2]);
    expect(p[0].k).toBeCloseTo(0.5);
    expect(p[1].k).toBeCloseTo(0.5);
  });

  it("merges consecutive segments into one pass and ignores far points", () => {
    expect(passesNear(outAndBack, [0.01, 0.00005], 20)).toHaveLength(1);
    expect(passesNear(outAndBack, [0.005, 0.01], 20)).toEqual([]);
  });
});

describe("positions along a path", () => {
  const path: LngLat[] = [[0, 0], [0, 0.001], [0, 0.003]];
  const cum = cumulative(path);

  it("measures the path in metres", () => {
    expect(cum[0]).toBe(0);
    expect(cum[2]).toBeCloseTo(3 * 110.54, 1);
  });

  it("interpolates by fraction of length", () => {
    expect(pointAlong(path, cum, 0)).toEqual([0, 0]);
    expect(pointAlong(path, cum, 0.5)[1]).toBeCloseTo(0.0015);
    expect(pointAlong(path, cum, 2)[1]).toBeCloseTo(0.003);
  });
});

describe("effort progress", () => {
  // 1 Hz samples from 99 s, at 10 m/s, with a pause from 103 to 105 s.
  const x = [99, 100, 101, 102, 103, 104, 105, 106, 107, 108];
  const d = [0, 10, 20, 30, 40, 40, 40, 50, 60, 70];

  it("runs from 0 at the start to 1 at the end time", () => {
    const p = effortProgress(x, d, 100.5, 107.5)!;
    expect(p.elapsed).toBe(7);
    expect(fractionAt(p, 0)).toBe(0);
    expect(fractionAt(p, 7)).toBe(1);
    expect(fractionAt(p, 100)).toBe(1);
    // 15 m in at 100.5 s and 65 m at 107.5 s: 50 m in all.
    expect(fractionAt(p, 1.5)).toBeCloseTo(15 / 50);
    // Standing still during the pause.
    expect(fractionAt(p, 3.5)).toBeCloseTo(fractionAt(p, 4.5));
  });

  it("inverts to the time a fraction was reached", () => {
    const p = effortProgress(x, d, 100.5, 107.5)!;
    expect(timeAt(p, 0)).toBe(0);
    expect(timeAt(p, 1)).toBe(7);
    for (const t of [0.7, 1.5, 2.2, 5.9]) expect(timeAt(p, fractionAt(p, t))).toBeCloseTo(t);
    // During the pause, the first time that distance was reached.
    expect(timeAt(p, fractionAt(p, 4))).toBeCloseTo(2.5);
  });

  it("skips gaps and needs distance covered", () => {
    expect(effortProgress([0, 1, 2], [NaN, 5, 10], 1, 2)).not.toBeNull();
    expect(effortProgress([0, 1], [5, 5], 0, 1)).toBeNull();
    expect(effortProgress([0], [5], 0, 1)).toBeNull();
  });
});
