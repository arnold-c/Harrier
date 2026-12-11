import { describe, expect, it } from "vitest";
import type { Season } from "../src/api/bindings";
import {
  buildPeriodOptions,
  filterPeriodOptions,
  periodOptionTitle,
  resolvePeriodBounds,
} from "../src/lib/period-picker";

const mkSeason = (overrides: Partial<Season>): Season => ({
  id: 1,
  name: "Season",
  kind: "season",
  start_date: "2018-01-01",
  end_date: "2018-12-31",
  parent_id: null,
  colour: "#4e79a7",
  sort_order: 10,
  ...overrides,
});

const SAMPLE_SEASONS: Season[] = [
  mkSeason({ id: 1, name: "2018 Season", kind: "season", start_date: "2018-01-01", end_date: "2018-12-31", sort_order: 10 }),
  mkSeason({ id: 2, name: "Base", kind: "block", parent_id: 1, start_date: "2018-01-01", end_date: "2018-03-31", colour: "#59a14f", sort_order: 10 }),
  mkSeason({ id: 3, name: "Phase 1", kind: "phase", parent_id: 2, start_date: "2018-01-01", end_date: "2018-01-31", colour: "#f28e2b", sort_order: 10 }),
  mkSeason({ id: 4, name: "Phase 2", kind: "phase", parent_id: 2, start_date: "2018-02-01", end_date: "2018-02-28", colour: "#f28e2b", sort_order: 20 }),
  mkSeason({ id: 5, name: "Build", kind: "block", parent_id: 1, start_date: "2018-04-01", end_date: "2018-06-30", colour: "#59a14f", sort_order: 20 }),
  mkSeason({ id: 6, name: "Peak", kind: "phase", parent_id: 5, start_date: "2018-06-01", end_date: "2018-06-30", colour: "#f28e2b", sort_order: 10 }),
  mkSeason({ id: 7, name: "2019 Season", kind: "season", start_date: "2019-01-01", end_date: "2019-12-31", sort_order: 20 }),
  mkSeason({ id: 8, name: "Phase 1", kind: "phase", parent_id: 7, start_date: "2019-01-01", end_date: "2019-02-15", colour: "#f28e2b", sort_order: 10 }),
];

describe("period-picker helpers", () => {
  it("builds options with All years, years, and pre-order season/block/phase hierarchy", () => {
    const options = buildPeriodOptions(["2019", "2018"], SAMPLE_SEASONS);
    expect(options.map((o) => [o.key, o.depth, o.ancestors])).toEqual([
      ["all", 0, []],
      ["year:2019", 0, []],
      ["year:2018", 0, []],
      ["season:1", 0, []],
      ["season:2", 1, ["2018 Season"]],
      ["season:3", 2, ["2018 Season", "Base"]],
      ["season:4", 2, ["2018 Season", "Base"]],
      ["season:5", 1, ["2018 Season"]],
      ["season:6", 2, ["2018 Season", "Build"]],
      ["season:7", 0, []],
      ["season:8", 1, ["2019 Season"]],
    ]);
  });

  it("matches multi-word hierarchical queries like '2018 pha' across ancestors, names, and kind", () => {
    const options = buildPeriodOptions(["2019", "2018"], SAMPLE_SEASONS);
    const matches = filterPeriodOptions(options, "2018 pha");

    // Matches 2018 phases (both named "Phase *" and kind "phase" like "Peak"), excludes 2019 Phase 1.
    expect(matches.map((m) => m.key)).toEqual(["season:3", "season:4", "season:6"]);
    expect(periodOptionTitle(matches[0])).toBe("2018 Season › Base › Phase 1 (phase) · 2018-01-01 – 2018-01-31");
  });

  it("ranks direct label matches ahead of ancestor-only matches", () => {
    const options = buildPeriodOptions(["2019", "2018"], SAMPLE_SEASONS);
    const matches = filterPeriodOptions(options, "2018 base");
    expect(matches[0].key).toBe("season:2");
    expect(matches.map((m) => m.key)).toContain("season:3");
  });

  it("matches seasons spanning two calendar years by either year", () => {
    const winter = mkSeason({
      id: 20,
      name: "Winter Prep",
      kind: "block",
      start_date: "2017-11-01",
      end_date: "2018-02-28",
    });
    const options = buildPeriodOptions([], [winter]);
    expect(filterPeriodOptions(options, "2017 winter").map((m) => m.key)).toEqual(["season:20"]);
    expect(filterPeriodOptions(options, "2018 winter").map((m) => m.key)).toEqual(["season:20"]);
  });

  it("resolves inclusive date bounds for all, year, season, and missing season", () => {
    expect(resolvePeriodBounds({ kind: "all" }, SAMPLE_SEASONS)).toEqual({ from: null, to: null });
    expect(resolvePeriodBounds({ kind: "year", year: "2018" }, SAMPLE_SEASONS)).toEqual({
      from: "2018-01-01",
      to: "2018-12-31",
    });
    expect(resolvePeriodBounds({ kind: "season", id: 3 }, SAMPLE_SEASONS)).toEqual({
      from: "2018-01-01",
      to: "2018-01-31",
    });
    expect(resolvePeriodBounds({ kind: "season", id: 999 }, SAMPLE_SEASONS)).toEqual({
      from: null,
      to: null,
    });
  });
});
