import { describe, expect, it } from "vitest";
import type { SegmentEffort } from "../src/api/bindings";
import { NO_FILTER, chooseEfforts, effortLabel, filterEfforts, sortEfforts } from "../src/lib/efforts";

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
});
