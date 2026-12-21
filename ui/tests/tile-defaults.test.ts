import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import { DEFAULT_TILE_DEFAULTS, activeScope, effectiveConfig, kindKey, setTileDefault, tileDefaults, tileKey } from "../src/layout/tile-defaults";

const road = { sport: "bike" as const, sub_sport: "road" };
const indoor = { sport: "bike" as const, sub_sport: "indoor_cycling" };
const run = { sport: "run" as const, sub_sport: null };
const swim = { sport: "swim" as const, sub_sport: null };

describe("tile settings per kind of activity", () => {
  it("keys tiles by their built-in page", () => {
    expect(tileKey("user:activity-plots", "builtin:activity-plots", "series")).toBe("builtin:activity-plots#series");
    expect(tileKey("user:1f", null, "t1")).toBe("user:1f#t1");
  });

  it("names kinds by sport and sub-sport", () => {
    expect(kindKey("sport", road)).toBe("bike");
    expect(kindKey("sub_sport", road)).toBe("bike/road");
    expect(kindKey("sub_sport", run)).toBeNull();
    expect(kindKey("page", road)).toBeNull();
  });

  it("prefers the sub-sport, then the sport, then the page", async () => {
    const key = "builtin:activity-plots#series";
    const page = { layout: "stacked" };
    await setTileDefault("bike", key, { layout: "combined" });
    await setTileDefault("bike/indoor_cycling", key, { layout: "stacked", panels: [["power"]] });
    const d = get(tileDefaults);
    expect(effectiveConfig(d, key, indoor, page)).toEqual({ layout: "stacked", panels: [["power"]] });
    expect(activeScope(d, key, indoor)).toBe("sub_sport");
    expect(effectiveConfig(d, key, road, page)).toEqual({ layout: "combined" });
    expect(effectiveConfig(d, key, run, page)).toEqual(DEFAULT_TILE_DEFAULTS.run[key]);
    expect(activeScope(d, key, run)).toBe("sport");
    expect(effectiveConfig(d, key, swim, page)).toBe(page);
    expect(effectiveConfig(d, key, null, page)).toBe(page);

    await setTileDefault("bike/indoor_cycling", key, null);
    expect(get(tileDefaults)["bike/indoor_cycling"]).toBeUndefined();
    expect(activeScope(get(tileDefaults), key, indoor)).toBe("sport");
  });
});
