import { describe, expect, it } from "vitest";
import { addDays, distance, duration, heightText, metric, parseHeight, rirText, speed, subSportKey, subSportLabel, weight } from "../src/lib/format";
import { autoImportNews, nothingNewDetail, summarise } from "../src/app/import";
import { rolling } from "../src/state/context";

describe("formatting", () => {
  it("shows reps in reserve at the ceiling as at least that many", () => {
    expect(rirText(null)).toBe("–");
    expect(rirText(0.5)).toBe("0.5");
    expect(rirText(3)).toBe("3");
    expect(rirText(4)).toBe("4+");
    expect(rirText(5)).toBe("5+");
  });

  it("formats durations", () => {
    expect(duration(59)).toBe("0:59");
    expect(duration(3725)).toBe("1:02:05");
    expect(duration(null)).toBe("–");
  });

  it("converts units", () => {
    expect(distance(10_000, "metric")).toBe("10.0 km");
    expect(distance(1609.344, "imperial")).toBe("1.0 mi");
    expect(weight(80, "imperial")).toBe("176.4 lb");
    expect(speed(10, "metric", "bike")).toBe("36.0 km/h");
    expect(speed(1000 / 300, "metric", "run")).toBe("5:00 /km");
    expect(speed(1609.344 / 480, "imperial", "run")).toBe("8:00 /mi");
    expect(speed(100 / 105, "metric", "swim")).toBe("1:45 /100m");
    expect(speed(91.44 / 90, "imperial", "swim")).toBe("1:30 /100yd");
    expect(speed(500 / 120, "metric", "row")).toBe("2:00 /500m");
  });

  it("formats metrics by unit", () => {
    expect(metric(250.4, "watts", "metric")).toBe("250 W");
    expect(metric(3.456, "watts_per_kg", "metric")).toBe("3.46 W/kg");
    expect(metric(0.85, "ratio", "metric")).toBe("0.85");
  });

  it("names sub-sports both ways", () => {
    expect(subSportLabel("open_water")).toBe("Open water");
    expect(subSportLabel("mountain")).toBe("Mountain bike");
    expect(subSportKey(" Bike packing ")).toBe("bike_packing");
    expect(subSportKey("E-bike")).toBe("e_bike");
  });

  it("does date arithmetic on local dates", () => {
    expect(addDays("2025-02-27", 2)).toBe("2025-03-01");
    expect(rolling("6w", new Date(2025, 2, 31)).range).toEqual({ from: "2025-02-18", to: "2025-03-31" });
  });
});

describe("heights", () => {
  it("reads centimetres, or feet and inches", () => {
    expect(parseHeight("181", "metric")).toBe(181);
    expect(parseHeight("5'11\"", "imperial")).toBeCloseTo(180.34);
    expect(parseHeight("5 ft 11 in", "imperial")).toBeCloseTo(180.34);
    expect(parseHeight("5' 11", "imperial")).toBeCloseTo(180.34);
    expect(parseHeight("6'", "imperial")).toBeCloseTo(182.88);
    expect(parseHeight("71", "imperial")).toBeCloseTo(180.34);
    expect(parseHeight("", "metric")).toBeNull();
    expect(parseHeight("tall", "imperial")).toBeNull();
  });

  it("writes what it reads", () => {
    expect(heightText(180.34, "imperial")).toBe("5'11\"");
    expect(parseHeight(heightText(180.34, "imperial"), "imperial")).toBeCloseTo(180.34);
    expect(heightText(181.4, "metric")).toBe("181");
    expect(heightText(null, "metric")).toBe("");
  });
});

describe("import summaries", () => {
  it("counts outcomes", () => {
    expect(
      summarise([
        { path: "a", index: 0, outcome: { status: "imported", id: 1 } },
        { path: "b", index: 0, outcome: { status: "duplicate", existing: 1 } },
        { path: "c", index: 0, outcome: { status: "likely_duplicate", existing: 1 } },
      ]),
    ).toBe("1 imported, 1 already imported, 1 possible duplicates");
    expect(summarise([])).toBe("nothing to import");
    expect(summarise([{ path: "a", index: 0, outcome: { status: "staged", id: 2, likely_duplicate: null } }])).toBe("1 waiting for review");
  });

  it("says what a scan that found nothing checked", () => {
    expect(nothingNewDetail([])).toBe("The watched folders have no files (modified in the chosen timeframe).");
    expect(
      nothingNewDetail([
        { path: "a.fit", index: 0, outcome: { status: "duplicate", existing: 1 } },
        { path: "b.tcx", index: 0, outcome: { status: "duplicate", existing: 2 } },
        { path: "b.tcx", index: 1, outcome: { status: "duplicate", existing: 3 } },
        { path: "c.fit", index: 0, outcome: { status: "ignored" } },
      ]),
    ).toBe("Checked 3 files: 2 already imported, 1 not offered again.");
  });

  it("tells when an auto-import found something", () => {
    const known = { path: "a", index: 0, outcome: { status: "duplicate" as const, existing: 1 } };
    const ignored = { path: "b", index: 0, outcome: { status: "ignored" as const } };
    expect(autoImportNews([known, ignored])).toBe(false);
    expect(autoImportNews([known, { path: "c", index: 0, outcome: { status: "failed", error: "bad" } }])).toBe(true);
  });
});
