import { describe, expect, it } from "vitest";
import { addTile, checkConfig, fillSpace, migratePage, moveTiles, pageRows, removeTile, settingNumber, validatePage } from "../src/layout/page";
import { chartType } from "../src/charts/registry";
import builtinPlots from "../../crates/harrier-service/pages/activity-plots.json";
import builtinLoad from "../../crates/harrier-service/pages/overview-load.json";

describe("fillSpace", () => {
  const tile = (id: string, x: number, y: number, w: number, h: number) => ({ id, x, y, w, h });

  it("grows a lone tile to the whole page", () => {
    const tiles = [tile("a", 3, 2, 2, 2), tile("b", 0, 8, 1, 2)];
    expect(pageRows(tiles)).toBe(10);
    expect(fillSpace([tiles[0]], "a", 10)).toEqual({ x: 0, y: 0, w: 12, h: 10 });
  });

  it("stops at other tiles and the page's rows", () => {
    // a b b
    // a . .     b grows down into the gap; a and c have no room.
    // c c c
    const tiles = [tile("a", 0, 0, 4, 4), tile("b", 4, 0, 8, 2), tile("c", 0, 4, 12, 3)];
    const rows = pageRows(tiles);
    expect(fillSpace(tiles, "b", rows)).toEqual({ x: 4, y: 0, w: 8, h: 4 });
    expect(fillSpace(tiles, "a", rows)).toEqual({ x: 0, y: 0, w: 4, h: 4 });
    expect(fillSpace(tiles, "c", rows)).toEqual({ x: 0, y: 4, w: 12, h: 3 });
  });

  it("chooses the larger of the ways to grow", () => {
    // . . a . .     a can grow along its row, or down between b and c;
    // b b . c c     on a tall page the column is larger, on a page of
    // b b . c c     one row only the row is left.
    const tiles = [tile("a", 4, 0, 2, 1), tile("b", 0, 1, 4, 7), tile("c", 6, 1, 6, 7)];
    expect(fillSpace(tiles, "a", 8)).toEqual({ x: 4, y: 0, w: 2, h: 8 });
    expect(fillSpace(tiles, "a", 1)).toEqual({ x: 0, y: 0, w: 12, h: 1 });
    expect(fillSpace(tiles, "missing", 8)).toBeNull();
  });
});

describe("number settings", () => {
  const smoothing = chartType("activity-series")!.configSchema.properties!.smoothing;

  it("take any plot smoothing within range, in whole seconds", () => {
    expect(settingNumber(smoothing, "12")).toBe(12);
    expect(settingNumber(smoothing, "7.6")).toBe(8);
    expect(settingNumber(smoothing, "-3")).toBe(0);
    expect(settingNumber(smoothing, "99999")).toBe(smoothing.maximum);
    expect(settingNumber(smoothing, "abc")).toBeNull();
    expect(settingNumber(smoothing, "")).toBeNull();
    expect(settingNumber({ type: "number" }, "0,5")).toBe(0.5);
  });

  it("are checked against their range in page documents", () => {
    expect(checkConfig(smoothing, 45)).toEqual([]);
    expect(checkConfig(smoothing, -1)).toEqual([`config must be from 0 to ${smoothing.maximum}`]);
  });
});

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

  it("gives every tile of a page its own id", () => {
    const tile = { x: 0, y: 0, w: 2, h: 2, chart: "pmc" };
    const p = migratePage({ tab: "overview", name: "x", tiles: [{ ...tile, id: "a" }, { ...tile, id: "a", x: 2 }, tile] });
    const ids = p.tiles.map((t) => t.id);
    expect(ids[0]).toBe("a");
    expect(new Set(ids).size).toBe(3);
    expect(moveTiles(p, [{ id: "a", x: 4, y: 0, w: 1, h: 1 }]).tiles.map((t) => t.x)).toEqual([4, 2, 0]);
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
