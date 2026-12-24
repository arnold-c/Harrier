import { describe, expect, it } from "vitest";
import type { Activity, Equipment, Season, SegmentInfo, Sport } from "../src/api/bindings";
import {
  buildActivityQueryContext,
  clausesToExpression,
  compileActivityQuery,
  evaluateFilterClauses,
  isExpressionQuery,
  looksLikeExpression,
} from "../src/lib/activity-query";
import { OTHER_SPORT_FILTER, equipmentFilter, itemFilter, missingFilter } from "../src/lib/equipment";

function mkActivity(overrides: Partial<Activity>): Activity {
  return {
    id: 1,
    athlete_id: 1,
    start_utc: "2020-07-15T08:00:00Z",
    tz_offset_s: 0,
    sport: "bike",
    sub_sport: "road",
    name: "Threshold Intervals",
    duration_s: 4200,
    moving_s: 4000,
    distance_m: 45_000,
    ascent_m: 600,
    device: "Garmin",
    format: "fit",
    file_hash: null,
    source_path: null,
    rpe: 8,
    weight_kg: 72,
    workout_zone: 4,
    workout_code: "5x10min",
    keywords: ["Race", "Hills"],
    places: ["Surrey, UK"],
    notes_md: "Felt strong on the climbs",
    manual: false,
    is_test: false,
    ...overrides,
  };
}

function mkSeg(id: number, name: string, is_route: boolean): SegmentInfo {
  return {
    id,
    name,
    sport: "bike",
    sub_sport: null,
    common_sub_sport: null,
    length_m: 5000,
    gain_m: 200,
    avg_grade: 4,
    geometry: {
      polyline: [],
      bounds: { min_lat: 0, min_lon: 0, max_lat: 0, max_lon: 0 },
      start_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
      end_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
      length_m: 5000,
      gain_m: 200,
    },
    effort_count: 3,
    best_s: 600,
    mean_s: 650,
    confirmed: true,
    is_route,
  };
}

const segmentsById = new Map<number, SegmentInfo>([
  [10, mkSeg(10, "Box Hill", false)],
  [20, mkSeg(20, "Surrey Loop", true)],
]);

const seasons: Season[] = [
  { id: 1, name: "2020 Season", kind: "season", start_date: "2020-01-01", end_date: "2020-12-31", parent_id: null, colour: "#4e79a7", sort_order: 1 },
  { id: 2, name: "Phase 2 Build", kind: "phase", start_date: "2020-06-01", end_date: "2020-08-31", parent_id: 1, colour: "#59a14f", sort_order: 2 },
];

const ctx1 = buildActivityQueryContext(
  mkActivity({}),
  ["power", "hr", "speed", "gps"],
  [10, 20],
  segmentsById,
  seasons,
);

const ctx2 = buildActivityQueryContext(
  mkActivity({
    id: 2,
    start_utc: "2020-03-10T08:00:00Z",
    sport: "run",
    sub_sport: "trail_running",
    rpe: null,
    workout_zone: 2,
    workout_code: "Easy 60m",
    keywords: [],
    is_test: true,
    distance_m: 10_000,
  }),
  ["hr", "cadence", "gps"],
  [],
  segmentsById,
  seasons,
);

function run(expr: string, ctx = ctx1): boolean {
  const res = compileActivityQuery(expr);
  if (!res.ok) throw new Error(`Parse failed: ${res.error}`);
  return res.query.test(ctx);
}

describe("activity expression query language", () => {
  it("recognizes > and = prefixes while keeping ? and plain text separate", () => {
    expect(isExpressionQuery("> data('power')")).toBe(true);
    expect(isExpressionQuery("= rpe >= 8")).toBe(true);
    expect(isExpressionQuery("? why slow")).toBe(false);
    expect(isExpressionQuery("5x10min")).toBe(false);
    expect(isExpressionQuery("morning ride")).toBe(false);
  });

  it("supports exists(...), exists_any(...), and .exists on both field values and field names", () => {
    expect(run('> exists(["RPE", "workout_code"])', ctx1)).toBe(true);
    expect(run('> exists(["RPE", "workout_code"])', ctx2)).toBe(false);
    expect(run('> exists_any(["RPE", "workout_code"])', ctx2)).toBe(true);
    expect(run("> rpe.exists && workout_code.exists", ctx1)).toBe(true);
    expect(run("> rpe.exists", ctx2)).toBe(false);
    expect(run('> ["RPE", "workout_code"].map(s => s.exists).every(Boolean)', ctx1)).toBe(true);
    expect(run('> ["RPE", "workout_code"].map(s => s.exists).every(Boolean)', ctx2)).toBe(false);
    expect(run("> [rpe, workout_code].every(x => x.exists)", ctx1)).toBe(true);
    expect(run("> [rpe, workout_code].every(x => x.exists)", ctx2)).toBe(false);
    expect(run('> ["RPE", "workout_code"].every(exists)', ctx1)).toBe(true);
    expect(run('> ["RPE", "workout_code"].every(exists)', ctx2)).toBe(false);
    // Case-insensitive .exists, optional .exists() call, stream .exists, and nullable numeric fields
    expect(run("> rpe.EXISTS && rpe.exists()", ctx1)).toBe(true);
    expect(run("> rpe.exists()", ctx2)).toBe(false);
    expect(run("> power.exists && !cadence.exists", ctx1)).toBe(true);
    expect(run("> distance.exists && ascent.exists", ctx1)).toBe(true);
    const noDistCtx = buildActivityQueryContext(
      mkActivity({ distance_m: null, ascent_m: 0 }),
      [],
      [],
      segmentsById,
      seasons,
    );
    expect(run("> distance.exists", noDistCtx)).toBe(false);
    expect(run("> ascent.exists", noDistCtx)).toBe(false);
  });

  it("detects unprefixed expression-like input in plain-text mode", () => {
    expect(looksLikeExpression("rpe.exists")).toBe(true);
    expect(looksLikeExpression('exists("rpe")')).toBe(true);
    expect(looksLikeExpression('data("power") && rpe >= 7')).toBe(true);
    expect(looksLikeExpression("morning ride")).toBe(false);
    expect(looksLikeExpression("5x10min")).toBe(false);
    expect(looksLikeExpression("> rpe.exists")).toBe(false);
  });

  it("supports contains(...) shorthand with streams, exists/attributes, seasons, and workouts", () => {
    const q = '> contains(data(["power", "hr"]), exists("RPE"), season("2020")) && !contains(data("cadence"), season("phase.*"), workout("5x10min"))';
    expect(run(q, ctx1)).toBe(true);
    expect(run(q, ctx2)).toBe(false);
  });

  it("supports JS/Python list methods (map, every, some, filter, includes) and `in`", () => {
    expect(run('= ["power", "hr"].every(s => data.includes(s))', ctx1)).toBe(true);
    expect(run('= ["power", "cadence"].every(s => data.includes(s))', ctx1)).toBe(false);
    expect(run('= ["power", "hr"].map(x => x in data).every(Boolean)', ctx1)).toBe(true);
    expect(run('= segments.some(s => /box/i.test(s)) && route("surrey")', ctx1)).toBe(true);
    expect(run('= "cadence" not in data and "power" in data', ctx1)).toBe(true);
    expect(run('= keywords.filter(k => k.startsWith("h")).length == 1', ctx1)).toBe(true);
  });

  it("supports comparisons, units, AND / OR / XOR / NOT, and reports syntax errors cleanly", () => {
    expect(run("= rpe >= 8 && duration >= 60min && distance >= 40km", ctx1)).toBe(true);
    expect(run("= (sport == 'bike') ^ (rpe >= 8)", ctx1)).toBe(false); // true XOR true = false
    expect(run("= (sport == 'run') xor (rpe >= 8)", ctx1)).toBe(true); // false XOR true = true
    expect(run("= is_test || sport == 'run'", ctx2)).toBe(true);

    const bad = compileActivityQuery("= contains(data('power'");
    expect(bad.ok).toBe(false);
  });

  it("evaluates AND/OR/XOR filter clauses and serializes them into an expression", () => {
    const clauses = [
      { id: "a", op: "and" as const, negate: false, expr: 'data("power")', test: () => true },
      { id: "b", op: "xor" as const, negate: false, expr: 'data("cadence")', test: () => false },
      { id: "c", op: "and" as const, negate: true, expr: 'workout("easy")', test: () => false },
    ];
    expect(evaluateFilterClauses(clauses, ctx1)).toBe(true);
    expect(clausesToExpression(clauses)).toBe('> data("power") ^ data("cadence") && !workout("easy")');
  });
});

describe("equipment in queries and filters", () => {
  const item = (id: number, name: string, sport: Sport, category: string): Equipment => ({
    id,
    athlete_id: 1,
    link_id: `l${id}`,
    name,
    sport,
    category,
    equipment_type: "",
    purchased_at: null,
    retired_at: null,
    created_at: "2020-01-01T00:00:00Z",
    updated_at: "2020-01-01T00:00:00Z",
    review: false,
  });
  const items = [item(1, "Druid", "bike", "bike"), item(2, "Pegasus", "run", "shoes"), item(3, "Fischer", "ski", "skis")];
  const byId = new Map(items.map((e) => [e.id, e]));
  const withGear = (sport: Sport, equipment_ids: number[]) =>
    buildActivityQueryContext(mkActivity({ sport, equipment_ids }), [], [], segmentsById, seasons, byId);
  const ride = withGear("bike", [1]);
  const bare = withGear("bike", []);
  const odd = withGear("run", [1]);

  it("reads an activity's equipment, its categories and sports, and its bike", () => {
    expect(run('> equipment("druid")', ride)).toBe(true);
    expect(run('> "Druid" in gear', ride)).toBe(true);
    expect(run('> equipment_categories.includes("bike")', ride)).toBe(true);
    expect(run('> sport == "bike" && !bike.exists', bare)).toBe(true);
    expect(run('> sport == "bike" && !bike.exists', ride)).toBe(false);
    expect(run('> bike == "Druid"', ride)).toBe(true);
    expect(run("> !equipment.exists", bare)).toBe(true);
    expect(run("> equipment_sports.some(s => s != sport)", odd)).toBe(true);
    expect(run("> equipment_sports.some(s => s != sport)", ride)).toBe(false);
  });

  it("filters by an item, a missing category, or another sport's equipment, matching its expression", () => {
    const cases: [string, typeof ride, boolean][] = [
      [itemFilter(items[0]), ride, true],
      [itemFilter(items[0]), bare, false],
      [missingFilter("bike", "bike"), bare, true],
      [missingFilter("bike", "bike"), ride, false],
      [missingFilter("bike", "bike"), withGear("run", []), false],
      [OTHER_SPORT_FILTER, odd, true],
      [OTHER_SPORT_FILTER, ride, false],
    ];
    for (const [value, ctx, expected] of cases) {
      const filter = equipmentFilter(value, items)!;
      expect(filter.test(ctx)).toBe(expected);
      expect(run(filter.expr, ctx)).toBe(expected);
    }
    expect(equipmentFilter("item:99", items)).toBeNull();
  });
});
