import { describe, expect, it } from "vitest";
import {
  DEFAULT_SPORT_COLOURS,
  DEFAULT_SUB_SPORTS,
  NO_SPORT_SETTINGS,
  addCustomSport,
  parseSportSettings,
  removeCustomSport,
  resolveSports,
  sportKeyFor,
  sportKeyOf,
  sportPatch,
  withBuiltinChange,
  withSubSport,
  withSubSports,
} from "../src/lib/sports";

describe("sports", () => {
  it("resolves built-in sports with the user's changes, then their own", () => {
    let s = withBuiltinChange(NO_SPORT_SETTINGS, "bike", { colour: "#112233", label: "Cycling" });
    s = withBuiltinChange(s, "hike", { hidden: true });
    const { settings } = addCustomSport(s, "Sea kayak", "row");
    const all = resolveSports(settings);
    expect(all.find((d) => d.key === "bike")).toMatchObject({ label: "Cycling", colour: "#112233", builtin: true });
    expect(all.find((d) => d.key === "hike")?.hidden).toBe(true);
    expect(all.at(-1)).toMatchObject({ key: "sea_kayak", label: "Sea kayak", base: "row", builtin: false, colour: DEFAULT_SPORT_COLOURS.row });
  });

  it("drops changes back to the defaults", () => {
    const s = withBuiltinChange(NO_SPORT_SETTINGS, "run", { colour: "#000000" });
    expect(withBuiltinChange(s, "run", { colour: DEFAULT_SPORT_COLOURS.run }).builtin.run).toBeUndefined();
    const subs = withSubSports(NO_SPORT_SETTINGS, "swim", withSubSport(DEFAULT_SUB_SPORTS.swim, "pool", true));
    expect(subs.builtin.swim?.sub_sports).toEqual(["lap_swimming", "open_water", "pool"]);
    expect(withSubSports(subs, "swim", [...DEFAULT_SUB_SPORTS.swim]).builtin.swim).toBeUndefined();
  });

  it("gives new sports keys clear of the built-in ones and each other", () => {
    expect(sportKeyFor("Kayak", [])).toBe("kayak");
    expect(sportKeyFor("Bike", [])).toBe("bike_2");
    expect(sportKeyFor("kayak!", ["kayak"])).toBe("kayak_2");
  });

  it("reads activities' sports, falling back when their own one is gone", () => {
    const { settings } = addCustomSport(NO_SPORT_SETTINGS, "Kayak", "row");
    const defs = resolveSports(settings);
    expect(sportKeyOf({ sport: "row", custom_sport: "kayak" }, defs)).toBe("kayak");
    expect(sportKeyOf({ sport: "row", custom_sport: "kayak" }, resolveSports(removeCustomSport(settings, "kayak")))).toBe("row");
    expect(sportKeyOf({ sport: "run" }, defs)).toBe("run");
  });

  it("patches an activity onto a sport, keeping sub-sports it lists", () => {
    const { settings } = addCustomSport(NO_SPORT_SETTINGS, "Kayak", "row");
    const defs = resolveSports(withSubSports(settings, "kayak", ["sea"]));
    expect(sportPatch("kayak", defs, "sea")).toEqual({ sport: "row", custom_sport: "kayak", sub_sport: "sea" });
    expect(sportPatch("bike", defs, "sea")).toEqual({ sport: "bike", custom_sport: null, sub_sport: null });
    expect(sportPatch("bike", defs, "road")).toEqual({ sport: "bike", custom_sport: null, sub_sport: "road" });
    expect(sportPatch("nope", defs, null)).toBeNull();
  });

  it("parses only well-formed settings", () => {
    const s = parseSportSettings({
      builtin: { bike: { colour: "red", label: " Cycling ", hidden: true }, nope: { label: "x" } },
      custom: [
        { key: "kayak", label: "Kayak", base: "row", colour: "#123456", sub_sports: ["sea", "", "sea"] },
        { key: "run", label: "Clash", base: "run" },
        { key: "x", label: "Bad base", base: "fly" },
      ],
    });
    expect(s.builtin).toEqual({ bike: { label: "Cycling", hidden: true } });
    expect(s.custom).toEqual([{ key: "kayak", label: "Kayak", base: "row", colour: "#123456", sub_sports: ["sea"] }]);
    expect(parseSportSettings(null)).toEqual(NO_SPORT_SETTINGS);
  });
});
