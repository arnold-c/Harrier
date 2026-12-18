import { afterEach, describe, expect, it, vi } from "vitest";
import { writable } from "svelte/store";
import type { RangeStats } from "../src/api/bindings";
import { rangeStatsPane, selectionSeconds, statRows } from "../src/charts/range-stats";
import type { ChartContext, SecondsRange } from "../src/charts/types";

const stats = (over: Partial<RangeStats> = {}): RangeStats => ({
  start_s: 0,
  end_s: 600,
  duration_s: 600,
  moving_s: 600,
  distance_m: 2000,
  ascent_m: null,
  vam: null,
  np: null,
  work_kj: null,
  avg_power_wkg: null,
  np_wkg: null,
  avg_gap_speed: null,
  drift: null,
  channels: [{ channel: "hr", avg: 150.4, max: 171, min: 120 }],
  ...over,
});

describe("range stats", () => {
  afterEach(() => vi.useRealTimers());

  it("lists the numbers a stretch has, as pace on foot", () => {
    const rows = statRows(stats(), "metric", "run");
    expect(rows).toEqual([
      { label: "Time", value: "10:00" },
      { label: "Distance", value: "2.00 km" },
      { label: "Pace", value: "5:00 /km" },
      { label: "HR", value: "150 / 171 bpm" },
    ]);
    expect(statRows(stats(), "metric", "bike").find((r) => r.label === "Speed")?.value).toBe("12.0 km/h");
  });

  it("reads selections on the distance axis through the distance a second", () => {
    const d = new Float32Array([0, 5, 10, 15, 20, 25]);
    expect(selectionSeconds([5, 20], "distance", d)).toEqual({ start_s: 1, end_s: 4 });
    expect(selectionSeconds([5, 20], "time", null)).toEqual({ start_s: 5, end_s: 20 });
    expect(selectionSeconds([5, 20], "distance", null)).toBeNull();
  });

  it("shows the hovered lap, else the selection, else the whole activity", async () => {
    vi.useFakeTimers();
    const hoverRange = writable<SecondsRange | null>(null);
    const selection = writable<[number, number] | null>(null);
    const asked: [number, number][] = [];
    const ctx = {
      xAxis: "time",
      units: "metric",
      activity: { id: 1, sport: "run", date: "2026-01-01" },
      hoverRange,
      selection,
      actions: {
        rangeStats: (a: number, b: number) => {
          asked.push([a, b]);
          return Promise.resolve(stats());
        },
      },
    } as unknown as ChartContext;
    const pane = rangeStatsPane(ctx, { distance: () => null, labelFor: (r) => (r.start_s === 60 ? "Lap 2" : null) });
    const settle = async () => {
      await vi.advanceTimersByTimeAsync(100);
    };
    await settle();
    expect(pane.el.querySelector(".rs-title")?.textContent).toBe("Whole activity");
    selection.set([0, 30]);
    await settle();
    expect(pane.el.querySelector(".rs-title")?.textContent).toBe("Selection 0:00–0:30");
    hoverRange.set({ start_s: 60, end_s: 120 });
    await settle();
    expect(pane.el.querySelector(".rs-title")?.textContent).toBe("Lap 2");
    hoverRange.set(null);
    await settle();
    expect(pane.el.querySelector(".rs-title")?.textContent).toBe("Selection 0:00–0:30");
    // Each stretch is asked for once.
    expect(asked).toEqual([
      [0, 1e9],
      [0, 30],
      [60, 120],
    ]);
    pane.destroy();
  });
});
