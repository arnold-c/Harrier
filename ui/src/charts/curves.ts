// Mean-max curves (with the CP model) and distributions (time in zones or
// a histogram of a channel).

import * as d3 from "d3";
import type { StreamChannel as Channel, DataRequest, PowerUnits, Sport } from "../api/bindings";
import { duration } from "../lib/format";
import { sportPaceUnit } from "../lib/pace";
import type { ChartContext, ChartType, DataResult } from "./types";
import { CHANNEL_COLOURS, ZONE_COLOURS, channelDisplay, errors, frame, message, pick, unitsForSports, zoneBands, zoneKindOf, zoneRange } from "./util";

const SPORTS: Sport[] = ["bike", "run", "swim", "walk", "hike", "row", "ski", "strength", "other"];

type CurveConfig = {
  channel: Channel;
  scope: "activity" | "range" | "season";
  units: PowerUnits;
  show_cp: boolean;
  sports: Sport[];
};

function curveScope(c: CurveConfig, ctx: ChartContext) {
  if (c.scope === "activity" && ctx.activity) return { type: "activity" as const, activity: ctx.activity.id };
  if (c.scope === "season" && ctx.season !== null) return { type: "season" as const, season: ctx.season };
  return { type: "range" as const, from: ctx.range?.from ?? null, to: ctx.range?.to ?? null };
}

export const meanMax: ChartType<CurveConfig> = {
  id: "mean-max",
  name: "Mean-max curve",
  scope: "both",
  configSchema: {
    type: "object",
    properties: {
      channel: { type: "string", title: "Channel", enum: ["power", "hr", "speed"] },
      scope: { type: "string", title: "Scope", enum: ["activity", "range", "season"], enumTitles: ["This activity", "Date range", "Season"] },
      units: { type: "string", title: "Units", enum: ["watts", "watts_per_kg"], enumTitles: ["W", "W/kg"] },
      show_cp: { type: "boolean", title: "Show CP model" },
      sports: { type: "array", title: "Sports", items: { type: "string", enum: SPORTS } },
    },
  },
  defaultConfig: { channel: "power", scope: "range", units: "watts", show_cp: true, sports: ["bike"] },
  requests(c, ctx) {
    if (c.scope === "activity" && !ctx.activity) return [];
    const reqs: DataRequest[] = [
      { kind: "mean-max", channel: c.channel, scope: curveScope(c, ctx), sports: c.scope === "activity" ? [] : c.sports, units: c.units },
    ];
    // A season-best curve to compare an activity against.
    if (c.scope === "activity" && ctx.activity) {
      const to = ctx.activity.date;
      const from = new Date(new Date(`${to}T00:00:00`).getTime() - 90 * 86400_000).toISOString().slice(0, 10);
      reqs.push({ kind: "mean-max", channel: c.channel, scope: { type: "range", from, to }, sports: [ctx.activity.sport], units: c.units });
    }
    if (c.show_cp && c.channel === "power" && c.units === "watts") {
      if (c.scope === "activity" && ctx.activity) {
        reqs.push({
          kind: "cp-fit",
          sport: ctx.activity.sport,
          from: ctx.activity.date,
          as_of: ctx.activity.date,
        });
      } else {
        reqs.push({
          kind: "cp-fit",
          sport: c.sports[0] ?? "bike",
          from: ctx.range?.from ?? null,
          as_of: ctx.range?.to ?? null,
        });
      }
    }
    return reqs;
  },
  mount(el, data, config, ctx) {
    let cfg = config;
    let current = data;
    let width = el.clientWidth || 400;
    let height = el.clientHeight || 240;
    function render() {
      const curves = current.filter((d): d is Extract<DataResult, { kind: "mean-max" }> => d.kind === "mean-max");
      const main = curves[0];
      if (!main || main.curve.values.every((v) => v === null)) return message(el, errors(current)[0] ?? "No curve data in this range.");
      const { svg, g, margin } = frame(el);
      const w = width - margin.left - margin.right;
      const h = height - margin.top - margin.bottom;
      svg.attr("width", width).attr("height", height);
      const pts = (cv: (typeof main)["curve"]) =>
        cv.durations.map((d, i) => [d, cv.values[i]] as const).filter((p): p is readonly [number, number] => p[1] !== null);
      const all = curves.flatMap((c) => pts(c.curve));
      const x = d3.scaleLog().domain([1, d3.max(all, (p) => p[0]) ?? 3600]).range([0, w]);
      const y = d3.scaleLinear().domain([0, (d3.max(all, (p) => p[1]) ?? 1) * 1.05]).nice().range([h, 0]);
      const ticks = [1, 5, 15, 60, 300, 1200, 3600, 7200, 14400].filter((t) => t <= x.domain()[1]);
      g.append("g").attr("class", "grid").call(d3.axisLeft(y).tickSize(-w).tickFormat(() => ""));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).tickValues(ticks).tickFormat((t) => duration(Number(t))));
      const units = cfg.scope === "activity" ? ctx.units : unitsForSports(ctx, cfg.sports);
      const disp = channelDisplay(cfg.channel, units, cfg.units === "watts_per_kg");
      g.append("g").call(d3.axisLeft(y).ticks(5).tickFormat((v) => d3.format("~r")(Number(disp.scale(Number(v)).toPrecision(3)))));
      const line = d3.line<readonly [number, number]>().x((p) => x(p[0])).y((p) => y(p[1]));
      curves.forEach((cv, i) => {
        g.append("path")
          .datum(pts(cv.curve))
          .attr("fill", "none")
          .attr("stroke", i === 0 ? (CHANNEL_COLOURS[cfg.channel] ?? "steelblue") : "var(--muted)")
          .attr("stroke-width", i === 0 ? 2 : 1)
          .attr("stroke-dasharray", i === 0 ? null : "2 2")
          .attr("d", line);
      });
      const fit = pick(current, "cp-fit")?.fit;
      if (fit) {
        const model = fit.curve.filter(([t]) => t >= x.domain()[0] && t <= x.domain()[1]);
        g.append("path").datum(model).attr("fill", "none").attr("stroke", "var(--tsb)").attr("stroke-dasharray", "6 3").attr("d", d3.line<[number, number]>().x((p) => x(p[0])).y((p) => y(p[1])));
        g.append("text").attr("x", w - 4).attr("y", 12).attr("text-anchor", "end").text(`CP ${Math.round(fit.cp)} W · W′ ${(fit.w_prime / 1000).toFixed(1)} kJ`);
      }
      // Hover readout; clicking a point opens the activity that set it.
      const dot = g.append("circle").attr("r", 3).attr("fill", "var(--fg)").style("display", "none");
      const label = g.append("text").attr("y", -2).style("display", "none");
      g.append("rect")
        .attr("width", w)
        .attr("height", h)
        .attr("fill", "transparent")
        .on("pointermove", (e: PointerEvent) => {
          const t = x.invert(d3.pointer(e)[0]);
          const p = pts(main.curve);
          const best = p.reduce((a, b) => (Math.abs(Math.log(b[0] / t)) < Math.abs(Math.log(a[0] / t)) ? b : a), p[0]);
          dot.style("display", null).attr("cx", x(best[0])).attr("cy", y(best[1]));
          label.style("display", null).attr("x", Math.min(x(best[0]) + 6, w - 120)).text(`${duration(best[0])}: ${d3.format(",.2~f")(disp.scale(best[1]))} ${disp.unit}`);
        })
        .on("pointerleave", () => {
          dot.style("display", "none");
          label.style("display", "none");
        })
        .on("click", (e: PointerEvent) => {
          const t = x.invert(d3.pointer(e)[0]);
          const i = d3.minIndex(main.curve.durations, (d) => Math.abs(Math.log(d / t)));
          const id = main.curve.activity_ids[i];
          if (id !== null && cfg.scope !== "activity") ctx.openActivity(id);
        });
    }
    render();
    return {
      update(d, c) {
        current = d;
        cfg = c;
        render();
      },
      resize(w, h) {
        width = w;
        height = h;
        render();
      },
      destroy: () => void (el.innerHTML = ""),
    };
  },
};

/** `zones`: time in the zones each activity's sport prefers (`tiz_N`). */
type DistConfig = { channel: Channel | "zones"; mode: "zones" | "histogram"; bin_width: number; scope: "activity" | "range" };

/** One series per zone of the time-in-zone metrics with this prefix. */
function zoneSeries(prefix: string, aggregation: "none" | "month", from: string | null, to: string | null): DataRequest[] {
  return Array.from({ length: 7 }, (_, i) => ({ kind: "metric-series", metric: `${prefix}${i + 1}`, aggregation, stat: "sum", from, to }));
}

export const distribution: ChartType<DistConfig> = {
  id: "distribution",
  name: "Distribution",
  scope: "both",
  configSchema: {
    type: "object",
    properties: {
      channel: {
        type: "string",
        title: "Channel",
        enum: ["zones", "hr", "power", "speed", "cadence"],
        enumTitles: ["Preferred zones", "Heart rate", "Power", "Speed", "Cadence"],
      },
      mode: { type: "string", title: "Show", enum: ["zones", "histogram"], enumTitles: ["Time in zones", "Histogram"] },
      bin_width: { type: "number", title: "Bin width" },
      scope: { type: "string", title: "Scope", enum: ["activity", "range"], enumTitles: ["This activity", "Date range"] },
    },
  },
  defaultConfig: { channel: "hr", mode: "zones", bin_width: 10, scope: "activity" },
  requests(c, ctx) {
    if (c.channel === "zones") {
      // The kind of zones differs by activity, so only the metrics know it.
      if (c.scope === "range") return zoneSeries("tiz_", "month", ctx.range?.from ?? null, ctx.range?.to ?? null);
      return ctx.activity ? zoneSeries("tiz_", "none", ctx.activity.date, ctx.activity.date) : [];
    }
    const kind = zoneKindOf(c.channel);
    if (c.scope === "activity") {
      if (!ctx.activity) return [];
      const reqs: DataRequest[] = [{ kind: "streams", activity: ctx.activity.id, channels: [c.channel], max_points: 1_000_000 }];
      if (c.mode === "zones" && kind) reqs.push({ kind: "zones", sport: ctx.activity.sport, zone_kind: kind, from: ctx.activity.date, to: ctx.activity.date });
      return reqs;
    }
    return kind ? zoneSeries(`tiz_${kind}_`, "month", ctx.range?.from ?? null, ctx.range?.to ?? null) : [];
  },
  mount(el, data, config, ctx) {
    let cfg = config;
    let current = data;
    let width = el.clientWidth || 300;
    let height = el.clientHeight || 200;
    function bars(): { label: string; seconds: number; colour: string }[] | string {
      if (cfg.scope === "range" || cfg.channel === "zones") {
        // For one activity, its own points among that day's.
        const mine = (p: { activity_id: number | null }) => cfg.scope === "range" || p.activity_id === ctx.activity?.id;
        const series = current.filter((d) => d.kind === "metric-series");
        const totals = series.map((s) => (s.kind === "metric-series" ? d3.sum(s.points.filter(mine), (p) => p.value) : 0));
        if (totals.every((t) => t === 0)) return `No zone times in this ${cfg.scope === "range" ? "range" : "activity"}. Set zones on the Athlete tab.`;
        return totals.map((t, i) => ({ label: `Z${i + 1}`, seconds: t, colour: ZONE_COLOURS[i] })).filter((b, i) => b.seconds > 0 || i < 5);
      }
      const s = pick(current, "streams")?.series[0];
      if (!s) return errors(current)[0] ?? "This activity has no such channel.";
      const values = Array.from(s.y).filter(Number.isFinite);
      const zr = pick(current, "zones");
      if (cfg.mode === "zones") {
        const set = zr?.sets[zr.sets.length - 1];
        const bounds = zr?.bound_values[zr.sets.length - 1];
        if (!set || !bounds) return "No zones in effect on this date, or a threshold they use is missing. Set them on the Athlete tab.";
        const bands = zoneBands(set, bounds);
        // Standing still has no pace.
        const counted = set.kind === "pace" ? values.filter((v) => v > 0) : values;
        return bands.map((b, i) => ({
          label: `${b.name} (${zoneRange(set.kind, b, ctx.units, sportPaceUnit(ctx.activity, ctx.units))})`,
          seconds: counted.filter((v) => v >= b.from && v < b.to).length,
          colour: ZONE_COLOURS[i % ZONE_COLOURS.length],
        }));
      }
      const channel = cfg.channel;
      const disp = channelDisplay(channel, ctx.units);
      const shown = values.map(disp.scale);
      const bin = cfg.bin_width > 0 ? cfg.bin_width : 10;
      const groups = d3.rollup(shown, (v) => v.length, (v) => Math.floor(v / bin) * bin);
      return [...groups.entries()]
        .sort((a, b) => a[0] - b[0])
        .map(([k, n]) => ({ label: `${k}–${k + bin} ${disp.unit}`, seconds: n, colour: CHANNEL_COLOURS[channel] ?? "steelblue" }));
    }
    function render() {
      const b = bars();
      if (typeof b === "string") return message(el, b);
      const { svg, g } = frame(el, { top: 6, right: 60, bottom: 6, left: 120 });
      svg.attr("width", width).attr("height", height);
      const w = width - 180;
      const h = height - 12;
      const y = d3.scaleBand().domain(b.map((x) => x.label)).range([0, h]).padding(0.15);
      const x = d3.scaleLinear().domain([0, d3.max(b, (x) => x.seconds) || 1]).range([0, w]);
      const total = d3.sum(b, (x) => x.seconds) || 1;
      g.append("g").call(d3.axisLeft(y).tickSize(0));
      const row = g.selectAll("g.bar").data(b).join("g").attr("class", "bar").attr("transform", (d) => `translate(0,${y(d.label)})`);
      row.append("rect").attr("height", y.bandwidth()).attr("width", (d) => x(d.seconds)).attr("fill", (d) => d.colour);
      row
        .append("text")
        .attr("x", (d) => x(d.seconds) + 4)
        .attr("y", y.bandwidth() / 2 + 3)
        .text((d) => `${duration(d.seconds)} · ${Math.round((100 * d.seconds) / total)}%`);
    }
    render();
    return {
      update(d, c) {
        current = d;
        cfg = c;
        render();
      },
      resize(w, h) {
        width = w;
        height = h;
        render();
      },
      destroy: () => void (el.innerHTML = ""),
    };
  },
};
