import { describe, expect, it } from "vitest";
import {
  defaultPaceUnit,
  paceRange,
  paceUnit,
  parseSpeedOverrides,
  scopePaceUnit,
  speedShow,
  sportPaceUnit,
  toPace,
  withSpeedOverride,
} from "../src/lib/pace";
import type { SpeedOverride } from "../src/lib/pace";

describe("pace", () => {
  it("follows the sport and units", () => {
    expect(defaultPaceUnit("run", "metric")).toBe("km");
    expect(defaultPaceUnit("run", "imperial")).toBe("mi");
    expect(defaultPaceUnit("row", "imperial")).toBe("500m");
    expect(defaultPaceUnit("swim", "metric")).toBe("100m");
    expect(defaultPaceUnit("swim", "imperial")).toBe("100yd");
    expect(defaultPaceUnit(null, "metric")).toBe("km");
  });

  it("takes a chosen unit over the sport's", () => {
    expect(paceUnit("500m", "run", "metric")).toBe("500m");
    expect(paceUnit("auto", "row", "metric")).toBe("500m");
    expect(paceUnit(undefined, "run", "imperial")).toBe("mi");
  });

  it("reads speed as each sport is set, else as its default", () => {
    const list: SpeedOverride[] = [
      { sport: "ski", sub_sport: null, show: "km" },
      { sport: "swim", sub_sport: "open_water", show: "km" },
      { sport: "sup", sub_sport: null, show: "500m" },
    ];
    expect(speedShow("bike", "metric", list)).toBe("speed");
    expect(speedShow("swim", "metric", list)).toBe("100m");
    expect(speedShow("ski", "metric", list)).toBe("km");
    expect(speedShow({ sport: "swim", sub_sport: "open_water" }, "metric", list)).toBe("km");
    // The user's own sport, then the built-in sport it counts as.
    expect(speedShow({ sport: "other", custom_sport: "sup" }, "metric", list)).toBe("500m");
    expect(speedShow({ sport: "ski", custom_sport: "skimo" }, "metric", list)).toBe("km");
    expect(speedShow(null, "metric", list)).toBe("speed");
  });

  it("gives every sport a pace unit, its usual one where it reads speed", () => {
    const list: SpeedOverride[] = [{ sport: "run", sub_sport: null, show: "speed" }];
    expect(sportPaceUnit("run", "imperial", list)).toBe("mi");
    expect(sportPaceUnit("swim", "metric", list)).toBe("100m");
    expect(scopePaceUnit("swim", null, "imperial")).toBe("100yd");
    expect(scopePaceUnit(null, null, "metric")).toBe("km");
  });

  it("keeps one setting per sport and sub-sport, sorted, and reads them back", () => {
    let list = withSpeedOverride([], "swim", "open_water", "km");
    list = withSpeedOverride(list, "ski", null, "km");
    list = withSpeedOverride(list, "swim", "open_water", "100m");
    expect(list).toEqual([
      { sport: "ski", sub_sport: null, show: "km" },
      { sport: "swim", sub_sport: "open_water", show: "100m" },
    ]);
    expect(withSpeedOverride(list, "ski", null, null)).toHaveLength(1);
    expect(parseSpeedOverrides([...list, { sport: "run", show: "furlong" }, "junk"])).toEqual(list);
  });

  it("turns speed into seconds per unit, with stops as gaps", () => {
    const pace = toPace(new Float32Array([4, 2.5, 0, 0.2, NaN]), "km");
    expect(Array.from(pace.slice(0, 2))).toEqual([250, 400]);
    expect(pace.slice(2).every(Number.isNaN)).toBe(true);
    expect(toPace(new Float32Array([5]), "500m")[0]).toBe(100);
  });

  it("turns speed zones into pace zones, fastest first", () => {
    expect(paceRange({ from: 2.5, to: 4 }, "km")).toEqual({ from: 250, to: 400 });
    expect(paceRange({ from: 4, to: Infinity }, "km")).toEqual({ from: 0, to: 250 });
    expect(paceRange({ from: 0, to: 2.5 }, "km")).toEqual({ from: 400, to: Infinity });
  });
});
