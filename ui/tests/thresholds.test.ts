import { describe, expect, it } from "vitest";
import { fromInput, toInput } from "../src/lib/thresholds";

describe("threshold input", () => {
  it("round-trips pace", () => {
    const mps = fromInput("threshold_pace", "4:10", "metric")!;
    expect(mps).toBeCloseTo(1000 / 250);
    expect(toInput("threshold_pace", mps, "metric")).toBe("4:10");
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
