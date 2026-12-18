import { describe, expect, it } from "vitest";
import { parseOverrides, unitsFor, withOverride } from "../src/lib/units";
import type { UnitPrefs } from "../src/lib/units";

describe("unit preferences", () => {
  const prefs: UnitPrefs = {
    general: "metric",
    overrides: [
      { sport: "strength", sub_sport: null, units: "imperial" },
      { sport: "bike", sub_sport: "indoor_cycling", units: "imperial" },
      { sport: "run", sub_sport: null, units: "imperial" },
      { sport: "run", sub_sport: "track", units: "metric" },
    ],
  };

  it("uses the general units without a sport or override", () => {
    expect(unitsFor(prefs)).toBe("metric");
    expect(unitsFor(prefs, null, "track")).toBe("metric");
    expect(unitsFor(prefs, "swim")).toBe("metric");
    expect(unitsFor(prefs, "bike", "road")).toBe("metric");
  });

  it("prefers a sub-sport's override to its sport's, and a sport's to the general units", () => {
    expect(unitsFor(prefs, "strength")).toBe("imperial");
    expect(unitsFor(prefs, "strength", "strength_training")).toBe("imperial");
    expect(unitsFor(prefs, "bike", "indoor_cycling")).toBe("imperial");
    expect(unitsFor(prefs, "run", "trail")).toBe("imperial");
    expect(unitsFor(prefs, "run", "track")).toBe("metric");
  });

  it("replaces, adds and removes overrides, kept in order", () => {
    let o = withOverride([], "run", "track", "imperial");
    o = withOverride(o, "bike", null, "imperial");
    o = withOverride(o, "run", null, "metric");
    o = withOverride(o, "run", "track", "metric");
    expect(o).toEqual([
      { sport: "bike", sub_sport: null, units: "imperial" },
      { sport: "run", sub_sport: null, units: "metric" },
      { sport: "run", sub_sport: "track", units: "metric" },
    ]);
    expect(withOverride(o, "run", "track", null)).toHaveLength(2);
    expect(withOverride(o, "run", "", null)).toEqual([o[0], o[2]]);
  });

  it("reads saved overrides, dropping bad entries and duplicates", () => {
    expect(parseOverrides(null)).toEqual([]);
    expect(
      parseOverrides([
        { sport: "run", units: "imperial" },
        { sport: "run", sub_sport: null, units: "metric" },
        { sport: "bike", sub_sport: 3, units: "metric" },
        { sport: "bike", units: "furlongs" },
        "run",
      ]),
    ).toEqual([{ sport: "run", sub_sport: null, units: "metric" }]);
  });
});
