import { describe, expect, it } from "vitest";
import type { Threshold, ZoneSet } from "../src/api/bindings";
import {
  classifySource,
  fromInput,
  groupThresholdsBySport,
  groupZoneSetsByKindAndSport,
  inputUnit,
  thresholdInEffect,
  toInput,
} from "../src/lib/thresholds";

describe("threshold input", () => {
  it("round-trips pace", () => {
    const mps = fromInput("threshold_pace", "4:10", "metric")!;
    expect(mps).toBeCloseTo(1000 / 250);
    expect(toInput("threshold_pace", mps, "metric")).toBe("4:10");
  });

  it("types pace in the sport's unit when given", () => {
    // A swimmer's threshold pace (critical swim speed) per 100 m.
    expect(inputUnit("threshold_pace", "metric", "100m")).toBe("min/100m");
    expect(fromInput("threshold_pace", "1:40", "metric", "100m")).toBeCloseTo(1);
    expect(toInput("threshold_pace", 1, "metric", "100m")).toBe("1:40");
    expect(inputUnit("threshold_pace", "imperial")).toBe("min/mi");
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

describe("source classification and athlete tables", () => {
  it("classifies GC, fit/test, and manual sources", () => {
    expect(classifySource("goldencheetah:power.zones")).toBe("gc");
    expect(classifySource("goldencheetah:hr.zones")).toBe("gc");
    expect(classifySource("cp_fit:12")).toBe("fit");
    expect(classifySource("aet_test:7")).toBe("fit");
    expect(classifySource("ant_test:9")).toBe("fit");
    expect(classifySource("manual")).toBe("manual");
    expect(classifySource("")).toBe("manual");
  });

  it("groups thresholds by sport and splits same-date rows by source", () => {
    const rows: Threshold[] = [
      { id: 1, sport: "bike", sub_sport: null, kind: "cp", value: 270, valid_from: "2024-05-01", source: "goldencheetah:power.zones" },
      { id: 2, sport: "bike", sub_sport: null, kind: "w_prime", value: 20_000, valid_from: "2024-05-01", source: "goldencheetah:power.zones" },
      { id: 3, sport: "bike", sub_sport: null, kind: "lthr", value: 175, valid_from: "2024-05-01", source: "goldencheetah:hr.zones" },
      { id: 4, sport: "bike", sub_sport: null, kind: "cp", value: 278, valid_from: "2024-05-01", source: "cp_fit:5" },
      { id: 5, sport: "bike", sub_sport: null, kind: "w_prime", value: 18_500, valid_from: "2024-05-01", source: "cp_fit:5" },
      { id: 6, sport: "run", sub_sport: null, kind: "lthr", value: 182, valid_from: "2024-06-01", source: "manual" },
      { id: 7, sport: null, sub_sport: null, kind: "rest_hr", value: 48, valid_from: "2024-01-01", source: "manual" },
    ];

    const tables = groupThresholdsBySport(rows);
    expect(tables.map((t) => t.sport)).toEqual([null, "bike", "run"]);

    const bike = tables[1];
    expect(bike.columns).toEqual(["cp", "w_prime", "lthr"]);
    // Same date 2024-05-01 splits cleanly into Fit row + GC row.
    expect(bike.rows).toHaveLength(2);
    expect(bike.rows.map((r) => [r.valid_from, r.sourceKind, r.cells.cp?.value, r.cells.lthr?.value])).toEqual([
      ["2024-05-01", "fit", 278, undefined],
      ["2024-05-01", "gc", 270, 175],
    ]);
    // Both GC power and GC hr on the same date share the GC row with all 3 items tracked.
    expect(bike.rows[1].items).toHaveLength(3);
  });

  it("groups zone sets by kind first, then sport, computing Z1..ZN column count", () => {
    const sets: ZoneSet[] = [
      {
        id: 1,
        sport: "bike",
        sub_sport: null,
        kind: "power",
        bounds: [{ value: 0 }, { percent: 55, of: "cp" }, { percent: 75, of: "cp" }],
        names: ["Z1", "Z2", "Z3"],
        valid_from: "2024-01-01",
        source: "goldencheetah:power.zones",
      },
      {
        id: 2,
        sport: "bike",
        sub_sport: null,
        kind: "power",
        bounds: [{ value: 0 }, { percent: 55, of: "cp" }, { percent: 75, of: "cp" }, { percent: 90, of: "cp" }, { percent: 105, of: "cp" }],
        names: ["Z1", "Z2", "Z3", "Z4", "Z5"],
        valid_from: "2024-05-01",
        source: "manual",
      },
      {
        id: 3,
        sport: "run",
        sub_sport: null,
        kind: "hr",
        bounds: [{ value: 0 }, { percent: 68, of: "lthr" }],
        names: ["Z1", "Z2"],
        valid_from: "2024-03-01",
        source: "goldencheetah:run-hr.zones",
      },
    ];

    const sections = groupZoneSetsByKindAndSport(sets);
    expect(sections.map((s) => s.kind)).toEqual(["hr", "power"]);
    expect(sections[0].tables[0].sport).toBe("run");
    expect(sections[0].tables[0].maxZones).toBe(2);
    expect(sections[0].tables[0].rows[0].sourceKind).toBe("gc");

    const bikePower = sections[1].tables[0];
    expect(bikePower.sport).toBe("bike");
    expect(bikePower.maxZones).toBe(5);
    // Newest date first.
    expect(bikePower.rows.map((r) => [r.set.valid_from, r.sourceKind])).toEqual([
      ["2024-05-01", "manual"],
      ["2024-01-01", "gc"],
    ]);
  });
});
