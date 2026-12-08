import { describe, expect, it } from "vitest";
import { FONT_STEPS, currentFontScale, nearestStep, setFontScale, stepFrom } from "../src/lib/display";

describe("display settings", () => {
  it("snaps zoom to steps and clamps", () => {
    expect(nearestStep(1.12)).toBe(1.1);
    expect(stepFrom(1, 1)).toBe(1.1);
    expect(stepFrom(1, -1)).toBe(0.9);
    expect(stepFrom(2, 1)).toBe(2);
    expect(stepFrom(0.8, -1)).toBe(0.8);
  });

  it("text size steps independently and sets the CSS variable", async () => {
    expect(stepFrom(1, 1, FONT_STEPS)).toBe(1.1);
    await setFontScale(1.2, false);
    expect(document.documentElement.style.getPropertyValue("--font-scale")).toBe("1.2");
    expect(currentFontScale()).toBe(1.2);
    await setFontScale(1, false);
  });
});
