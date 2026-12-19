// Date-range charts: PMC, metric trend, scatter, weight trend and strength
// progression. All draw events and tagged day notes from the annotations
// request.

import * as d3 from "d3";
import type { Aggregation, BodyPoint, DataRequest, LoadModel, Sport, Stat, StrengthMeasure } from "../api/bindings";
import { SPORT_COLOURS, addDays, isoDate, metric, parseDate, weight } from "../lib/format";
import { nameOf, unitOf } from "../lib/metrics";
import type { ChartContext, ChartType, DataResult } from "./types";
import {
  attachTimeInteraction,
  drawAnnotations,
  esc,
  errors,
  frame,
  message,
  pick,
  plotClip,
  unitsForSports,
  zoomAfterUpdate,
} from "./util";

const SPORTS: Sport[] = ["bike", "run", "swim", "walk", "hike", "row", "ski", "strength", "other"];

function annotationsRequest(ctx: ChartContext, to: string | null = ctx.range?.to ?? null): DataRequest {
  return { kind: "annotations", from: ctx.range?.from ?? null, to };
}

/** Shared mount scaffolding: keeps data, config, size and optional x-zoom, re-renders. */
function chart<C>(
  el: HTMLElement,
  data: DataResult[],
  config: C,
  draw: (state: {
    data: DataResult[];
    config: C;
    width: number;
    height: number;
    zoom: [Date, Date] | null;
    setZoom: (z: [Date, Date] | null) => void;
  }) => void,
) {
  const state = {
    data,
    config,
    width: el.clientWidth || 500,
    height: el.clientHeight || 240,
    zoom: null as [Date, Date] | null,
    setZoom(z: [Date, Date] | null) {
      state.zoom = z;
      draw(state);
    },
  };
  draw(state);
  return {
    update(d: DataResult[], c: C) {
      state.zoom = zoomAfterUpdate(state.zoom, state.config, c);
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

function nearestByDate<T>(pts: T[], getTime: (p: T) => number, targetMs: number): T | null {
  if (pts.length === 0) return null;
  let lo = 0;
  let hi = pts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (getTime(pts[mid]) < targetMs) lo = mid + 1;
    else hi = mid;
  }
  if (lo > 0 && Math.abs(getTime(pts[lo - 1]) - targetMs) < Math.abs(getTime(pts[lo]) - targetMs)) {
    return pts[lo - 1];
  }
  return pts[lo];
}

function timeScale(ctx: ChartContext, dates: Date[], width: number): d3.ScaleTime<number, number> {
  const domain: [Date, Date] = ctx.range
    ? [parseDate(ctx.range.from), parseDate(ctx.range.to)]
    : (d3.extent(dates) as [Date, Date]);
  return d3.scaleTime().domain(domain).range([0, width]);
}

// ---- PMC -------------------------------------------------------------------

type PmcConfig = {
  lenses: string[];
  load_models: LoadModel[];
  project_planned: boolean;
  days_ahead: number;
  show_annotations: boolean;
  ctl_days: number;
  atl_days: number;
  lift_scale: number;
};

const LENS_COLOURS: Record<string, string> = { combined: "var(--ctl)", bike: "#4e79a7", run: "#e15759", lift: "#f28e2b" };

const LOAD_MODELS: LoadModel[] = ["coggan", "skiba", "trimp", "trimp_raw"];
export const LOAD_MODEL_LABELS: Record<LoadModel, string> = {
  coggan: "Coggan (TSS)",
  skiba: "Skiba (BikeScore/GOVSS)",
  trimp: "TRIMP (hrTSS)",
  trimp_raw: "TRIMP (raw)",
};
const MODEL_COLOURS: Record<LoadModel, string> = { coggan: "var(--ctl)", skiba: "#59a14f", trimp: "#b07aa1", trimp_raw: "#9c755f" };

/**
 * The last day a PMC asks for: the range's end, or with planned workouts
 * projected and the range reaching today, at least `days_ahead` days past
 * today. A range that ended before today is never stretched.
 */
export function pmcEnd(c: Pick<PmcConfig, "project_planned" | "days_ahead">, rangeTo: string, today = isoDate(new Date())): string {
  if (!c.project_planned || rangeTo < today) return rangeTo;
  const ahead = addDays(today, Math.max(0, c.days_ahead ?? 0));
  return ahead > rangeTo ? ahead : rangeTo;
}

/** Points up to the first projected one, and from the last actual one on. */
function splitProjected<T extends { projected?: boolean }>(pts: T[]): [T[], T[]] {
  const i = pts.findIndex((p) => p.projected);
  return i < 0 ? [pts, []] : [pts.slice(0, i), pts.slice(Math.max(0, i - 1))];
}

/** The load models a PMC config compares, Coggan's alone by default. */
function modelsOf(c: PmcConfig): LoadModel[] {
  return c.load_models?.length ? c.load_models : ["coggan"];
}

/** A PMC series' label and colour: by lens alone with one load model, else with the model too. */
function seriesStyle(lens: string, model: LoadModel, models: LoadModel[]): { label: string; colour: string } {
  if (models.length === 1 && model === "coggan") return { label: lens, colour: LENS_COLOURS[lens] ?? "var(--ctl)" };
  const label = `${lens} · ${LOAD_MODEL_LABELS[model]}`;
  return { label, colour: models.length > 1 ? MODEL_COLOURS[model] : (LENS_COLOURS[lens] ?? "var(--ctl)") };
}

export const pmc: ChartType<PmcConfig> = {
  id: "pmc",
  name: "Performance management (PMC)",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      lenses: { type: "array", title: "Lenses", items: { type: "string", enum: ["combined", "bike", "run", "lift"] } },
      load_models: {
        type: "array",
        title: "Load models",
        items: { type: "string", enum: LOAD_MODELS, enumTitles: LOAD_MODELS.map((m) => LOAD_MODEL_LABELS[m]) },
      },
      project_planned: { type: "boolean", title: "Project planned workouts" },
      days_ahead: { type: "number", title: "Days ahead to project" },
      show_annotations: { type: "boolean", title: "Show events and notes" },
      ctl_days: { type: "number", title: "Fitness τ (days)" },
      atl_days: { type: "number", title: "Fatigue τ (days)" },
      lift_scale: { type: "number", title: "Lifting load scale" },
    },
  },
  defaultConfig: {
    lenses: ["combined"],
    load_models: ["coggan"],
    project_planned: true,
    days_ahead: 42,
    show_annotations: true,
    ctl_days: 42,
    atl_days: 7,
    lift_scale: 1,
  },
  requests(c, ctx) {
    if (!ctx.range) return [];
    const to = pmcEnd(c, ctx.range.to);
    const reqs: DataRequest[] = c.lenses.flatMap((lens) =>
      modelsOf(c).map((load_model) => ({
        kind: "pmc" as const,
        lens,
        from: ctx.range!.from,
        to,
        constants: { ctl_days: c.ctl_days, atl_days: c.atl_days },
        lift_scale: c.lift_scale,
        load_model,
        include_planned: c.project_planned ?? false,
      })),
    );
    if (c.show_annotations) reqs.push(annotationsRequest(ctx, to));
    return reqs;
  },
  mount(el, data, config, ctx) {
    return chart(el, data, config, ({ data, config, width, height, zoom, setZoom }) => {
      const series = data.filter((d): d is Extract<DataResult, { kind: "pmc" }> => d.kind === "pmc");
      const hasLoad = series.some((s) => s.points.some((p) => p.load > 0 || p.ctl > 0 || p.atl > 0));
      if (series.length === 0 || series[0].points.length === 0 || !hasLoad) {
        return message(
          el,
          errors(data)[0] ??
            "No training load in this range. Add a dated threshold (CP/FTP, LTHR, or threshold pace) on the Athlete tab or click Fit CP.",
        );
      }
      const { svg, g, margin } = frame(el, { top: 20, right: 20, bottom: 24, left: 44 });
      const w = Math.max(80, width - margin.left - margin.right);
      const h = Math.max(60, height - margin.top - margin.bottom);
      svg.attr("width", width).attr("height", height);

      // When "All time" (sentinel 2000-01-01) is active, start the x-axis at the
      // first day with non-zero load instead of showing decades of empty flatline.
      const isAllTime = ctx.range?.from === "2000-01-01";
      const firstActive = isAllTime
        ? Math.min(
            ...series.map((s) => {
              const i = s.points.findIndex((p) => p.load > 0 || p.ctl > 0 || p.atl > 0);
              return i < 0 ? s.points.length : i;
            }),
          )
        : 0;
      const plotSeries =
        isAllTime && firstActive > 0 && firstActive < series[0].points.length
          ? series.map((s) => ({ ...s, points: s.points.slice(firstActive) }))
          : series;
      const models = modelsOf(config);
      const parsedSeries = plotSeries.map((s) => ({
        ...seriesStyle(s.lens, s.load_model ?? "coggan", models),
        points: s.points.map((p) => ({ ...p, d: parseDate(p.date), ms: parseDate(p.date).getTime() })),
      }));
      const dates = parsedSeries[0].points.map((p) => p.d);
      const projecting = parsedSeries.some((s) => s.points.some((p) => p.projected));
      const baseX =
        isAllTime || projecting
          ? d3
              .scaleTime()
              .domain([isAllTime || !ctx.range ? dates[0] : parseDate(ctx.range.from), dates[dates.length - 1]])
              .range([0, w])
          : timeScale(ctx, dates, w);
      const x = zoom ? d3.scaleTime().domain(zoom).range([0, w]) : baseX;
      const [xMinMs, xMaxMs] = x.domain().map((d) => d.getTime());

      // Refit Y axis to the min/max of points currently visible in the x-domain!
      const visibleSeries = parsedSeries.map((s) => {
        const vis = s.points.filter((p) => p.ms >= xMinMs && p.ms <= xMaxMs);
        return { label: s.label, colour: s.colour, points: vis.length > 0 ? vis : s.points };
      });
      const allVis = visibleSeries.flatMap((s) => s.points);
      const yMinRaw = d3.min(allVis, (p) => Math.min(p.tsb, p.ctl, p.atl, 0)) ?? 0;
      const yMaxRaw = d3.max(allVis, (p) => Math.max(p.ctl, p.atl, p.tsb, p.load)) ?? 10;
      const yPad = Math.max(4, (yMaxRaw - yMinRaw) * 0.08);
      const y = d3.scaleLinear().domain([yMinRaw < 0 ? yMinRaw - yPad * 0.5 : 0, Math.max(10, yMaxRaw + yPad)]).nice().range([h, 0]);

      g.append("g").attr("class", "grid").call(d3.axisLeft(y).tickSize(-w).tickFormat(() => ""));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, w / 90)));
      g.append("g").call(d3.axisLeft(y).ticks(5));

      const clipId = plotClip(svg, w, h);
      const body = g.append("g").attr("clip-path", `url(#${clipId})`);

      // Daily load as bars for the first lens.
      const visCount = Math.max(1, visibleSeries[0].points.length);
      const bw = Math.max(1, Math.min(12, w / visCount - 1));
      body
        .selectAll("rect.load")
        .data(visibleSeries[0].points.filter((p) => p.load > 0))
        .join("rect")
        .attr("class", "load")
        .attr("x", (p) => x(p.d) - bw / 2)
        .attr("width", bw)
        .attr("y", (p) => y(p.load))
        .attr("height", (p) => Math.max(0, y(0) - y(p.load)))
        .attr("fill", (p) => (p.projected ? "var(--accent)" : "var(--grid)"))
        .attr("opacity", (p) => (p.projected ? 0.35 : 1));

      if (projecting) {
        const firstProjected = parsedSeries[0].points.find((p) => p.projected);
        if (firstProjected) {
          body
            .append("line")
            .attr("class", "today")
            .attr("x1", x(firstProjected.d))
            .attr("x2", x(firstProjected.d))
            .attr("y1", 0)
            .attr("y2", h)
            .attr("stroke", "var(--muted)")
            .attr("stroke-dasharray", "2 3");
        }
      }

      const line = (key: "ctl" | "atl" | "tsb") =>
        d3.line<(typeof allVis)[0]>().x((p) => x(p.d)).y((p) => y(p[key]));
      parsedSeries.forEach((s) => {
        const colour = s.colour;
        splitProjected(s.points).forEach((pts, part) => {
          if (pts.length === 0) return;
          const planned = part === 1;
          const opacity = planned ? 0.6 : 1;
          body.append("path").datum(pts).attr("class", planned ? "projected" : "actual").attr("fill", "none").attr("stroke", colour).attr("stroke-width", 2).attr("stroke-opacity", opacity).attr("stroke-dasharray", planned ? "6 3" : null).attr("d", line("ctl"));
          body.append("path").datum(pts).attr("fill", "none").attr("stroke", "var(--atl)").attr("stroke-opacity", 0.7 * opacity).attr("stroke-dasharray", planned ? "6 3" : null).attr("d", line("atl"));
          body.append("path").datum(pts).attr("fill", "none").attr("stroke", "var(--tsb)").attr("stroke-opacity", opacity).attr("stroke-dasharray", planned ? "1 3" : "3 2").attr("d", line("tsb"));
        });
      });

      const last = visibleSeries.map((s) => ({ lens: s.label, p: s.points[s.points.length - 1] }));
      g.append("text")
        .attr("x", 4)
        .attr("y", -5)
        .attr("font-size", 11)
        .text(
          last
            .map(
              ({ lens, p }) =>
                `${lens}: fitness ${Math.round(p.ctl)} · fatigue ${Math.round(p.atl)} · form ${Math.round(p.tsb)}`,
            )
            .join("   "),
        );

      if (config.show_annotations) drawAnnotations(body, x, h, pick(data, "annotations"));

      attachTimeInteraction({
        el,
        g,
        margin,
        w,
        h,
        x,
        zoomed: zoom !== null,
        onZoom: setZoom,
        tooltip(date) {
          const targetMs = date.getTime();
          const primary = nearestByDate(visibleSeries[0].points, (p) => p.ms, targetMs);
          if (!primary) return null;
          const xPx = x(primary.d);
          const markers: { cy: number; colour: string }[] = [];
          const rowsHtml = visibleSeries
            .map((s) => {
              const pt = nearestByDate(s.points, (p) => p.ms, primary.ms);
              if (!pt) return "";
              const col = s.colour;
              markers.push(
                { cy: y(pt.ctl), colour: col },
                { cy: y(pt.atl), colour: "var(--atl)" },
                { cy: y(pt.tsb), colour: "var(--tsb)" },
              );
              const prefix = visibleSeries.length > 1 ? `<b>${esc(s.label)}</b> ` : "";
              const formSign = pt.tsb > 0 ? "+" : "";
              return (
                `<div>${prefix}` +
                `<span style="color:${col}">Fitness (CTL):</span> <b>${pt.ctl.toFixed(1)}</b><br/>` +
                `<span style="color:var(--atl)">Fatigue (ATL):</span> <b>${pt.atl.toFixed(1)}</b><br/>` +
                `<span style="color:var(--tsb)">Form / Freshness (TSB):</span> <b>${formSign}${pt.tsb.toFixed(1)}</b><br/>` +
                `<span style="color:var(--muted)">Daily load:</span> <b>${Math.round(pt.load)}</b>` +
                `</div>`
              );
            })
            .join("");
          return {
            xPx,
            markers,
            html: `<div style="font-weight:600;margin-bottom:3px">${esc(primary.date)}${primary.projected ? " (planned)" : ""}</div>${rowsHtml}`,
          };
        },
      });
    });
  },
};

// ---- Metric trend ------------------------------------------------------------

type TrendConfig = {
  metric: string;
  aggregation: Aggregation;
  stat: Stat;
  sports: Sport[];
  rolling: number;
  style: "bar" | "line" | "points";
};

/** Trailing mean over `days` days of dated values. */
export function rollingMean(points: { date: Date; value: number }[], days: number): { date: Date; value: number }[] {
  if (days <= 0) return [];
  return points.map((p, i) => {
    const start = p.date.getTime() - (days - 1) * 86400_000;
    let sum = 0;
    let n = 0;
    for (let j = i; j >= 0 && points[j].date.getTime() >= start; j--) {
      sum += points[j].value;
      n++;
    }
    return { date: p.date, value: sum / n };
  });
}

export const metricTrend: ChartType<TrendConfig> = {
  id: "metric-trend",
  name: "Metric trend",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      metric: { type: "string", title: "Metric", format: "metric" },
      aggregation: { type: "string", title: "Group by", enum: ["none", "day", "week", "month"], enumTitles: ["Activity", "Day", "Week", "Month"] },
      stat: { type: "string", title: "Statistic", enum: ["sum", "mean", "max", "min"] },
      sports: { type: "array", title: "Sports", items: { type: "string", enum: SPORTS } },
      rolling: { type: "integer", title: "Rolling average (days)" },
      style: { type: "string", title: "Style", enum: ["bar", "line", "points"] },
    },
  },
  defaultConfig: { metric: "load", aggregation: "week", stat: "sum", sports: [], rolling: 0, style: "bar" },
  requests: (c, ctx) => [
    {
      kind: "metric-series",
      metric: c.metric,
      aggregation: c.aggregation,
      stat: c.stat,
      sports: c.sports,
      from: ctx.range?.from ?? null,
      to: ctx.range?.to ?? null,
    },
    annotationsRequest(ctx),
  ],
  mount(el, data, config, ctx) {
    return chart(el, data, config, ({ data, config, width, height, zoom, setZoom }) => {
      const s = pick(data, "metric-series");
      if (!s || s.points.length === 0) return message(el, errors(data)[0] ?? `No ${nameOf(config.metric)} values in this range.`);
      const { svg, g, margin } = frame(el, { top: 20, right: 20, bottom: 24, left: 48 });
      const w = Math.max(80, width - margin.left - margin.right);
      const h = Math.max(60, height - margin.top - margin.bottom);
      svg.attr("width", width).attr("height", height);
      const pts = s.points.map((p) => ({ ...p, d: parseDate(p.date), ms: parseDate(p.date).getTime() }));
      const baseX = timeScale(ctx, pts.map((p) => p.d), w);
      const x = zoom ? d3.scaleTime().domain(zoom).range([0, w]) : baseX;
      const [xMinMs, xMaxMs] = x.domain().map((d) => d.getTime());
      const visPts = pts.filter((p) => p.ms >= xMinMs && p.ms <= xMaxMs);
      const refPts = visPts.length > 0 ? visPts : pts;
      const [lo, hi] = d3.extent(refPts, (p) => p.value) as [number, number];
      const y = d3.scaleLinear().domain(config.style === "bar" ? [Math.min(0, lo), Math.max(lo + 1, hi)] : [lo - (hi - lo) * 0.08, hi + (hi - lo) * 0.08 || hi + 1]).nice().range([h, 0]);
      const unit = unitOf(config.metric);
      const units = unitsForSports(ctx, config.sports);
      g.append("g").attr("class", "grid").call(d3.axisLeft(y).tickSize(-w).tickFormat(() => ""));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, w / 90)));
      g.append("g").call(d3.axisLeft(y).ticks(5).tickFormat((v) => metric(Number(v), unit, units)));
      const clipId = plotClip(svg, w, h);
      const body = g.append("g").attr("clip-path", `url(#${clipId})`);
      const colour = (p: (typeof pts)[0]) => (p.sport ? SPORT_COLOURS[p.sport] : "var(--accent)");
      if (config.style === "bar") {
        const period = config.aggregation === "month" ? 28 : config.aggregation === "week" ? 7 : 1;
        const bw = Math.max(2, (x(new Date(2020, 0, 1 + period)) - x(new Date(2020, 0, 1))) * 0.8);
        body
          .selectAll("rect")
          .data(pts)
          .join("rect")
          .attr("x", (p) => x(p.d))
          .attr("width", bw)
          .attr("y", (p) => y(Math.max(0, p.value)))
          .attr("height", (p) => Math.abs(y(p.value) - y(0)))
          .attr("fill", colour)
          .append("title")
          .text((p) => `${p.date}: ${metric(p.value, unit, units)}${p.count > 1 ? ` (${p.count})` : ""}`);
      } else {
        if (config.style === "line") {
          body.append("path").datum(pts).attr("fill", "none").attr("stroke", "var(--accent)").attr("d", d3.line<(typeof pts)[0]>().x((p) => x(p.d)).y((p) => y(p.value)));
        }
        body
          .selectAll("circle")
          .data(pts)
          .join("circle")
          .attr("cx", (p) => x(p.d))
          .attr("cy", (p) => y(p.value))
          .attr("r", 3)
          .attr("fill", colour)
          .style("cursor", (p) => (p.activity_id ? "pointer" : "default"))
          .on("click", (_e, p) => p.activity_id && ctx.openActivity(p.activity_id))
          .append("title")
          .text((p) => `${p.date}: ${metric(p.value, unit, units)}`);
      }
      const roll = rollingMean(pts.map((p) => ({ date: p.d, value: p.value })), config.rolling);
      if (roll.length) {
        body.append("path").datum(roll).attr("fill", "none").attr("stroke", "var(--fg)").attr("stroke-width", 1.5).attr("d", d3.line<(typeof roll)[0]>().x((p) => x(p.date)).y((p) => y(p.value)));
      }
      g.append("text").attr("x", 4).attr("y", -5).attr("font-size", 11).text(`${nameOf(config.metric)} (${config.stat}${config.aggregation === "none" ? "" : ` per ${config.aggregation}`})`);
      drawAnnotations(body, x, h, pick(data, "annotations"));
      attachTimeInteraction({
        el,
        g,
        margin,
        w,
        h,
        x,
        zoomed: zoom !== null,
        onZoom: setZoom,
        tooltip(date) {
          const pt = nearestByDate(refPts, (p) => p.ms, date.getTime());
          if (!pt) return null;
          return {
            xPx: x(pt.d),
            markers: [{ cy: y(pt.value), colour: colour(pt) }],
            html: `<div style="font-weight:600">${esc(pt.date)}</div><div>${esc(nameOf(config.metric))}: <b>${esc(metric(pt.value, unit, units))}</b>${pt.count > 1 ? ` (${pt.count})` : ""}</div>`,
          };
        },
      });
    });
  },
};

// ---- Scatter -------------------------------------------------------------------

type ScatterConfig = { x_metric: string; y_metric: string; colour_by: "sport" | "date"; sports: Sport[] };

export const scatter: ChartType<ScatterConfig> = {
  id: "scatter",
  name: "Scatter",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      x_metric: { type: "string", title: "X", format: "metric" },
      y_metric: { type: "string", title: "Y", format: "metric" },
      colour_by: { type: "string", title: "Colour by", enum: ["sport", "date"] },
      sports: { type: "array", title: "Sports", items: { type: "string", enum: SPORTS } },
    },
  },
  defaultConfig: { x_metric: "np", y_metric: "avg_hr", colour_by: "date", sports: [] },
  requests: (c, ctx) => [
    {
      kind: "activities",
      filter: { from: ctx.range?.from ?? null, to: ctx.range?.to ?? null, sports: c.sports },
      metrics: [c.x_metric, c.y_metric],
    },
  ],
  mount(el, data, config, ctx) {
    return chart(el, data, config, ({ data, config, width, height }) => {
      const rows = (pick(data, "activities")?.rows ?? []).filter((r) => r.metrics[config.x_metric] !== undefined && r.metrics[config.y_metric] !== undefined);
      if (rows.length === 0) return message(el, errors(data)[0] ?? "No activities with both metrics in this range.");
      const { svg, g, margin } = frame(el, { top: 10, right: 20, bottom: 32, left: 54 });
      const w = width - margin.left - margin.right;
      const h = height - margin.top - margin.bottom;
      svg.attr("width", width).attr("height", height);
      const xv = (r: (typeof rows)[0]) => r.metrics[config.x_metric];
      const yv = (r: (typeof rows)[0]) => r.metrics[config.y_metric];
      const x = d3.scaleLinear().domain(d3.extent(rows, xv) as [number, number]).nice().range([0, w]);
      const y = d3.scaleLinear().domain(d3.extent(rows, yv) as [number, number]).nice().range([h, 0]);
      const [ux, uy] = [unitOf(config.x_metric), unitOf(config.y_metric)];
      const rowUnits = (r: (typeof rows)[0]) => ctx.unitsFor(r.activity.sport, r.activity.sub_sport);
      const units = unitsForSports(ctx, config.sports);
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(5).tickFormat((v) => metric(Number(v), ux, units)));
      g.append("g").call(d3.axisLeft(y).ticks(5).tickFormat((v) => metric(Number(v), uy, units)));
      g.append("text").attr("x", w).attr("y", h + 28).attr("text-anchor", "end").text(nameOf(config.x_metric));
      g.append("text").attr("x", 4).attr("y", 8).text(nameOf(config.y_metric));
      const times = rows.map((r) => new Date(r.activity.start_utc).getTime());
      const byDate = d3.scaleSequential(d3.interpolateViridis).domain(d3.extent(times) as [number, number]);
      g.selectAll("circle")
        .data(rows)
        .join("circle")
        .attr("cx", (r) => x(xv(r)))
        .attr("cy", (r) => y(yv(r)))
        .attr("r", 4)
        .attr("fill", (r) => (config.colour_by === "sport" ? SPORT_COLOURS[r.activity.sport] : byDate(new Date(r.activity.start_utc).getTime())))
        .style("cursor", "pointer")
        .on("click", (_e, r) => ctx.openActivity(r.activity.id))
        .append("title")
        .text((r) => `${r.activity.name}: ${metric(xv(r), ux, rowUnits(r))}, ${metric(yv(r), uy, rowUnits(r))}`);
    });
  },
};

// ---- Weight trend ------------------------------------------------------------

/** The line through the dots: their rolling average, or (for weight) the
 * food tracker's trend weight. */
type WeightLine = "average" | "trend";
type WeightConfig = { kind: string; smoothing_days: number; line?: WeightLine };

const TREND_KIND = "trend_weight";
const showsTrend = (c: WeightConfig) => c.kind === "weight" && c.line === "trend";

/** One day of the chart: the measured value and the line's value. */
type WeightRow = { date: string; d: Date; ms: number; value: number | null; line: number | null };

/** Days with a measurement or a line value, oldest first. */
function weightRows(points: BodyPoint[], config: WeightConfig): WeightRow[] {
  const trend = showsTrend(config);
  const byDate = new Map<string, WeightRow>();
  const row = (date: string) => {
    let r = byDate.get(date);
    if (!r) {
      const d = parseDate(date);
      r = { date, d, ms: d.getTime(), value: null, line: null };
      byDate.set(date, r);
    }
    return r;
  };
  for (const p of points) {
    if (trend && p.kind === TREND_KIND) row(p.date).line = p.value;
    else if (p.kind === config.kind) {
      const r = row(p.date);
      r.value = p.value;
      if (!trend) r.line = p.smoothed;
    }
  }
  return [...byDate.values()].sort((a, b) => a.ms - b.ms);
}

export const weightTrend: ChartType<WeightConfig> = {
  id: "weight-trend",
  name: "Body metric trend",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      kind: { type: "string", title: "Kind", enum: ["weight", "body_fat", "resting_hr", "hrv", "sleep_h"] },
      line: {
        type: "string",
        title: "Line",
        enum: ["average", "trend"],
        enumTitles: ["Rolling average", "Trend weight (food tracker)"],
        default: "average",
        visible: (c) => c.kind === "weight",
      },
      smoothing_days: { type: "integer", title: "Average over (days)", visible: (c) => !showsTrend(c as WeightConfig) },
    },
  },
  defaultConfig: { kind: "weight", smoothing_days: 7, line: "average" },
  requests: (c, ctx) => [
    {
      kind: "body-metrics",
      kinds: showsTrend(c) ? [c.kind, TREND_KIND] : [c.kind],
      from: ctx.range?.from ?? null,
      to: ctx.range?.to ?? null,
      // The trend is smooth already.
      smoothing_days: showsTrend(c) ? 0 : c.smoothing_days,
    },
    annotationsRequest(ctx),
  ],
  mount(el, data, config, ctx) {
    return chart(el, data, config, ({ data, config, width, height, zoom, setZoom }) => {
      const trend = showsTrend(config);
      const rows = weightRows(pick(data, "body-metrics")?.points ?? [], config);
      if (rows.length === 0) return message(el, errors(data)[0] ?? `No ${config.kind.replace("_", " ")} entries in this range.`);
      const label = config.kind.replace("_", " ");
      const lineLabel = trend ? "trend" : `${config.smoothing_days}-day avg`;
      const { svg, g, margin } = frame(el);
      const w = Math.max(80, width - margin.left - margin.right);
      const h = Math.max(60, height - margin.top - margin.bottom);
      svg.attr("width", width).attr("height", height);
      const baseX = timeScale(ctx, rows.map((r) => r.d), w);
      const x = zoom ? d3.scaleTime().domain(zoom).range([0, w]) : baseX;
      const [xMinMs, xMaxMs] = x.domain().map((d) => d.getTime());
      const visRows = rows.filter((r) => r.ms >= xMinMs && r.ms <= xMaxMs);
      const refRows = visRows.length > 0 ? visRows : rows;
      const values = refRows.flatMap((r) => [r.value, r.line]).filter((v): v is number => v !== null);
      const [lo, hi] = d3.extent(values) as [number, number];
      const pad = (hi - lo) * 0.1 || 1;
      const y = d3.scaleLinear().domain([lo - pad, hi + pad]).nice().range([h, 0]);
      const fmt = (v: number) => (config.kind === "weight" ? weight(v, ctx.unitsFor()) : d3.format(",.1f")(v));
      g.append("g").attr("class", "grid").call(d3.axisLeft(y).tickSize(-w).tickFormat(() => ""));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, w / 90)));
      g.append("g").call(d3.axisLeft(y).ticks(5).tickFormat((v) => fmt(Number(v))));
      const clipId = plotClip(svg, w, h);
      const body = g.append("g").attr("clip-path", `url(#${clipId})`);
      body
        .selectAll("circle")
        .data(rows.filter((r) => r.value !== null))
        .join("circle")
        .attr("cx", (r) => x(r.d))
        .attr("cy", (r) => y(r.value!))
        .attr("r", 2.5)
        .attr("fill", "var(--muted)");
      const lineRows = rows.filter((r) => r.line !== null);
      if (lineRows.length) {
        body.append("path").datum(lineRows).attr("fill", "none").attr("stroke", "var(--accent)").attr("stroke-width", 2).attr("d", d3.line<WeightRow>().x((r) => x(r.d)).y((r) => y(r.line!)));
      } else if (trend) {
        g.append("text").attr("class", "muted").attr("x", 8).attr("y", 14).attr("font-size", 11).attr("fill", "var(--muted)").text("No trend weight: turn it on in Settings → Import → Food tracker.");
      }
      drawAnnotations(body, x, h, pick(data, "annotations"));
      attachTimeInteraction({
        el,
        g,
        margin,
        w,
        h,
        x,
        zoomed: zoom !== null,
        onZoom: setZoom,
        tooltip(date) {
          // Snap to the nearest day with a measurement, where the dot and
          // the line both have a value (the trend holds between weigh-ins).
          const measured = refRows.filter((r) => r.value !== null);
          const r = nearestByDate(measured.length > 0 ? measured : refRows, (r) => r.ms, date.getTime());
          if (!r) return null;
          const markers = [
            ...(r.value !== null ? [{ cy: y(r.value), colour: "var(--fg)" }] : []),
            ...(r.line !== null ? [{ cy: y(r.line), colour: "var(--accent)" }] : []),
          ];
          const value = (name: string, v: number | null, colour: string) =>
            v === null ? "" : `<div><span style="color:${colour}">●</span> ${esc(name)}: <b>${esc(fmt(v))}</b></div>`;
          return {
            xPx: x(r.d),
            markers,
            html: `<div style="font-weight:600">${esc(r.date)}</div>${value(label, r.value, "var(--fg)")}${value(lineLabel, r.line, "var(--accent)")}`,
          };
        },
      });
    });
  },
};

// ---- Strength progression ------------------------------------------------------

type StrengthConfig = { exercise: string; measure: StrengthMeasure };

export const strengthProgress: ChartType<StrengthConfig> = {
  id: "strength-progress",
  name: "Strength progression",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      exercise: { type: "string", title: "Exercise", format: "exercise" },
      measure: {
        type: "string",
        title: "Measure",
        enum: ["e1rm", "e1rm_ratio", "top_load", "volume"],
        enumTitles: ["Estimated 1RM", "e1RM ÷ body weight", "Top set load", "Volume"],
      },
    },
  },
  defaultConfig: { exercise: "back-squat", measure: "e1rm" },
  requests: (c, ctx) => [
    { kind: "strength-progress", exercise: c.exercise, measure: c.measure, from: ctx.range?.from ?? null, to: ctx.range?.to ?? null },
    annotationsRequest(ctx),
  ],
  mount(el, data, config, ctx) {
    return chart(el, data, config, ({ data, config, width, height }) => {
      const pts = (pick(data, "strength-progress")?.points ?? []).map((p) => ({ ...p, d: parseDate(p.date) }));
      if (pts.length === 0) return message(el, errors(data)[0] ?? `No ${config.exercise} sessions in this range.`);
      const { svg, g, margin } = frame(el);
      const w = width - margin.left - margin.right;
      const h = height - margin.top - margin.bottom;
      svg.attr("width", width).attr("height", height);
      const x = timeScale(ctx, pts.map((p) => p.d), w);
      const y = d3.scaleLinear().domain([0, (d3.max(pts, (p) => p.value) ?? 1) * 1.1]).nice().range([h, 0]);
      const fmt = (v: number) => (config.measure === "e1rm_ratio" ? `${v.toFixed(2)}×` : weight(v, ctx.unitsFor("strength"), 0));
      g.append("g").attr("class", "grid").call(d3.axisLeft(y).tickSize(-w).tickFormat(() => ""));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, w / 90)));
      g.append("g").call(d3.axisLeft(y).ticks(5).tickFormat((v) => fmt(Number(v))));
      g.append("path").datum(pts).attr("fill", "none").attr("stroke", SPORT_COLOURS.strength).attr("stroke-width", 2).attr("d", d3.line<(typeof pts)[0]>().x((p) => x(p.d)).y((p) => y(p.value)));
      g.selectAll("circle")
        .data(pts)
        .join("circle")
        .attr("cx", (p) => x(p.d))
        .attr("cy", (p) => y(p.value))
        .attr("r", 3.5)
        .attr("fill", SPORT_COLOURS.strength)
        .style("cursor", "pointer")
        .on("click", (_e, p) => ctx.openActivity(p.activity_id))
        .append("title")
        .text((p) => `${p.date}: ${fmt(p.value)}`);
      drawAnnotations(g, x, h, pick(data, "annotations"));
    });
  },
};
