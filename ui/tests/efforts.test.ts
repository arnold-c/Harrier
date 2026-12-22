import { describe, expect, it } from "vitest";
import type { SegmentEffort } from "../src/api/bindings";
import {
  DEFAULT_EFFORT_COLUMNS,
  NO_FILTER,
  chooseEfforts,
  effortColumns,
  effortLabel,
  filterEfforts,
  linesAt,
  linesAtTime,
  powerPerBeat,
  sortEfforts,
  spreadLabels,
  withColumn,
} from "../src/lib/efforts";
import type { EffortLine } from "../src/lib/efforts";

function effort(id: number, date: string, elapsed_s: number, avg_hr: number | null = null, avg_power: number | null = null): SegmentEffort {
  return {
    id,
    segment_id: 1,
    activity_id: id,
    date,
    segment_name: "Climb",
    activity_name: `Ride ${id}`,
    start_s: 0,
    end_s: elapsed_s,
    elapsed_s,
    avg_speed: null,
    avg_power,
    avg_hr,
    vam: null,
  };
}

const efforts = [
  effort(1, "2025-01-05", 300, 150, 250),
  effort(2, "2025-03-01", 280, 165, 280),
  effort(3, "2025-06-10", 290, null, 270),
  effort(4, "2026-01-02", 310, 140, null),
];

describe("effort filters", () => {
  it("keeps every effort, fastest first, without a filter", () => {
    expect(filterEfforts(efforts, NO_FILTER).map((e) => e.id)).toEqual([2, 3, 1, 4]);
  });

  it("filters by inclusive dates, then keeps the fastest N", () => {
    expect(filterEfforts(efforts, { from: "2025-01-05", to: "2025-06-10", top: null }).map((e) => e.id)).toEqual([2, 3, 1]);
    expect(filterEfforts(efforts, { from: "2025-02-01", to: null, top: 2 }).map((e) => e.id)).toEqual([2, 3]);
  });

  it("filters by HR and power ranges, leaving out efforts without them", () => {
    expect(filterEfforts(efforts, { ...NO_FILTER, minHr: 145 }).map((e) => e.id)).toEqual([2, 1]);
    expect(filterEfforts(efforts, { ...NO_FILTER, maxHr: 155, minPower: 200 }).map((e) => e.id)).toEqual([1]);
  });

  it("ticks every shown effort but the dropped ones, anchored on the fastest ticked", () => {
    const { shown, ticked, anchor } = chooseEfforts(efforts, { filter: { from: null, to: null, top: 3 }, dropped: [2] });
    expect(shown.map((e) => e.id)).toEqual([2, 3, 1]);
    expect(ticked.map((e) => e.id)).toEqual([3, 1]);
    expect(anchor?.id).toBe(3);
    expect(chooseEfforts(efforts, { filter: NO_FILTER, dropped: [], anchor: 4 }).anchor?.id).toBe(4);
  });

  it("sorts by a column with missing values last", () => {
    expect(sortEfforts(efforts, "hr", true).map((e) => e.id)).toEqual([2, 1, 4, 3]);
    expect(sortEfforts(efforts, "hr", false).map((e) => e.id)).toEqual([4, 1, 2, 3]);
    expect(sortEfforts(efforts, "date", true).map((e) => e.id)).toEqual([4, 3, 2, 1]);
  });

  it("labels an effort by date and activity", () => {
    expect(effortLabel(efforts[0])).toBe("2025-01-05 · Ride 1");
  });

  it("sorts by power per heartbeat", () => {
    expect(powerPerBeat(efforts[0])).toBeCloseTo(250 / 150);
    expect(powerPerBeat(efforts[2])).toBeNull();
    expect(sortEfforts(efforts, "power_hr", true).map((e) => e.id)).toEqual([2, 1, 3, 4]);
  });
});

describe("effort table columns", () => {
  it("reads a setting in table order, ignoring unknown names", () => {
    expect(effortColumns(undefined)).toEqual(DEFAULT_EFFORT_COLUMNS);
    expect(effortColumns(["vam", "date", "bogus"])).toEqual(["date", "vam"]);
    expect(effortColumns([])).toEqual([]);
  });

  it("shows or hides one column, keeping the order", () => {
    expect(withColumn(["date", "vam"], "vam", false)).toEqual(["date"]);
    expect(withColumn(["date", "vam"], "time", true)).toEqual(["date", "time", "vam"]);
    expect(withColumn(["date"], "date", true)).toEqual(["date"]);
  });
});

describe("spreadLabels", () => {
  const id = (v: number) => v;

  it("labels the ends, then points spread between", () => {
    expect(spreadLabels([5, 0, 100, 50, 49, 75, 26], id, 3, 10)).toEqual([0, 49, 100]);
    expect(spreadLabels([0, 10, 20, 30, 40, 50, 60, 70, 80], id, 5, 5)).toEqual([0, 20, 40, 60, 80]);
  });

  it("never puts two labels closer than the spacing", () => {
    expect(spreadLabels([0, 1, 2, 3, 30], id, 5, 10)).toEqual([0, 30]);
    expect(spreadLabels([0, 3, 14, 20, 40], id, 5, 10)).toEqual([0, 14, 40]);
  });

  it("puts the given points ahead of the spread", () => {
    expect(spreadLabels([0, 40, 45, 50, 100], id, 3, 10, [45])).toEqual([0, 45, 100]);
    expect(spreadLabels([0, 40, 100], id, 3, 10, [7])).toEqual([0, 40, 100]);
  });

  it("labels nothing without room or points", () => {
    expect(spreadLabels([], id, 3, 10)).toEqual([]);
    expect(spreadLabels([1, 2], id, 0, 10)).toEqual([]);
    expect(spreadLabels([4], id, 3, 10)).toEqual([4]);
  });
});

describe("overlay points under the pointer", () => {
  const line = (title: string, pts: [number, number][]): EffortLine => ({ colour: "#000", title, pts, ts: pts.map((_, i) => i * 10), anchor: false });
  const a = line("a", [
    [0, 0],
    [100, 2],
    [200, 5],
  ]);
  const b = line("b", [
    [0, 0],
    [100, -1],
  ]);

  it("takes each line's nearest point", () => {
    const at = linesAt([a, b], 60);
    expect(at.map((p) => [p.line.title, p.x, p.y, p.t])).toEqual([
      ["a", 100, 2, 10],
      ["b", 100, -1, 10],
    ]);
    expect(linesAt([a], 50).map((p) => p.x)).toEqual([0]);
  });

  it("leaves out lines that do not reach the pointer", () => {
    expect(linesAt([a, b], 150).map((p) => p.line.title)).toEqual(["a"]);
    expect(linesAt([a, b], -1)).toEqual([]);
  });

  it("places each line at a replay's time, keeping finished efforts at their end", () => {
    expect(linesAtTime([a, b], 14).map((p) => [p.line.title, p.x, p.y])).toEqual([
      ["a", 100, 2],
      ["b", 100, -1],
    ]);
    expect(linesAtTime([a, b], 30).map((p) => [p.line.title, p.x])).toEqual([
      ["a", 200],
      ["b", 100],
    ]);
  });
});
