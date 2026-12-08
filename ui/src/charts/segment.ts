// Charts for the Segments tab: the segment's map, its progression, the
// efforts table and an overlay of the ticked efforts. The table's filter
// and ticks are shared through `ctx.effortChoice`, so the progression and
// the overlay follow it.

import * as d3 from "d3";
import { mount, unmount } from "svelte";
import { get, writable } from "svelte/store";
import type { Map as MapLibre } from "maplibre-gl";
import type { StreamChannel as Channel, SegmentEffort } from "../api/bindings";
import { NO_CHOICE, chooseEfforts, effortColour } from "../lib/efforts";
import type { EffortChoice } from "../lib/efforts";
import { distance, duration, parseDate } from "../lib/format";
import { RouteLayer, createMap, mapStyle } from "../map/maplibre";
import SegmentEfforts from "./SegmentEfforts.svelte";
import type { ChartContext, ChartType, DataResult } from "./types";
import { CHANNEL_LABELS, channelDisplay, errors, frame, message, pick } from "./util";

type NoConfig = Record<string, never>;

const effortsOf = (d: DataResult[]): SegmentEffort[] => pick(d, "segment-efforts")?.efforts ?? [];

/** The shared effort choice, or a private one outside the app's pages. */
function choiceOf(ctx: ChartContext) {
  return ctx.effortChoice ?? writable<EffortChoice>(NO_CHOICE);
}

export const segmentMap: ChartType<NoConfig> = {
  id: "segment-map",
  name: "Segment map",
  scope: "segment",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment", segment: ctx.segment.id }] : []),
  mount(el, data) {
    const coords = (d: DataResult[]) => (pick(d, "segment")?.segment.geometry.polyline ?? []).map(([lat, lon]) => [lon, lat] as [number, number]);
    let current = data;
    let map: MapLibre | null = null;
    let layer: RouteLayer | null = null;
    let destroyed = false;
    el.innerHTML = "";
    const container = document.createElement("div");
    container.style.cssText = "position:absolute;inset:0";
    el.appendChild(container);
    mapStyle().then((style) => {
      if (destroyed) return;
      map = createMap(container, style);
      layer = new RouteLayer(map);
      layer.show(coords(current), null);
    });
    return {
      update(d) {
        current = d;
        layer?.show(coords(d), null, false);
      },
      resize() {
        map?.resize();
      },
      destroy() {
        destroyed = true;
        map?.remove();
        el.innerHTML = "";
      },
    };
  },
};

export const segmentEfforts: ChartType<NoConfig> = {
  id: "segment-efforts",
  name: "Segment efforts",
  scope: "segment",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment-efforts", segment: ctx.segment.id }] : []),
  mount(el, data, _config, ctx) {
    const efforts = writable(effortsOf(data));
    el.innerHTML = "";
    const view = mount(SegmentEfforts, { target: el, props: { efforts, choice: choiceOf(ctx), ctx } });
    return {
      update: (d) => efforts.set(effortsOf(d)),
      resize() {},
      destroy() {
        unmount(view);
        el.innerHTML = "";
      },
    };
  },
};

export const segmentProgression: ChartType<NoConfig> = {
  id: "segment-progression",
  name: "Segment progression",
  scope: "segment",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment-efforts", segment: ctx.segment.id }, { kind: "annotations" }] : []),
  mount(el, data, _config, ctx) {
    let current = data;
    let width = el.clientWidth || 500;
    let height = el.clientHeight || 220;
    const choice = choiceOf(ctx);

    // Elapsed time by date, coloured by season, personal bests marked;
    // efforts left out by the table's filter or ticks are faded.
    function render() {
      const efforts = effortsOf(current);
      if (efforts.length === 0) return message(el, errors(current)[0] ?? "No efforts yet.");
      const ticked = new Set(chooseEfforts(efforts, get(choice)).ticked.map((e) => e.id));
      const seasons = pick(current, "annotations")?.seasons ?? [];
      const pts = efforts
        .filter((e) => e.date)
        .map((e) => ({ ...e, d: parseDate(e.date!) }))
        .sort((a, b) => a.d.getTime() - b.d.getTime());
      const { svg, g, margin } = frame(el, { top: 10, right: 14, bottom: 22, left: 52 });
      const w = Math.max(10, width - margin.left - margin.right);
      const h = Math.max(10, height - margin.top - margin.bottom);
      svg.attr("width", width).attr("height", height);
      const [d0, d1] = d3.extent(pts, (p) => p.d) as [Date, Date];
      const pad = d0.getTime() === d1.getTime() ? 86_400_000 : 0;
      const x = d3.scaleTime().domain([new Date(d0.getTime() - pad), new Date(d1.getTime() + pad)]).range([0, w]);
      const y = d3.scaleLinear().domain(d3.extent(pts, (p) => p.elapsed_s) as [number, number]).nice().range([0, h]);
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, Math.floor(w / 90))));
      g.append("g").call(d3.axisLeft(y).ticks(Math.max(2, Math.floor(h / 30))).tickFormat((v) => duration(Number(v))));
      const seasonOf = (date: string) => seasons.find((s) => s.start_date <= date && date <= s.end_date);
      let pb = Infinity;
      for (const p of pts) {
        const isPb = p.elapsed_s < pb;
        pb = Math.min(pb, p.elapsed_s);
        g.append("circle")
          .attr("cx", x(p.d))
          .attr("cy", y(p.elapsed_s))
          .attr("r", isPb ? 6 : 4)
          .attr("fill", seasonOf(p.date!)?.colour ?? "var(--accent)")
          .attr("fill-opacity", ticked.has(p.id) ? 1 : 0.2)
          .attr("stroke", isPb ? "var(--fg)" : "none")
          .style("cursor", "pointer")
          .on("click", () => ctx.openActivity(p.activity_id))
          .append("title")
          .text(`${p.date}: ${duration(p.elapsed_s)}${isPb ? " (PB)" : ""}`);
      }
    }

    const unsub = choice.subscribe(() => render());
    return {
      update(d) {
        current = d;
        render();
      },
      resize(w, h) {
        width = w;
        height = h;
        render();
      },
      destroy() {
        unsub();
        el.innerHTML = "";
      },
    };
  },
};

const OVERLAY_CHANNELS: Channel[] = ["power", "hr", "speed", "cadence", "alt"];

type OverlayConfig = { channel: Channel; along: "distance" | "time" };
type Line = { colour: string; title: string; pts: [number, number][] };

export const segmentOverlay: ChartType<OverlayConfig> = {
  id: "segment-overlay",
  name: "Segment effort overlay",
  scope: "segment",
  configSchema: {
    type: "object",
    properties: {
      channel: { type: "string", title: "Channel", enum: OVERLAY_CHANNELS, enumTitles: OVERLAY_CHANNELS.map((c) => CHANNEL_LABELS[c] ?? c) },
      along: { type: "string", title: "Along", enum: ["distance", "time"], enumTitles: ["Distance", "Time"] },
    },
  },
  defaultConfig: { channel: "power", along: "distance" },
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment-efforts", segment: ctx.segment.id }] : []),
  mount(el, data, config, ctx) {
    let efforts = effortsOf(data);
    // The tile's selects change these without saving the page.
    let cfg = config;
    let channel = config.channel;
    let along = config.along;
    let width = el.clientWidth || 500;
    let height = el.clientHeight || 260;
    let lines: Line[] = [];
    let seq = 0;
    const choice = choiceOf(ctx);

    el.innerHTML = "";
    el.classList.add("chart");
    const bar = document.createElement("div");
    bar.className = "row";
    bar.style.cssText = "position:absolute;top:4px;right:8px;z-index:1";
    const select = (options: [string, string][], value: string, onchange: (v: string) => void) => {
      const s = document.createElement("select");
      for (const [v, label] of options) s.add(new Option(label, v, false, v === value));
      s.onchange = () => onchange(s.value);
      bar.appendChild(s);
      return s;
    };
    const channelSelect = select(
      OVERLAY_CHANNELS.map((c) => [c, CHANNEL_LABELS[c] ?? c]),
      channel,
      (v) => {
        channel = v as Channel;
        load();
      },
    );
    const alongSelect = select(
      [
        ["distance", "by distance"],
        ["time", "by time"],
      ],
      along,
      (v) => {
        along = v as OverlayConfig["along"];
        load();
      },
    );
    const plot = document.createElement("div");
    plot.style.cssText = "position:absolute;inset:0";
    el.append(plot, bar);

    function draw() {
      if (lines.length === 0) {
        const { ticked } = chooseEfforts(efforts, get(choice));
        return message(plot, ticked.length ? `No ${CHANNEL_LABELS[channel] ?? channel} data for the ticked efforts.` : "Tick efforts to overlay them.");
      }
      const disp = channelDisplay(channel, ctx.units);
      const { svg, g, margin } = frame(plot, { top: 34, right: 14, bottom: 24, left: 48 });
      const w = Math.max(10, width - margin.left - margin.right);
      const h = Math.max(10, height - margin.top - margin.bottom);
      svg.attr("width", width).attr("height", height);
      const all = lines.flatMap((l) => l.pts);
      const x = d3.scaleLinear().domain([0, d3.max(all, (p) => p[0]) ?? 1]).range([0, w]);
      const [lo, hi] = d3.extent(all, (p) => p[1]) as [number, number];
      const y = d3.scaleLinear().domain([channel === "alt" ? lo : Math.min(0, lo), hi]).nice().range([h, 0]);
      const fx = (v: number) => (along === "distance" ? distance(v, ctx.units, 1) : duration(v));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, Math.floor(w / 80))).tickFormat((v) => fx(Number(v))));
      g.append("g").call(d3.axisLeft(y).ticks(Math.max(2, Math.floor(h / 30))));
      svg.append("text").attr("x", 8).attr("y", 18).text(`${CHANNEL_LABELS[channel] ?? channel} (${disp.unit})`);
      for (const l of lines) {
        g.append("path")
          .datum(l.pts)
          .attr("fill", "none")
          .attr("stroke", l.colour)
          .attr("stroke-width", 1.4)
          .attr("stroke-opacity", 0.85)
          .attr("d", d3.line().x((p) => x(p[0])).y((p) => y(p[1])))
          .append("title")
          .text(l.title);
      }
    }

    /** Fetches the ticked efforts' samples, then draws them. */
    async function load() {
      const mine = ++seq;
      const { shown, ticked } = chooseEfforts(efforts, get(choice));
      if (ticked.length === 0) {
        lines = [];
        return draw();
      }
      const results = await ctx.fetch(
        ticked.map((e) => ({
          kind: "streams" as const,
          activity: e.activity_id,
          channels: ["distance", channel] as Channel[],
          window: [Math.floor(e.start_s), Math.ceil(e.end_s)] as [number, number],
          max_points: 5000,
        })),
      );
      if (mine !== seq) return;
      const disp = channelDisplay(channel, ctx.units);
      lines = results.flatMap((r, k) => {
        if (r.kind !== "streams") return [];
        const e = ticked[k];
        const dist = r.series.find((s) => s.channel === "distance");
        const s = r.series.find((s) => s.channel === channel);
        if (!dist || !s) return [];
        const d0 = dist.y.find(Number.isFinite) ?? 0;
        const pts = Array.from(s.y, (v, i) => [along === "distance" ? dist.y[i] - d0 : s.x[i] - e.start_s, disp.scale(v)] as [number, number]).filter(
          ([a, b]) => Number.isFinite(a) && Number.isFinite(b) && a >= 0,
        );
        return pts.length > 1 ? [{ colour: effortColour(shown.indexOf(e)), title: `${e.date} · ${duration(e.elapsed_s)}`, pts }] : [];
      });
      draw();
    }

    const unsub = choice.subscribe(() => load());
    return {
      update(d, c) {
        efforts = effortsOf(d);
        if (c.channel !== cfg.channel) channel = channelSelect.value = c.channel;
        if (c.along !== cfg.along) along = alongSelect.value = c.along;
        cfg = c;
        load();
      },
      resize(w, h) {
        width = w;
        height = h;
        draw();
      },
      destroy() {
        seq++;
        unsub();
        el.innerHTML = "";
      },
    };
  },
};
