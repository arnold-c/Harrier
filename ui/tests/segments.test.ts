import { describe, expect, it } from "vitest";
import { get } from "svelte/store";
import type { RouteCandidate, SegmentInfo } from "../src/api/bindings";
import {
  EMPTY_SEGMENT_FILTER,
  candidateActivityIds,
  candidateFor,
  discoverRoutes,
  dropCandidate,
  effectiveSubSport,
  filterSegments,
  routeCandidates,
  routeSegments,
  segmentPlaces,
  visibleCandidates,
} from "../src/lib/segments";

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

  it("filters by place, from the search words or an exact place", () => {
    const placed = [
      mkSeg({ id: 1, name: "Hill", places: ["North York, Ontario, CA", "Toronto, Ontario, CA"] }),
      mkSeg({ id: 2, name: "Loop", places: ["Toronto, Ontario, CA"] }),
      mkSeg({ id: 3, name: "Ridge", places: ["Dorking, England, GB"] }),
      mkSeg({ id: 4, name: "Old" }),
    ];
    const ids = (f: Partial<typeof EMPTY_SEGMENT_FILTER>) => filterSegments(placed, { ...EMPTY_SEGMENT_FILTER, ...f }).map((s) => s.id);
    expect(ids({ name: "toronto" })).toEqual([1, 2]);
    expect(ids({ name: "york hill" })).toEqual([1]);
    expect(ids({ name: "england" })).toEqual([3]);
    expect(ids({ place: "North York, Ontario, CA" })).toEqual([1]);
    expect(ids({ place: "Toronto, Ontario, CA", name: "loop" })).toEqual([2]);
    expect(segmentPlaces(placed)).toEqual(["Toronto, Ontario, CA", "Dorking, England, GB", "North York, Ontario, CA"]);
  });

  it("lists a route's segments in order, skipping unknown ones", () => {
    const links = [
      { segment_id: 4, effort_count: 2, mean_offset_s: 60 },
      { segment_id: 99, effort_count: 1, mean_offset_s: 120 },
      { segment_id: 1, effort_count: 1, mean_offset_s: 600 },
    ];
    expect(routeSegments(links, list).map((r) => [r.segment.id, r.link.mean_offset_s])).toEqual([
      [4, 60],
      [1, 600],
    ]);
  });

  it("filters by length and mean duration ranges", () => {
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, minLengthM: 2000, maxLengthM: 6000 }).map((s) => s.id)).toEqual([1, 3]);
    expect(filterSegments(list, { ...EMPTY_SEGMENT_FILTER, minMeanS: 500, maxMeanS: 1500 }).map((s) => s.id)).toEqual([3, 4]);
  });
});

function mkCandidate(activity_id: number, matched: number[]): RouteCandidate {
  return {
    activity_id,
    name: `Route ${activity_id}`,
    sport: "bike",
    sub_sport: null,
    date: "2026-01-01",
    length_m: 20000,
    gain_m: 100,
    match_count: matched.length,
    matched_activity_ids: matched,
    common_sub_sport: "road",
    places: ["Toronto, Ontario, CA"],
    polyline: [],
  };
}

describe("route candidates", () => {
  const list = [mkCandidate(1, [1, 5, 6]), mkCandidate(2, [2])];

  it("finds the candidate an activity follows and every candidate activity", () => {
    expect(candidateFor(list, 5)?.activity_id).toBe(1);
    expect(candidateFor(list, 3)).toBeNull();
    expect(candidateFor(null, 1)).toBeNull();
    expect([...candidateActivityIds(list)].sort()).toEqual([1, 2, 5, 6]);
  });

  it("hides candidates only once all their activities are skipped", () => {
    expect(visibleCandidates(list, new Set([5])).map((c) => c.activity_id)).toEqual([1, 2]);
    expect(visibleCandidates(list, new Set([1, 5, 6])).map((c) => c.activity_id)).toEqual([2]);
  });

  it("keeps the last scan and drops a candidate once handled", async () => {
    routeCandidates.set(null);
    const found = await discoverRoutes(async (max) => {
      expect(max).toBeGreaterThan(0);
      return list;
    });
    expect(found).toBe(list);
    expect(get(routeCandidates)).toBe(list);
    dropCandidate(6);
    expect(get(routeCandidates)?.map((c) => c.activity_id)).toEqual([2]);
    routeCandidates.set(null);
    dropCandidate(2);
    expect(get(routeCandidates)).toBeNull();
  });
});
