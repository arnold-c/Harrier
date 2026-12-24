import { describe, expect, it } from "vitest";
import { baseName, joinPath, parentOf } from "../src/lib/paths";

describe("paths", () => {
  it("names the last part of a path", () => {
    expect(baseName("/Users/me/food.sqlite")).toBe("food.sqlite");
    expect(baseName("/Users/me/Garmin/")).toBe("Garmin");
    expect(baseName("harrier-plan.ics")).toBe("harrier-plan.ics");
    expect(baseName(null)).toBe("");
    expect(baseName(undefined)).toBe("");
  });

  it("finds the folder a path is in", () => {
    expect(parentOf("/Users/me/food.sqlite")).toBe("/Users/me");
    expect(parentOf("/Users/me/Garmin/")).toBe("/Users/me");
    expect(parentOf("/Users")).toBe("/");
    expect(parentOf("/")).toBeNull();
    expect(parentOf("bare")).toBeNull();
  });

  it("puts a name in a folder", () => {
    expect(joinPath("/Users/me", "plan.ics")).toBe("/Users/me/plan.ics");
    expect(joinPath("/Users/me/", "plan.ics")).toBe("/Users/me/plan.ics");
    expect(joinPath("/", "plan.ics")).toBe("/plan.ics");
    expect(joinPath("/Users/me", "/elsewhere/plan.ics")).toBe("/elsewhere/plan.ics");
  });
});
