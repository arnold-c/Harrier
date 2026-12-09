import { describe, expect, it } from "vitest";
import type { Threshold, ThresholdKind } from "../src/api/bindings";
import { boundText, boundValue, neededThresholds, parseValue, percentFor, valueText } from "../src/lib/zone-rules";
import type { Where } from "../src/lib/zone-rules";

const t = (kind: ThresholdKind, value: number): Threshold => ({ id: null, sport: null, sub_sport: null, kind, value, valid_from: "2025-01-01", source: "manual" });
const where: Where = {
  thresholds: [t("rest_hr", 50), t("max_hr", 190), t("aet_hr", 140), t("cp", 300), t("w_prime", 18000), t("threshold_pace", 1000 / 240)],
  sport: "run",
  sub: null,
  date: "2025-06-01",
};

describe("zone rules", () => {
  it("works out rules from their thresholds", () => {
    expect(boundValue({ percent: 80, of: "aet_hr" }, where)).toBe(112);
    expect(boundValue({ percent: 60, of: "hrr" }, where)).toBe(134);
    expect(boundValue({ percent: 100, of: "cp30" }, where)).toBe(310);
    expect(boundValue({ value: 150 }, where)).toBe(150);
    expect(boundValue({ percent: 90, of: "lthr" }, where)).toBeNull();
  });

  it("finds the percentage for a typed value", () => {
    expect(percentFor("hrr", 134, where)).toBe(60);
    expect(percentFor("aet_hr", 126, where)).toBe(90);
    expect(percentFor("lthr", 150, where)).toBeNull();
  });

  it("lists the thresholds rules need", () => {
    expect(neededThresholds([{ value: 0 }, { percent: 60, of: "hrr" }, { percent: 100, of: "max_hr" }])).toEqual(["max_hr", "rest_hr"]);
  });

  it("types values in the kind's unit", () => {
    // 80% of 4:00 /km as a speed is 5:00 /km.
    const pace = boundValue({ percent: 80, of: "threshold_pace" }, where)!;
    expect(valueText("pace", pace, "metric")).toBe("5:00");
    expect(parseValue("pace", "5:00", "metric")).toBeCloseTo(pace);
    expect(valueText("pace", 0, "metric")).toBe("");
    expect(boundText({ percent: 80, of: "aet_hr" }, "hr", "metric")).toBe("80% AeT heart rate");
    expect(boundText({ value: 150 }, "hr", "metric")).toBe("150 bpm");
  });
});
