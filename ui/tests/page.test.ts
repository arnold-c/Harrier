import { describe, expect, it } from "vitest";
import { addTile, checkConfig, migratePage, moveTiles, removeTile, validatePage } from "../src/layout/page";
import { chartType } from "../src/charts/registry";
import builtinPlots from "../../crates/harrier-service/pages/activity-plots.json";
import builtinLoad from "../../crates/harrier-service/pages/overview-load.json";

describe("page documents", () => {
  it("accepts the built-in pages", () => {
    expect(validatePage(builtinPlots)).toEqual([]);
    expect(validatePage(builtinLoad)).toEqual([]);
  });

  it("rejects malformed pages", () => {
    expect(validatePage({ schema: 1, tab: "x", name: "", tiles: [{ chart: 1, x: -1, y: 0, w: 13, h: 0 }] })).toEqual([
      "tab must be one of activities, overview, segments",
      "page needs a name",
      "tile 0 needs a chart",
      "tile 0 needs integer x ≥ 0",
      "tile 0 needs integer h ≥ 1",
    ]);
  });

  it("migrates and refuses newer schemas", () => {
    const p = migratePage({ tab: "overview", name: "x", tiles: [{ x: 0, y: 0, w: 2, h: 2, chart: "pmc" }] });
    expect(p.schema).toBe(1);
    expect(p.tiles[0].id).toMatch(/^t/);
    expect(p.tiles[0].config).toEqual({});
    expect(() => migratePage({ schema: 99, tab: "overview", name: "x", tiles: [] })).toThrow(/newer/);
  });

  it("reads pages held in Svelte state proxies", () => {
    // $state wraps objects in proxies, which structuredClone rejects.
    const proxied = new Proxy({ schema: 1, tab: "overview", name: "x", tiles: [new Proxy({ x: 0, y: 0, w: 2, h: 2, chart: "pmc" }, {})] }, {});
    expect(() => structuredClone(proxied)).toThrow();
    expect(migratePage(proxied).tiles[0].chart).toBe("pmc");
  });

  it("adds, moves and removes tiles", () => {
    const series = chartType("activity-series")!;
    let p = migratePage({ schema: 1, tab: "activities", name: "x", tiles: [] });
    p = addTile(p, series);
    p = addTile(p, series);
    expect(p.tiles[1].y).toBe(4);
    p = moveTiles(p, [{ id: p.tiles[1].id, x: 6, y: 0, w: 6, h: 4 }]);
    expect(p.tiles[1].x).toBe(6);
    p = removeTile(p, p.tiles[0].id);
    expect(p.tiles).toHaveLength(1);
  });

  it("checks configs against chart schemas", () => {
    const series = chartType("activity-series")!;
    expect(checkConfig(series.configSchema, series.defaultConfig)).toEqual([]);
    expect(checkConfig(series.configSchema, { layout: "sideways" })).toEqual(["config.layout must be one of stacked, combined"]);
  });

  it("every built-in chart's default config fits its schema", () => {
    for (const id of ["activity-series", "activity-summary", "laps-table", "sets-table", "table", "distribution", "mean-max"]) {
      const c = chartType(id)!;
      expect(checkConfig(c.configSchema, c.defaultConfig), id).toEqual([]);
    }
  });
});
