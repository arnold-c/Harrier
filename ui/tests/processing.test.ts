import { describe, expect, it } from "vitest";
import { cleanOptions, newRule, ruleScope } from "../src/lib/processing";

describe("processing rules", () => {
  it("saves only what is set, and drops rules that name nothing", () => {
    const cleaned = cleanOptions({
      global: { detect: null, sensitivity: 3, fix: null, smoothing: null },
      rules: [
        { sport: null, sub_sport: null, channel: null, params: { detect: false } },
        { sport: "run", sub_sport: " treadmill ", channel: "speed", params: { smoothing: { method: "mean", window_s: 30 }, fix: null } },
        { sport: null, sub_sport: "ignored", channel: "hr", params: {} },
      ],
    });
    expect(cleaned).toEqual({
      global: { sensitivity: 3 },
      rules: [
        { sport: "run", sub_sport: "treadmill", channel: "speed", params: { smoothing: { method: "mean", window_s: 30 } } },
        { sport: null, sub_sport: null, channel: "hr", params: {} },
      ],
    });
  });

  it("names what a rule applies to", () => {
    const label = (s: string) => s.toUpperCase();
    expect(ruleScope({ sport: "run", sub_sport: "treadmill", channel: "speed", params: {} }, label)).toBe("RUN (treadmill) · Speed");
    expect(ruleScope(newRule(), label)).toBe("Heart rate");
  });
});
