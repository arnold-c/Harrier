import { describe, expect, it } from "vitest";
import type { Activity } from "../src/api/bindings";
import { bulkPatch, editKeywords, parseKeywords } from "../src/lib/bulk-edit";
import { NO_SPORT_SETTINGS, addCustomSport, resolveSports } from "../src/lib/sports";

const activity = (over: Partial<Activity> = {}): Activity =>
  ({
    id: 1,
    sport: "bike",
    sub_sport: "road",
    custom_sport: null,
    workout_code: null,
    workout_zone: null,
    rpe: null,
    weight_kg: null,
    keywords: ["Hills"],
    ...over,
  }) as Activity;

describe("bulk edit", () => {
  const defs = resolveSports(addCustomSport(NO_SPORT_SETTINGS, "Kayak", "row").settings);

  it("reads keywords and adds, removes or replaces them regardless of case", () => {
    expect(parseKeywords(" hills, race ,, ")).toEqual(["hills", "race"]);
    expect(editKeywords(["Hills"], "add", ["hills", "Race", "race"])).toEqual(["Hills", "Race"]);
    expect(editKeywords(["Hills", "Race"], "remove", ["race"])).toEqual(["Hills"]);
    expect(editKeywords(["Hills"], "replace", [])).toEqual([]);
  });

  it("patches only the fields chosen, and nothing already so", () => {
    expect(bulkPatch(activity(), { rpe: 7, workout_zone: 3 }, defs)).toEqual({ rpe: 7, workout_zone: 3 });
    expect(bulkPatch(activity({ rpe: 7 }), { rpe: 7 }, defs)).toBeNull();
    expect(bulkPatch(activity(), { keywords: { mode: "add", words: ["hills"] } }, defs)).toBeNull();
    expect(bulkPatch(activity(), { weight_kg: null, workout_code: null }, defs)).toBeNull();
  });

  it("moves activities to a sport, dropping sub-sports it does not list unless one is chosen", () => {
    expect(bulkPatch(activity(), { sport: "kayak" }, defs)).toEqual({ sport: "row", custom_sport: "kayak", sub_sport: null });
    expect(bulkPatch(activity(), { sport: "kayak", sub_sport: "sea" }, defs)).toEqual({ sport: "row", custom_sport: "kayak", sub_sport: "sea" });
    expect(bulkPatch(activity(), { sport: "bike" }, defs)).toBeNull();
  });
});
