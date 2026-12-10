// Adaptive planner charts: capacity forecast (mean + 80% CI band, exact/bounded
// test markers, epoch boundaries, goal lines), prediction-vs-actual calibration
// scatter (coloured by RPE), and planned-vs-actual daily load.

import * as d3 from "d3";
import type { CapacitySeries, DataRequest, PlanVsActualDay } from "../api/bindings";
import { SPORT_COLOURS, parseDate } from "../lib/format";
import type { ChartContext, ChartType, DataResult } from "./types";
import { errors, frame, message, pick } from "./util";

const Z80 = 1.28155;

function mountChart<C>(
  el: HTMLElement,
  data: DataResult[],
  config: C,
  draw: (state: { data: DataResult[]; config: C; width: number; height: number }) => void,
) {
  const state = { data, config, width: el.clientWidth || 520, height: el.clientHeight || 260 };
  draw(state);
  return {
    update(d: DataResult[], c: C) {
      state.data = d;
      state.config = c;
      draw(state);
    },
    resize(w: number, h: number) {
      state.width = w;
      state.height = h;
      draw(state);
    },
    destroy() {
      el.innerHTML = "";
    },
  };
}

/** Standalone renderer for the capacity forecast chart (used by both tile charts and PlanView). */
export function drawCapacityForecast(
  el: HTMLElement,
  series: CapacitySeries,
  width: number,
  height: number,
): void {
  if (series.points.length === 0 && series.observations.length === 0) {
    message(el, "No capacity estimates yet. Fit the model or log a test.");
    return;
  }

  const { svg, g, margin } = frame(el, { top: 20, right: 24, bottom: 28, left: 52 });
  const w = Math.max(120, width - margin.left - margin.right);
  const h = Math.max(100, height - margin.top - margin.bottom);
  svg.attr("viewBox", `0 0 ${width} ${height}`);

  const allDates: Date[] = [
    ...series.points.map((p) => parseDate(p.date)),
    ...series.observations.map((o) => parseDate(o.date)),
    ...series.goals.filter((gl) => gl.date).map((gl) => parseDate(gl.date!)),
  ];
  const allVals: number[] = [
    ...series.points.flatMap((p) => [p.mean - Z80 * p.sd, p.mean + Z80 * p.sd]),
    ...series.observations.map((o) => o.value),
    ...series.goals.filter((gl) => gl.target_value !== null).map((gl) => gl.target_value!),
  ];

  const [dMin, dMax] = d3.extent(allDates) as [Date, Date];
  const padMs = dMin.getTime() === dMax.getTime() ? 86_400_000 * 7 : 0;
  const x = d3
    .scaleTime()
    .domain([new Date(dMin.getTime() - padMs), new Date(dMax.getTime() + padMs)])
    .range([0, w]);

  const [vMin, vMax] = d3.extent(allVals) as [number, number];
  const vPad = Math.max(5, (vMax - vMin) * 0.12);
  const y = d3
    .scaleLinear()
    .domain([Math.max(0, vMin - vPad), vMax + vPad])
    .nice()
    .range([h, 0]);

  g.append("g").attr("class", "axis").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(6));
  g.append("g")
    .attr("class", "axis")
    .call(d3.axisLeft(y).ticks(5).tickFormat((d) => `${d} ${series.unit}`));

  // Epoch boundaries (excluding dismissed).
  for (const ep of series.epochs.filter((e) => e.status !== "dismissed")) {
    const ex = x(parseDate(ep.start_date));
    if (ex < 0 || ex > w) continue;
    g.append("line")
      .attr("class", "epoch-line")
      .attr("x1", ex)
      .attr("x2", ex)
      .attr("y1", 0)
      .attr("y2", h)
      .attr("stroke", ep.status === "confirmed" ? "#f28e2b" : "#9c755f")
      .attr("stroke-dasharray", "4,3")
      .attr("stroke-width", 1.5);
    g.append("text")
      .attr("x", ex + 4)
      .attr("y", 11)
      .attr("font-size", 10)
      .attr("fill", ep.status === "confirmed" ? "#f28e2b" : "#9c755f")
      .text(`Epoch (${Math.round(ep.probability * 100)}%)`);
  }

  // Goal dates as vertical event lines.
  for (const goal of series.goals) {
    if (!goal.date) continue;
    const gx = x(parseDate(goal.date));
    if (gx < 0 || gx > w) continue;
    g.append("line")
      .attr("class", "goal-line")
      .attr("x1", gx)
      .attr("x2", gx)
      .attr("y1", 0)
      .attr("y2", h)
      .attr("stroke", "#59a14f")
      .attr("stroke-dasharray", "6,3")
      .attr("stroke-width", 1.8);
    g.append("text")
      .attr("x", gx - 4)
      .attr("y", 12)
      .attr("text-anchor", "end")
      .attr("font-size", 10)
      .attr("fill", "#59a14f")
      .text(goal.target_value ? `Goal ${Math.round(goal.target_value)} ${series.unit}` : "Goal");
  }

  // Shaded 80% uncertainty range.
  if (series.points.length > 0) {
    const area = d3
      .area<CapacitySeries["points"][number]>()
      .x((p) => x(parseDate(p.date)))
      .y0((p) => y(Math.max(0, p.mean - Z80 * p.sd)))
      .y1((p) => y(p.mean + Z80 * p.sd));
    g.append("path")
      .datum(series.points)
      .attr("class", "ci-band")
      .attr("fill", "#4e79a7")
      .attr("fill-opacity", 0.16)
      .attr("d", area);

    const line = d3
      .line<CapacitySeries["points"][number]>()
      .x((p) => x(parseDate(p.date)))
      .y((p) => y(p.mean));

    const hist = series.points.filter((p) => !p.is_forecast);
    const fcast = series.points.filter((p) => p.is_forecast);

    if (hist.length > 0) {
      g.append("path")
        .datum(hist)
        .attr("class", "capacity-history-line")
        .attr("fill", "none")
        .attr("stroke", "#4e79a7")
        .attr("stroke-width", 2)
        .attr("d", line);
    }
    if (fcast.length > 0) {
      const joined = hist.length > 0 ? [hist[hist.length - 1], ...fcast] : fcast;
      g.append("path")
        .datum(joined)
        .attr("class", "capacity-forecast-line")
        .attr("fill", "none")
        .attr("stroke", "#4e79a7")
        .attr("stroke-width", 2)
        .attr("stroke-dasharray", "5,4")
        .attr("d", line);
    }
  }

  // Observation markers: filled for exact, open upward/downward arrows for lower/upper bounds.
  const tri = d3.symbol().type(d3.symbolTriangle).size(52);
  for (const obs of series.observations) {
    const ox = x(parseDate(obs.date));
    const oy = y(obs.value);
    if (obs.kind === "exact") {
      g.append("circle")
        .attr("class", "obs-exact")
        .attr("cx", ox)
        .attr("cy", oy)
        .attr("r", 4.2)
        .attr("fill", "#e15759")
        .attr("stroke", "#fff")
        .attr("stroke-width", 1)
        .append("title")
        .text(`${obs.date}: ${obs.value.toFixed(1)} ${series.unit} (exact${obs.rpe ? `, RPE ${obs.rpe}` : ""})`);
    } else if (obs.kind === "lower_bound") {
      g.append("path")
        .attr("class", "obs-lower")
        .attr("d", tri()!)
        .attr("transform", `translate(${ox},${oy})`)
        .attr("fill", "none")
        .attr("stroke", "#59a14f")
        .attr("stroke-width", 1.8)
        .append("title")
        .text(`${obs.date}: >= ${obs.value.toFixed(1)} ${series.unit} (lower bound${obs.rpe ? `, RPE ${obs.rpe}` : ""})`);
    } else if (obs.kind === "upper_bound") {
      g.append("path")
        .attr("class", "obs-upper")
        .attr("d", tri()!)
        .attr("transform", `translate(${ox},${oy}) rotate(180)`)
        .attr("fill", "none")
        .attr("stroke", "#f28e2b")
        .attr("stroke-width", 1.8)
        .append("title")
        .text(`${obs.date}: <= ${obs.value.toFixed(1)} ${series.unit} (upper bound${obs.rpe ? `, RPE ${obs.rpe}` : ""})`);
    } else {
      g.append("circle")
        .attr("class", "obs-submax")
        .attr("cx", ox)
        .attr("cy", oy)
        .attr("r", 2.8)
        .attr("fill", "none")
        .attr("stroke", "#76b7b2")
        .attr("stroke-width", 1.2)
        .append("title")
        .text(`${obs.date}: ~${obs.value.toFixed(1)} ${series.unit} (sub-max${obs.rpe ? `, RPE ${obs.rpe}` : ""})`);
    }
  }
}

/** Standalone renderer for the prediction-versus-actual calibration chart. */
export function drawPredictionActual(
  el: HTMLElement,
  series: CapacitySeries,
  width: number,
  height: number,
): void {
  const pts = series.predictions.filter((p) => p.actual !== null);
  if (pts.length === 0) {
    message(el, "No prediction-vs-actual test outcomes yet. Run a backtest to evaluate calibration.");
    return;
  }

  const { svg, g, margin } = frame(el, { top: 18, right: 24, bottom: 34, left: 52 });
  const w = Math.max(120, width - margin.left - margin.right);
  const h = Math.max(100, height - margin.top - margin.bottom);
  svg.attr("viewBox", `0 0 ${width} ${height}`);

  const vals = pts.flatMap((p) => [p.mean - Z80 * p.sd, p.mean + Z80 * p.sd, p.actual!]);
  const [lo, hi] = d3.extent(vals) as [number, number];
  const pad = Math.max(4, (hi - lo) * 0.1);
  const dom: [number, number] = [Math.max(0, lo - pad), hi + pad];

  const x = d3.scaleLinear().domain(dom).nice().range([0, w]);
  const y = d3.scaleLinear().domain(dom).nice().range([h, 0]);
  const rpeColor = d3.scaleSequential(d3.interpolateRdYlBu).domain([10, 6]);

  g.append("g").attr("class", "axis").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(5));
  g.append("g").attr("class", "axis").call(d3.axisLeft(y).ticks(5));

  g.append("text")
    .attr("x", w / 2)
    .attr("y", h + 28)
    .attr("text-anchor", "middle")
    .attr("font-size", 11)
    .attr("fill", "currentColor")
    .text(`Predicted (${series.unit})`);

  // Identity reference line y = x.
  const [d0, d1] = x.domain();
  g.append("line")
    .attr("class", "identity-line")
    .attr("x1", x(d0))
    .attr("y1", y(d0))
    .attr("x2", x(d1))
    .attr("y2", y(d1))
    .attr("stroke", "#888")
    .attr("stroke-dasharray", "4,4");

  for (const p of pts) {
    const px = x(p.mean);
    const py = y(p.actual!);
    const fill = p.rpe !== null ? rpeColor(p.rpe) : "#4e79a7";

    // Horizontal 80% prediction interval bar.
    g.append("line")
      .attr("x1", x(p.mean - Z80 * p.sd))
      .attr("x2", x(p.mean + Z80 * p.sd))
      .attr("y1", py)
      .attr("y2", py)
      .attr("stroke", fill)
      .attr("stroke-opacity", 0.45)
      .attr("stroke-width", 2);

    g.append("circle")
      .attr("class", "pred-actual-point")
      .attr("cx", px)
      .attr("cy", py)
      .attr("r", 4.5)
      .attr("fill", p.kind === "exact" ? fill : "none")
      .attr("stroke", fill)
      .attr("stroke-width", 1.8)
      .append("title")
      .text(
        `${p.for_date}: pred ${p.mean.toFixed(1)} ± ${(Z80 * p.sd).toFixed(1)}, actual ${p.actual!.toFixed(1)} ${series.unit}${p.rpe !== null ? ` · RPE ${p.rpe}` : ""}`,
      );
  }
}

/** Standalone renderer for planned vs actual load bars (`DataRequest::Plan`). */
export function drawPlanLoad(
  el: HTMLElement,
  days: PlanVsActualDay[],
  width: number,
  height: number,
): void {
  if (days.length === 0) {
    message(el, "No planned days in this range.");
    return;
  }
  const { svg, g, margin } = frame(el, { top: 18, right: 16, bottom: 28, left: 44 });
  const w = Math.max(120, width - margin.left - margin.right);
  const h = Math.max(100, height - margin.top - margin.bottom);
  svg.attr("viewBox", `0 0 ${width} ${height}`);

  const x = d3
    .scaleBand()
    .domain(days.map((d) => d.date))
    .range([0, w])
    .padding(0.2);
  const maxY = Math.max(20, ...days.flatMap((d) => [d.planned_load, d.actual_load]));
  const y = d3.scaleLinear().domain([0, maxY * 1.15]).nice().range([h, 0]);

  g.append("g")
    .attr("class", "axis")
    .attr("transform", `translate(0,${h})`)
    .call(d3.axisBottom(x).tickFormat((d) => String(d).slice(5)));
  g.append("g").attr("class", "axis").call(d3.axisLeft(y).ticks(4));

  const bw = x.bandwidth();
  for (const d of days) {
    const bx = x(d.date)!;
    const colour = d.sport ? SPORT_COLOURS[d.sport] ?? "#4e79a7" : "#999";
    if (d.planned_load > 0) {
      g.append("rect")
        .attr("class", "bar-planned")
        .attr("x", bx)
        .attr("y", y(d.planned_load))
        .attr("width", bw * 0.48)
        .attr("height", Math.max(0, h - y(d.planned_load)))
        .attr("fill", colour)
        .attr("fill-opacity", 0.35)
        .attr("stroke", colour)
        .append("title")
        .text(`${d.date} planned (${d.template_name ?? "Rest"}): ${d.planned_load.toFixed(0)}`);
    }
    if (d.actual_load > 0) {
      g.append("rect")
        .attr("class", "bar-actual")
        .attr("x", bx + bw * 0.5)
        .attr("y", y(d.actual_load))
        .attr("width", bw * 0.48)
        .attr("height", Math.max(0, h - y(d.actual_load)))
        .attr("fill", colour)
        .append("title")
        .text(`${d.date} actual: ${d.actual_load.toFixed(0)}`);
    }
  }
}

// ---- Registered built-in ChartType definitions -----------------------------

type CapacityChartConfig = { capacity: string; include_planned: boolean };

export const capacityForecast: ChartType<CapacityChartConfig> = {
  id: "capacity-forecast",
  name: "Capacity forecast",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      capacity: {
        type: "string",
        title: "Capacity",
        enum: ["bike_cp_curve", "run_cp_curve", "e1rm_back_squat", "e1rm_bench_press", "bike_durability_20m"],
      },
      include_planned: { type: "boolean", title: "Include planned horizon" },
    },
  },
  defaultConfig: { capacity: "bike_cp_curve", include_planned: true },
  requests(c, ctx: ChartContext): DataRequest[] {
    return [
      {
        kind: "capacity-forecast",
        capacity: c.capacity,
        from: ctx.range?.from ?? null,
        to: ctx.range?.to ?? null,
        include_planned: c.include_planned,
      },
    ];
  },
  mount(el, data, config) {
    return mountChart(el, data, config, ({ data, width, height }) => {
      const res = pick(data, "capacity-forecast");
      if (!res) return message(el, errors(data)[0] ?? "No capacity data.");
      drawCapacityForecast(el, res.series, width, height);
    });
  },
};

export const predictionActual: ChartType<CapacityChartConfig> = {
  id: "prediction-actual",
  name: "Prediction vs actual",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      capacity: {
        type: "string",
        title: "Capacity",
        enum: ["bike_cp_curve", "run_cp_curve", "e1rm_back_squat", "e1rm_bench_press", "bike_durability_20m"],
      },
      include_planned: { type: "boolean", title: "Include planned horizon" },
    },
  },
  defaultConfig: { capacity: "bike_cp_curve", include_planned: false },
  requests(c, ctx: ChartContext): DataRequest[] {
    return [
      {
        kind: "capacity-forecast",
        capacity: c.capacity,
        from: ctx.range?.from ?? null,
        to: ctx.range?.to ?? null,
        include_planned: false,
      },
    ];
  },
  mount(el, data, config) {
    return mountChart(el, data, config, ({ data, width, height }) => {
      const res = pick(data, "capacity-forecast");
      if (!res) return message(el, errors(data)[0] ?? "No calibration data.");
      drawPredictionActual(el, res.series, width, height);
    });
  },
};

export const planLoad: ChartType<Record<string, never>> = {
  id: "plan-load",
  name: "Planned vs actual load",
  scope: "overview",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests(_c, ctx: ChartContext): DataRequest[] {
    if (!ctx.range) return [];
    return [{ kind: "plan", from: ctx.range.from, to: ctx.range.to }];
  },
  mount(el, data, config) {
    return mountChart(el, data, config, ({ data, width, height }) => {
      const res = pick(data, "plan");
      if (!res) return message(el, errors(data)[0] ?? "No plan data.");
      drawPlanLoad(el, res.days, width, height);
    });
  },
};
