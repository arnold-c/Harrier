import { describe, expect, it } from "vitest";
import { nearestStep, stepFrom } from "../src/lib/zoom";

describe("interface size", () => {
  it("snaps to steps and clamps", () => {
    expect(nearestStep(1.12)).toBe(1.1);
    expect(stepFrom(1, 1)).toBe(1.1);
    expect(stepFrom(1, -1)).toBe(0.9);
    expect(stepFrom(2, 1)).toBe(2);
    expect(stepFrom(0.8, -1)).toBe(0.8);
  });
});
