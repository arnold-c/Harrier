import { describe, expect, it } from "vitest";
import type { SegmentInfo } from "../src/api/bindings";
import { EMPTY_SEGMENT_FILTER, effectiveSubSport, filterSegments } from "../src/lib/segments";

function mkSeg(overrides: Partial<SegmentInfo>): SegmentInfo {
  return {
    id: 1,
    name: "Box Hill",
    sport: "bike",
    sub_sport: null,
    common_sub_sport: null,
    length_m: 2500,
    gain_m: 130,
    avg_grade: 5.2,
    geometry: {
      polyline: [],
      bounds: { min_lat: 0, min_lon: 0, max_lat: 0, max_lon: 0 },
      start_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
      end_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
      length_m: 2500,
      gain_m: 130,
    },
    effort_count: 5,
    best_s: 360,
    mean_s: 420,
    confirmed: true,
    is_route: false,
    ...overrides,
  };
}

describe("segment filtering", () => {
  const list: SegmentInfo[] = [
    mkSeg({ id: 1, name: "Box Hill Climb", sport: "bike", sub_sport: "road", length_m: 2500, mean_s: 420 }),
    mkSeg({ id: 2, name: "Surrey Gravel Loop", sport: "bike", common_sub_sport: "gravel_cycling", length_m: 42000, mean_s: 5400, is_route: true }),
    mkSeg({ id: 3, name: "Parkrun 5K", sport: "run", common_sub_sport: "street", length_m: 5000, mean_s: 1200, is_route: true }),
    mkSeg({ id: 4, name: "Trail Ridge", sport: "run", sub_sport: "trail_running", length_m: 1800, mean_s: 600, confirmed: false }),
  ];

  it("filters by name, kind (segments vs routes), and unconfirmed state", () => {
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, name: "hill" }).map((s) => s.id)).toEqual([1]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, kind: "routes" }).map((s) => s.id)).toEqual([2, 3]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, kind: "segments" }).map((s) => s.id)).toEqual([1, 4]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, unconfirmedOnly: true }).map((s) => s.id)).toEqual([4]);
  });

  it("filters by sport and matches both explicit and commonly affiliated sub-sports", () => {
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, sport: "bike", subSport: "road" }).map((s) => s.id)).toEqual([1]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, sport: "bike", subSport: "gravel_cycling" }).map((s) => s.id)).toEqual([2]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, sport: "run", subSport: "trail_running" }).map((s) => s.id)).toEqual([4]);
    expect(effectiveSubSport(list[0])).toBe("road");
    expect(effectiveSubSport(list[1])).toBe("gravel_cycling");
  });

  it("filters by length and mean duration ranges", () => {
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, minLengthM: 2000, maxLengthM: 6000 }).map((s) => s.id)).toEqual([1, 3]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, minMeanS: 500, maxMeanS: 1500 }).map((s) => s.id)).toEqual([3, 4]);
  });
});
