import { readable } from "svelte/store";
import { describe, expect, it } from "vitest";
import type { CapacitySeries, PlanVsActualDay } from "../src/api/bindings";
import { drawCapacityForecast, drawPlanLoad, drawPredictionActual } from "../src/charts/planner";
import { chartType, chartsFor } from "../src/charts/registry";
import type { ChartContext } from "../src/charts/types";

function mockCtx(): ChartContext {
  return {
    units: "metric",
    unitsFor: () => "metric",
    theme: "light",
    xAxis: "time",
    hover: readable(null),
    selection: readable(null),
    setHover() {},
    setSelection() {},
    setXAxis() {},
    openActivity() {},
    activity: null,
    range: { from: "2026-01-01", to: "2026-03-01" },
    season: null,
    fetch: async () => [],
  };
}

const sampleSeries: CapacitySeries = {
  capacity: "bike_cp_curve",
  unit: "W",
  points: [
    { date: "2026-01-01", mean: 270, sd: 12, is_forecast: false },
    { date: "2026-01-15", mean: 278, sd: 10, is_forecast: false },
    { date: "2026-02-01", mean: 286, sd: 9, is_forecast: false },
    { date: "2026-02-08", mean: 290, sd: 11, is_forecast: true },
    { date: "2026-02-15", mean: 294, sd: 13, is_forecast: true },
  ],
  observations: [
    { date: "2026-01-05", value: 272, kind: "exact", rpe: 10 },
    { date: "2026-01-18", value: 280, kind: "lower_bound", rpe: 8 },
    { date: "2026-01-25", value: 295, kind: "upper_bound", rpe: 9.5 },
    { date: "2026-01-28", value: 279, kind: "sub_maximal", rpe: 7 },
  ],
  epochs: [
    {
      id: 1,
      capacity: "bike_cp_curve",
      start_date: "2026-01-14",
      source: "detected",
      probability: 0.82,
      status: "proposed",
    },
    {
      id: 2,
      capacity: "bike_cp_curve",
      start_date: "2026-01-20",
      source: "detected",
      probability: 0.61,
      status: "dismissed",
    },
  ],
  goals: [
    {
      id: 1,
      event_id: null,
      date: "2026-02-14",
      capacity: "bike_cp_curve",
      target_value: 300,
      weight: 1,
    },
  ],
  predictions: [
    {
      id: 1,
      capacity: "bike_cp_curve",
      made_on: "2026-01-04",
      for_date: "2026-01-05",
      mean: 270,
      sd: 8,
      actual: 272,
      kind: "exact",
      rpe: 10,
      model_id: "linear_ff",
    },
    {
      id: 2,
      capacity: "bike_cp_curve",
      made_on: "2026-01-17",
      for_date: "2026-01-18",
      mean: 279,
      sd: 9,
      actual: 280,
      kind: "lower_bound",
      rpe: 8,
      model_id: "linear_ff",
    },
  ],
};

describe("adaptive planner charts", () => {
  it("registers capacity-forecast, prediction-actual, and plan-load on overview", () => {
    const ids = chartsFor("overview").map((c) => c.id);
    expect(ids).toContain("capacity-forecast");
    expect(ids).toContain("prediction-actual");
    expect(ids).toContain("plan-load");

    const cf = chartType("capacity-forecast")!;
    const reqs = cf.requests(cf.defaultConfig, mockCtx());
    expect(reqs).toEqual([
      {
        kind: "capacity-forecast",
        capacity: "bike_cp_curve",
        from: "2026-01-01",
        to: "2026-03-01",
        include_planned: true,
      },
    ]);

    const pl = chartType("plan-load")!;
    expect(pl.requests(pl.defaultConfig, mockCtx())).toEqual([
      { kind: "plan", from: "2026-01-01", to: "2026-03-01" },
    ]);
  });

  it("draws capacity forecast with CI band, exact/bounded points, non-dismissed epochs, and goals", () => {
    const el = document.createElement("div");
    drawCapacityForecast(el, sampleSeries, 560, 260);
    expect(el.querySelector(".ci-band")).not.toBeNull();
    expect(el.querySelector(".capacity-history-line")).not.toBeNull();
    expect(el.querySelector(".capacity-forecast-line")).not.toBeNull();
    expect(el.querySelectorAll(".obs-exact").length).toBe(1);
    expect(el.querySelectorAll(".obs-lower").length).toBe(1);
    expect(el.querySelectorAll(".obs-upper").length).toBe(1);
    expect(el.querySelectorAll(".obs-submax").length).toBe(1);
    // Dismissed epoch is hidden; proposed epoch is drawn.
    expect(el.querySelectorAll(".epoch-line").length).toBe(1);
    expect(el.querySelectorAll(".goal-line").length).toBe(1);
  });

  it("draws prediction-vs-actual scatter with identity line and points", () => {
    const el = document.createElement("div");
    drawPredictionActual(el, sampleSeries, 400, 260);
    expect(el.querySelector(".identity-line")).not.toBeNull();
    expect(el.querySelectorAll(".pred-actual-point").length).toBe(2);
  });

  it("draws planned vs actual load bars", () => {
    const days: PlanVsActualDay[] = [
      {
        date: "2026-02-01",
        template_id: "z2_ride",
        template_name: "Z2 endurance ride",
        sport: "bike",
        planned_load: 85,
        actual_load: 82,
        is_test: false,
        pinned: false,
        committed: true,
      },
      {
        date: "2026-02-02",
        template_id: "easy_run",
        template_name: "Easy run",
        sport: "run",
        planned_load: 55,
        actual_load: 0,
        is_test: false,
        pinned: true,
        committed: false,
      },
    ];
    const el = document.createElement("div");
    drawPlanLoad(el, days, 480, 240);
    expect(el.querySelectorAll(".bar-planned").length).toBe(2);
    expect(el.querySelectorAll(".bar-actual").length).toBe(1);
  });
});
