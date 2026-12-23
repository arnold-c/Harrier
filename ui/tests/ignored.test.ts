import { describe, expect, it } from "vitest";
import type { IgnoredFile } from "../src/api/bindings";
import { NO_IGNORED_FILTER, filterIgnored, ignoredDate, ignoredSports, ignoredSubSports } from "../src/lib/ignored";

const file = (hash: string, at: string, activity: Partial<NonNullable<IgnoredFile["activity"]>> | null, reason: IgnoredFile["reason"] = "merged"): IgnoredFile => ({
  file_hash: hash,
  path: `/watch/${hash}.fit`,
  reason,
  at,
  matched: null,
  activity: activity && {
    start_utc: "2025-06-01T08:00:00Z",
    tz_offset_s: 0,
    sport: "swim",
    sub_sport: "lap_swimming",
    name: "Morning swim",
    duration_s: 1800,
    ...activity,
  },
});

describe("the ignore list", () => {
  const swim = file("swim", "2025-07-01T00:00:00Z", { start_utc: "2025-06-02T23:30:00Z", tz_offset_s: 3600 });
  const ride = file("ride", "2025-07-02T00:00:00Z", { start_utc: "2025-06-10T08:00:00Z", sport: "bike", sub_sport: "road", name: "Hill reps" }, "deleted");
  const open = file("open", "2025-07-03T00:00:00Z", { start_utc: "2025-05-20T08:00:00Z", sub_sport: "open_water" });
  const junk = file("junk", "2025-07-04T00:00:00Z", null, "unreadable");
  const all = [swim, ride, open, junk];
  const hashes = (q: Partial<typeof NO_IGNORED_FILTER>) => filterIgnored(all, { ...NO_IGNORED_FILTER, ...q }).map((f) => f.file_hash);

  it("dates a file by its activity's local start", () => {
    expect(ignoredDate(swim)).toBe("2025-06-03");
    expect(ignoredDate(junk)).toBeNull();
  });

  it("lists the newest activity first, unknown ones last", () => {
    expect(hashes({})).toEqual(["ride", "swim", "open", "junk"]);
  });

  it("narrows by date, sport, sub-sport, reason and name", () => {
    expect(hashes({ from: "2025-06-01", to: "2025-06-05" })).toEqual(["swim"]);
    expect(hashes({ sport: "swim" })).toEqual(["swim", "open"]);
    expect(hashes({ sport: "swim", subSport: "lap_swimming" })).toEqual(["swim"]);
    expect(hashes({ reason: "deleted" })).toEqual(["ride"]);
    expect(hashes({ text: "hill" })).toEqual(["ride"]);
    expect(hashes({ text: "junk" })).toEqual(["junk"]);
  });

  it("offers the sports and sub-sports the files have", () => {
    expect(ignoredSports(all)).toEqual(["bike", "swim"]);
    expect(ignoredSubSports(all, "swim")).toEqual(["lap_swimming", "open_water"]);
    expect(ignoredSubSports(all, "")).toEqual(["lap_swimming", "open_water", "road"]);
  });
});
