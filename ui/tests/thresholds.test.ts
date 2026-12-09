import { describe, expect, it } from "vitest";
import type { Threshold } from "../src/api/bindings";
import { boundFromInput, boundToInput, fromInput, thresholdInEffect, toInput } from "../src/lib/thresholds";

describe("threshold input", () => {
  it("round-trips pace", () => {
    const mps = fromInput("threshold_pace", "4:10", "metric")!;
    expect(mps).toBeCloseTo(1000 / 250);
    expect(toInput("threshold_pace", mps, "metric")).toBe("4:10");
  });

  it("types AeT pace as a pace", () => {
    expect(fromInput("aet_pace", "6:00", "metric")).toBeCloseTo(1000 / 360);
    expect(toInput("aet_pace", 1000 / 360, "metric")).toBe("6:00");
  });

  it("never shows 60 seconds", () => {
    expect(toInput("threshold_pace", 1000 / 299.6, "metric")).toBe("5:00");
  });

  it("takes W′ in kJ", () => {
    expect(fromInput("w_prime", "20.5", "metric")).toBe(20500);
    expect(toInput("w_prime", 20500, "metric")).toBe("20.5");
  });

  it("rejects nonsense", () => {
    expect(fromInput("ftp", "abc", "metric")).toBeNull();
    expect(fromInput("ftp", "-3", "metric")).toBeNull();
  });
});

describe("threshold in effect", () => {
  const t = (sport: Threshold["sport"], sub: string | null, value: number, from: string): Threshold => ({
    id: null,
    sport,
    sub_sport: sub,
    kind: "ftp",
    value,
    valid_from: from,
    source: "manual",
  });
  const list = [t(null, null, 200, "2025-05-01"), t("bike", null, 250, "2025-01-01"), t("bike", null, 270, "2025-03-01"), t("bike", "indoor_cycling", 240, "2025-01-01")];

  it("prefers the most specific, then the latest", () => {
    expect(thresholdInEffect(list, "ftp", "bike", null, "2025-06-01")?.value).toBe(270);
    expect(thresholdInEffect(list, "ftp", "bike", null, "2025-02-01")?.value).toBe(250);
    expect(thresholdInEffect(list, "ftp", "bike", "indoor_cycling", "2025-06-01")?.value).toBe(240);
    expect(thresholdInEffect(list, "ftp", "run", null, "2025-06-01")?.value).toBe(200);
    expect(thresholdInEffect(list, "ftp", null, null, "2025-06-01")?.value).toBe(200);
    expect(thresholdInEffect(list, "ftp", "run", null, "2025-04-01")).toBeNull();
    expect(thresholdInEffect(list, "cp", "bike", null, "2025-06-01")).toBeNull();
  });
});

describe("zone bounds", () => {
  it("types power and heart-rate bounds in their units", () => {
    expect(boundToInput("cp", 55, 300, "metric")).toBe("165");
    expect(boundFromInput("cp", "165", 300, "metric")).toBe(55);
    expect(boundFromInput("lthr", "abc", 170, "metric")).toBeNull();
  });

  it("types pace bounds as pace, open at the slow end", () => {
    // Threshold pace 4:00 /km is 4.17 m/s; 80% of that speed is 5:00 /km.
    const threshold = 1000 / 240;
    expect(boundToInput("threshold_pace", 80, threshold, "metric")).toBe("5:00");
    expect(boundFromInput("threshold_pace", "5:00", threshold, "metric")).toBe(80);
    expect(boundToInput("threshold_pace", 0, threshold, "metric")).toBe("");
    expect(boundToInput("threshold_pace", 80, threshold, "imperial")).toBe("8:03");
  });
});
