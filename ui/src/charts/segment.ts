// Charts for the Segments tab: the segment's map, its progression, the
// efforts table and an overlay of the ticked efforts. The table's filter,
// ticks and anchor are shared through `ctx.effortChoice`, and the map and
// overlay replay the ticked efforts on the shared clock `ctx.replay`.

import * as d3 from "d3";
import { mount, unmount } from "svelte";
import { get, writable } from "svelte/store";
import type { Map as MapLibre } from "maplibre-gl";
import type { StreamChannel as Channel, Season, SegmentEffort } from "../api/bindings";
import { createClock } from "../lib/clock";
import type { ReplayClock } from "../lib/clock";
import { DEFAULT_EFFORT_COLUMNS, EFFORT_COLUMNS, EFFORT_COLUMN_TITLES, NO_CHOICE, chooseEfforts, effortColour, effortColumns, linesAt, linesAtTime, spreadLabels } from "../lib/efforts";
import type { EffortChoice, EffortColumn, EffortLine, LinePoint } from "../lib/efforts";
import { distance, duration, parseDate, signedDuration } from "../lib/format";
import { RouteLayer, createMap, mapStyle } from "../map/maplibre";
import ReplayControls from "../map/ReplayControls.svelte";
import { cumulative, effortRequest, fractionAt, pointAlong, progressFrom, timeAt } from "../map/replay";
import type { LngLat, Progress } from "../map/replay";
import SegmentEfforts from "./SegmentEfforts.svelte";
import type { ChartContext, ChartType, DataResult } from "./types";
import { CHANNEL_LABELS, channelDisplay, errors, frame, message, pick } from "./util";
import { currentFontScale } from "../lib/display";

type NoConfig = Record<string, never>;

const effortsOf = (d: DataResult[]): SegmentEffort[] => pick(d, "segment-efforts")?.efforts ?? [];

/** The shared effort choice, or a private one outside the app's pages. */
function choiceOf(ctx: ChartContext) {
  return ctx.effortChoice ?? writable<EffortChoice>(NO_CHOICE);
}

/** The shared replay clock, or a private one. */
function clockOf(ctx: ChartContext): ReplayClock {
  return ctx.replay ?? createClock();
}

/** Sets the replay's length to the slowest ticked effort, so it can play. */
function timeReplay(clock: ReplayClock, ticked: SegmentEffort[]): void {
  clock.setTotal(ticked.reduce((m, e) => Math.max(m, e.elapsed_s), 0));
}

/** Whether a replay is under way, so its markers should show. */
const replaying = (clock: ReplayClock) => {
  const s = get(clock);
  return s.playing || s.t > 0;
};

/** A box of replay controls in a tile's corner. */
function controlsBox(el: HTMLElement, clock: ReplayClock) {
  const box = document.createElement("div");
  box.style.cssText =
    "position:absolute;top:6px;left:6px;z-index:2;width:220px;padding:4px 6px;background:var(--panel);border:1px solid var(--border);border-radius:6px";
  el.appendChild(box);
  const view = mount(ReplayControls, { target: box, props: { clock } });
  return () => unmount(view);
}

export const segmentMap: ChartType<NoConfig> = {
  id: "segment-map",
  name: "Segment map",
  scope: "segment",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment", segment: ctx.segment.id }, { kind: "segment-efforts", segment: ctx.segment.id }] : []),
  mount(el, data, _config, ctx) {
    const coords = (d: DataResult[]): LngLat[] => (pick(d, "segment")?.segment.geometry.polyline ?? []).map(([lat, lon]) => [lon, lat]);
    const clock = clockOf(ctx);
    const choice = choiceOf(ctx);
    let current = data;
    let path = coords(data);
    let cum = cumulative(path);
    // Replay riders, loaded when a replay starts for the ticked efforts.
    let riders: { colour: string; progress: Progress }[] = [];
    let ridersFor = "";
    let seq = 0;
    let map: MapLibre | null = null;
    let layer: RouteLayer | null = null;
    let destroyed = false;

    el.innerHTML = "";
    const container = document.createElement("div");
    container.style.cssText = "position:absolute;inset:0";
    el.appendChild(container);
    const removeControls = controlsBox(el, clock);
    mapStyle(ctx.theme).then((style) => {
      if (destroyed) return;
      map = createMap(container, style);
      layer = new RouteLayer(map);
      layer.show(path, null);
    });

    function ride() {
      const t = get(clock).t;
      layer?.ride(replaying(clock) && path.length >= 2 ? riders.map((r) => ({ coord: pointAlong(path, cum, fractionAt(r.progress, t)), colour: r.colour })) : []);
    }

    async function loadRiders() {
      const { shown, ticked } = chooseEfforts(effortsOf(current), get(choice));
      const key = ticked.map((e) => e.id).join(",");
      if (key === ridersFor) return ride();
      ridersFor = key;
      const mine = ++seq;
      const results = await ctx.fetch(ticked.map((e) => effortRequest(e)));
      if (mine !== seq) return;
      riders = ticked.flatMap((e, i) => {
        const progress = progressFrom(results[i], e);
        return progress ? [{ colour: effortColour(shown.indexOf(e)), progress }] : [];
      });
      ride();
    }

    const unsubs = [
      choice.subscribe((c) => timeReplay(clock, chooseEfforts(effortsOf(current), c).ticked)),
      clock.subscribe(() => (replaying(clock) ? loadRiders() : ride())),
    ];
    return {
      update(d) {
        current = d;
        path = coords(d);
        cum = cumulative(path);
        ridersFor = "";
        timeReplay(clock, chooseEfforts(effortsOf(d), get(choice)).ticked);
        layer?.show(path, null, false);
      },
      resize() {
        map?.resize();
      },
      destroy() {
        destroyed = true;
        seq++;
        unsubs.forEach((u) => u());
        removeControls();
        map?.remove();
        el.innerHTML = "";
      },
    };
  },
};

type EffortsConfig = { columns: EffortColumn[] };

export const segmentEfforts: ChartType<EffortsConfig> = {
  id: "segment-efforts",
  name: "Segment efforts",
  scope: "segment",
  configSchema: {
    type: "object",
    properties: {
      columns: {
        type: "array",
        title: "Columns",
        description: "Also chosen by right-clicking the table",
        items: { type: "string", enum: [...EFFORT_COLUMNS], enumTitles: EFFORT_COLUMNS.map((c) => EFFORT_COLUMN_TITLES[c]) },
      },
    },
  },
  defaultConfig: { columns: DEFAULT_EFFORT_COLUMNS },
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment-efforts", segment: ctx.segment.id }, { kind: "annotations" }] : []),
  mount(el, data, config, ctx) {
    const seasonsOf = (d: DataResult[]): Season[] => pick(d, "annotations")?.seasons ?? [];
    const efforts = writable(effortsOf(data));
    const seasons = writable(seasonsOf(data));
    const columns = writable(effortColumns(config.columns));
    let cfg = config;
    // Shown at once; the tile keeps them when it can.
    const onColumns = (next: EffortColumn[]) => {
      columns.set(next);
      cfg = { ...cfg, columns: next };
      ctx.saveConfig?.(cfg);
    };
    el.innerHTML = "";
    const view = mount(SegmentEfforts, { target: el, props: { efforts, seasons, columns, onColumns, choice: choiceOf(ctx), ctx } });
    return {
      update(d, c) {
        efforts.set(effortsOf(d));
        seasons.set(seasonsOf(d));
        cfg = c;
        columns.set(effortColumns(c.columns));
      },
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

/** A channel, or "gap": time behind (+) or ahead of (−) the anchor effort at each point along the segment. */
type OverlayChannel = Channel | "gap";
type OverlayConfig = { channel: OverlayChannel; along: "distance" | "time" };

const GAP_STEPS = 200;

const channelLabel = (c: OverlayChannel) => (c === "gap" ? "Time gap" : (CHANNEL_LABELS[c] ?? c));

/** An effort's samples of a channel along the segment, by distance from its start or time into it. */
function channelLine(r: DataResult | undefined, e: SegmentEffort, channel: Channel, along: OverlayConfig["along"], scale: (v: number) => number) {
  if (r?.kind !== "streams") return null;
  const dist = r.series.find((s) => s.channel === "distance");
  const s = r.series.find((s) => s.channel === channel);
  if (!dist || !s) return null;
  const pts: [number, number][] = [];
  const ts: number[] = [];
  let d0: number | null = null;
  s.y.forEach((v, i) => {
    const t = s.x[i] - e.start_s;
    if (t < 0 || t > e.elapsed_s + 0.5) return;
    if (d0 === null && Number.isFinite(dist.y[i])) d0 = dist.y[i];
    const x = along === "distance" ? dist.y[i] - (d0 ?? dist.y[i]) : t;
    if (!Number.isFinite(v) || !Number.isFinite(x)) return;
    pts.push([x, scale(v)]);
    ts.push(t);
  });
  return pts.length > 1 ? { pts, ts } : null;
}

/**
 * An effort's time gap to the anchor at even fractions of the segment,
 * against distance along the anchor or the anchor's time there.
 */
function gapLine(p: Progress, anchor: Progress, length: number, along: OverlayConfig["along"]) {
  const pts: [number, number][] = [];
  const ts: number[] = [];
  for (let i = 0; i <= GAP_STEPS; i++) {
    const f = i / GAP_STEPS;
    const t = timeAt(p, f);
    const anchorT = timeAt(anchor, f);
    pts.push([along === "distance" ? f * length : anchorT, t - anchorT]);
    ts.push(t);
  }
  return { pts, ts };
}

/** Pixels from a replay marker within which the pointer shows the replay's values. */
const MARKER_HIT = 9;

export const segmentOverlay: ChartType<OverlayConfig> = {
  id: "segment-overlay",
  name: "Segment effort overlay",
  scope: "segment",
  configSchema: {
    type: "object",
    properties: {
      channel: {
        type: "string",
        title: "Channel",
        enum: ["gap", ...OVERLAY_CHANNELS],
        enumTitles: ["Time gap to the anchor", ...OVERLAY_CHANNELS.map((c) => CHANNEL_LABELS[c] ?? c)],
      },
      along: { type: "string", title: "Along", enum: ["distance", "time"], enumTitles: ["Distance", "Time"] },
    },
  },
  defaultConfig: { channel: "gap", along: "distance" },
  requests: (_c, ctx) => (ctx.segment ? [{ kind: "segment-efforts", segment: ctx.segment.id }] : []),
  mount(el, data, config, ctx) {
    let efforts = effortsOf(data);
    // The tile's selects change these and keep them as the tile's settings.
    let cfg = config;
    let channel = config.channel;
    let along = config.along;
    let width = el.clientWidth || 500;
    let height = el.clientHeight || 260;
    let lines: EffortLine[] = [];
    let anchorLabel = "";
    let loading = false;
    let seq = 0;
    let scales: { x: d3.ScaleLinear<number, number>; y: d3.ScaleLinear<number, number>; g: d3.Selection<SVGGElement, unknown, null, undefined> } | null = null;
    /** Redraws the tooltip for the replay's new time, while it shows the replay. */
    let refreshHover: (() => void) | null = null;
    const choice = choiceOf(ctx);
    const clock = clockOf(ctx);

    el.innerHTML = "";
    el.classList.add("chart");
    const plot = document.createElement("div");
    plot.style.cssText = "position:absolute;inset:0";
    const bar = document.createElement("div");
    bar.className = "row";
    bar.style.cssText = "position:absolute;top:6px;right:8px;z-index:1";
    el.append(plot, bar);
    const removeControls = controlsBox(el, clock);
    const select = (options: [string, string][], value: string, onchange: (v: string) => void) => {
      const s = document.createElement("select");
      for (const [v, label] of options) s.add(new Option(label, v, false, v === value));
      s.onchange = () => onchange(s.value);
      bar.appendChild(s);
      return s;
    };
    /** Shows a choice from the selects at once, and keeps it as the tile's settings when it can. */
    const choose = (patch: Partial<OverlayConfig>) => {
      cfg = { ...cfg, ...patch };
      ctx.saveConfig?.(cfg);
      load();
    };
    const channelSelect = select(
      [["gap", "Time gap"], ...OVERLAY_CHANNELS.map((c): [string, string] => [c, channelLabel(c)])],
      channel,
      (v) => {
        channel = v as OverlayChannel;
        choose({ channel });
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
        choose({ along });
      },
    );

    function draw() {
      scales = null;
      refreshHover = null;
      if (lines.length === 0) {
        const { ticked } = chooseEfforts(efforts, get(choice));
        const text = !ticked.length ? "Tick efforts to overlay them." : loading ? "Loading…" : `No ${channelLabel(channel)} data for the ticked efforts.`;
        return message(plot, text);
      }
      const gap = channel === "gap";
      const unit = gap ? "s" : channelDisplay(channel as Channel, ctx.units).unit;
      const { svg, g, margin } = frame(plot, { top: 70, right: 14, bottom: 24, left: 52 });
      const w = Math.max(10, width - margin.left - margin.right);
      const h = Math.max(10, height - margin.top - margin.bottom);
      svg.attr("width", width).attr("height", height);
      const all = lines.flatMap((l) => l.pts);
      const x = d3.scaleLinear().domain([0, d3.max(all, (p) => p[0]) ?? 1]).range([0, w]);
      const [lo, hi] = d3.extent(all, (p) => p[1]) as [number, number];
      const y = d3.scaleLinear().domain([channel === "alt" || gap ? lo : Math.min(0, lo), hi]).nice().range([h, 0]);
      const fx = (v: number) => (along === "distance" ? distance(v, ctx.units, 1) : duration(v));
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(Math.max(2, Math.floor(w / 80))).tickFormat((v) => fx(Number(v))));
      g.append("g").call(
        d3
          .axisLeft(y)
          .ticks(Math.max(2, Math.floor(h / 30)))
          .tickFormat((v) => (gap ? signedDuration(Number(v)) : d3.format("~r")(Number(v)))),
      );
      if (gap) g.append("line").attr("x1", 0).attr("x2", w).attr("y1", y(0)).attr("y2", y(0)).attr("stroke", "var(--border)");
      svg
        .append("text")
        .attr("x", margin.left)
        .attr("y", margin.top - 6)
        .text(gap ? `Time gap to ${anchorLabel} (behind +, ahead −)` : `${channelLabel(channel)} (${unit})`);
      for (const l of lines) {
        g.append("path")
          .datum(l.pts)
          .attr("fill", "none")
          .attr("stroke", l.colour)
          .attr("stroke-width", l.anchor ? 2.5 : 1.4)
          .attr("stroke-opacity", 0.85)
          .attr("d", d3.line().x((p) => x(p[0])).y((p) => y(p[1])));
      }
      scrubbing(g, x, y, w, h, fx, unit);
      scales = { x, y, g: g.append("g").style("pointer-events", "none") };
      drawMarkers();
    }

    /**
     * The efforts' values, written beside a handful of their points so the
     * range shows without covering them: the two ends, the anchor, a few
     * spread between, and the effort under the pointer with its date. From
     * a replay marker it shows each effort where the replay has it, pinned
     * and following the replay as it plays or is scrubbed; elsewhere, at a
     * crosshair under the pointer. Values are the gap or the channel's.
     */
    function scrubbing(
      g: d3.Selection<SVGGElement, unknown, null, undefined>,
      x: d3.ScaleLinear<number, number>,
      y: d3.ScaleLinear<number, number>,
      w: number,
      h: number,
      fx: (v: number) => string,
      unit: string,
    ) {
      const gap = channel === "gap";
      const layer = g.append("g").style("pointer-events", "none");
      const k = currentFontScale();
      /** Room for a boxed line of label text; labels are never closer. */
      const spacing = 17 * k;
      const maxLabels = Math.max(2, Math.min(6, Math.floor(h / (spacing * 1.6))));
      const where = (v: number) => (gap && along === "time" ? `anchor at ${fx(v)}` : `at ${fx(v)}`);
      const value = (p: LinePoint) => (gap ? signedDuration(p.y) : `${Math.abs(p.y) >= 100 ? Math.round(p.y) : p.y.toFixed(1)} ${unit}`);
      const short = (p: LinePoint) => (gap && p.line.anchor ? "anchor" : value(p));
      const long = (p: LinePoint) => `${p.line.title}: ${value(p)}${gap ? `, ${duration(p.t)} in` : ""}`;
      // On a slightly see-through box, to the right of the point unless the
      // text (at roughly 6 px a character) would run off the plot.
      const text = (sx: number, sy: number, s: string, fill: string, bold = false) => {
        const right = sx + 8 + s.length * 6 * k < w || sx < w / 2;
        const label = layer.append("g");
        const box = label.append("rect").attr("rx", 3).attr("fill", "var(--panel)").attr("fill-opacity", 0.85).attr("stroke", "var(--border)");
        const t = label
          .append("text")
          .attr("x", sx + (right ? 10 : -10))
          .attr("y", sy)
          .attr("dy", "0.35em")
          .attr("text-anchor", right ? "start" : "end")
          .attr("fill", fill)
          .attr("font-weight", bold ? 600 : null)
          .style("font-size", `${11 * k}px`)
          .text(s);
        // Sized to the text once drawn; not measurable outside a browser.
        const b = (t.node() as SVGTextElement | null)?.getBBox?.();
        if (b) box.attr("x", b.x - 4).attr("y", b.y - 1).attr("width", b.width + 8).attr("height", b.height + 2);
        else box.remove();
      };
      /** Labels some of `at` (`hovered` with its date), and writes `heading` at the top beside `hx`. */
      const labelPoints = (at: LinePoint[], hovered: LinePoint | null, heading: string, hx: number) => {
        const py = (p: LinePoint) => y(p.y);
        let chosen = spreadLabels(at, py, maxLabels, spacing, at.filter((p) => p.line.anchor));
        if (hovered && !chosen.includes(hovered)) chosen = [...chosen.filter((p) => Math.abs(py(p) - py(hovered)) >= spacing), hovered];
        for (const p of chosen) text(x(p.x), py(p), p === hovered ? long(p) : short(p), p.line.colour, p.line.anchor || p === hovered);
        text(hx, 6 * k, heading, "var(--muted)");
      };
      /** Where the pointer last was over the plot, in plot coordinates. */
      let pointer: [number, number] | null = null;
      let inside = false;
      /**
       * Whether the pointer last rested on a replay marker: the replay's
       * values then stay pinned, also once the pointer leaves for the
       * replay's scrubber, until it moves over the plot again.
       */
      let onReplay = false;

      function show() {
        layer.selectAll("*").remove();
        if (onReplay && !replaying(clock)) onReplay = false;
        if (!pointer || (!inside && !onReplay)) return;
        const [px, my] = pointer;
        if (onReplay) {
          const t = get(clock).t;
          const at = linesAtTime(lines, t);
          for (const p of at) layer.append("circle").attr("cx", x(p.x)).attr("cy", y(p.y)).attr("r", 8).attr("fill", "none").attr("stroke", p.line.colour).attr("stroke-width", 1.5);
          return labelPoints(at, null, `Replay at ${duration(t)}`, px);
        }
        const at = linesAt(lines, x.invert(px));
        if (at.length === 0) return;
        layer.append("line").attr("x1", px).attr("x2", px).attr("y1", 0).attr("y2", h).attr("stroke", "var(--muted)").attr("stroke-dasharray", "3 3");
        for (const p of at) layer.append("circle").attr("cx", x(p.x)).attr("cy", y(p.y)).attr("r", 3.5).attr("fill", p.line.colour).attr("stroke", "var(--panel)");
        // The effort whose point is nearest the pointer, when it is close.
        const near = at.reduce<LinePoint | null>((best, p) => (!best || Math.abs(y(p.y) - my) < Math.abs(y(best.y) - my) ? p : best), null);
        const hovered = near && Math.abs(y(near.y) - my) <= spacing / 2 + 4 ? near : null;
        labelPoints(at, hovered, where(x.invert(px)), px);
      }

      g.append("rect")
        .attr("width", w)
        .attr("height", h)
        .attr("fill", "transparent")
        .style("cursor", "crosshair")
        .on("pointermove", (ev: PointerEvent) => {
          const [mx, my] = d3.pointer(ev);
          pointer = [Math.max(0, Math.min(w, mx)), my];
          inside = true;
          onReplay = replaying(clock) && linesAtTime(lines, get(clock).t).some((p) => Math.hypot(x(p.x) - mx, y(p.y) - my) <= MARKER_HIT);
          show();
        })
        .on("pointerleave", () => {
          inside = false;
          show();
        });
      refreshHover = () => {
        if (onReplay) show();
      };
    }

    /** Each effort's position at the replay clock's time. */
    function drawMarkers() {
      if (!scales) return;
      const { x, y, g } = scales;
      g.selectAll("*").remove();
      if (!replaying(clock)) return;
      for (const p of linesAtTime(lines, get(clock).t)) {
        g.append("circle").attr("cx", x(p.x)).attr("cy", y(p.y)).attr("r", 5).attr("fill", p.line.colour).attr("stroke", "var(--panel)").attr("stroke-width", 1.5);
      }
    }

    /** Fetches the ticked efforts' samples (and the anchor's), then draws them. */
    async function load() {
      const mine = ++seq;
      const { shown, ticked, anchor } = chooseEfforts(efforts, get(choice));
      timeReplay(clock, ticked);
      if (ticked.length === 0) {
        lines = [];
        return draw();
      }
      const gap = channel === "gap";
      const wanted = gap && anchor && !ticked.includes(anchor) ? [...ticked, anchor] : ticked;
      loading = true;
      const results = await ctx.fetch(wanted.map((e) => effortRequest(e, gap ? [] : [channel as Channel]))).finally(() => {
        if (mine === seq) loading = false;
      });
      if (mine !== seq) return;
      const anchorProgress = anchor ? progressFrom(results[wanted.indexOf(anchor)], anchor) : null;
      const anchorLength = anchor ? (anchor.avg_speed ?? 0) * anchor.elapsed_s : 0;
      anchorLabel = anchor ? `${anchor.date} (${duration(anchor.elapsed_s)})` : "";
      const scale = gap ? (v: number) => v : channelDisplay(channel as Channel, ctx.units).scale;
      lines = ticked.flatMap((e, k) => {
        let line: { pts: [number, number][]; ts: number[] } | null = null;
        if (gap) {
          const p = progressFrom(results[k], e);
          line = p && anchorProgress && anchorLength > 0 ? gapLine(p, anchorProgress, anchorLength, along) : null;
        } else {
          line = channelLine(results[k], e, channel as Channel, along, scale);
        }
        const title = `${e.date} · ${duration(e.elapsed_s)}${e === anchor ? " (anchor)" : ""}`;
        return line ? [{ ...line, colour: effortColour(shown.indexOf(e)), title, anchor: e === anchor }] : [];
      });
      draw();
    }

    const unsubs = [
      choice.subscribe(() => load()),
      clock.subscribe(() => {
        drawMarkers();
        refreshHover?.();
      }),
    ];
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
        unsubs.forEach((u) => u());
        removeControls();
        el.innerHTML = "";
      },
    };
  },
};
