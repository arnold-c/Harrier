import { describe, expect, it } from "vitest";
import { defaultPaceUnit, paceRange, paceUnit, toPace } from "../src/lib/pace";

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
