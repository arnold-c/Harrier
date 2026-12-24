// Activity plots: channels and fields (any stream the file had, such as
// running dynamics or Connect IQ data) stacked in panels or combined in
// one, sharing the x axis (time or distance), with lap bands, zone shading,
// a shared crosshair, brushing and wheel zoom that re-requests the visible
// window at full resolution. Lines are drawn on canvas; axes and overlays
// are SVG. On an Extend merge preview with a part picked, that part's
// stretch is drawn bright and the rest dimmed. A group's parts (a
// triathlon's legs and transitions) show as bars along the x axis, and a
// table of the laps left of the plots selects and zooms to a lap or part
// when clicked.

import * as d3 from "d3";
import type { Unsubscriber } from "svelte/store";
import type { DataRequest, Lap, PowerUnits, StreamKey } from "../api/bindings";
import { SPORT_COLOURS, distance as distanceText, duration } from "../lib/format";
import { coveredMetres, nestLaps, padRange, rangeToX } from "./laps";
import { rangeStatsPane } from "./range-stats";
import { applyChoice, chooseByClick } from "./choice";
import type { DecodedSeries } from "../api/raw";
import { mergeExtent, mergeExtentFor, mergeFieldHighlights } from "../app/review";
import type { MergeExtent } from "../app/review";
import { pinnedDomain } from "../lib/merge";
import { PACE_CHOICES, PACE_UNITS, paceRange, paceUnit, toPace } from "../lib/pace";
import type { PaceChoice } from "../lib/pace";
import type { ChartContext, ChartType, ChosenRange, DataResult, SecondsRange } from "./types";
import {
  ZONE_COLOURS,
  cssVar,
  esc,
  formatX,
  isChannel,
  message,
  nearestIndex,
  paceDisplay,
  paceSpeed,
  pick,
  smooth,
  sourceStream,
  streamColour,
  streamDisplay,
  streamLabel,
  zoneBands,
  zoneKindOf,
} from "./util";
import { currentFontScale } from "../lib/display";

export type SeriesConfig = {
  /** Stream keys per panel: channel names or field keys. */
  panels: StreamKey[][];
  layout: "stacked" | "combined";
  smoothing: number;
  shade_zones: boolean;
  units: PowerUnits;
  /** Show a table of the laps left of the plots. */
  lap_table: boolean;
  /** This tile's colours of streams, by key, over the colours set in Settings. */
  colours?: Record<string, string>;
  /** The distance pace streams are given per; "auto" (or unset) follows the sport and units. */
  pace_unit?: PaceChoice;
};

/** The longest a plot's smoothing window may be, s. */
const MAX_SMOOTHING_S = 600;

const BASE_MARGIN = { left: 48, right: 48, top: 6, bottom: 22 };
/** Height of the strip of a group's parts above the x axis. */
const PARTS_H = 14;
/** Width of the laps table left of the plots, open and folded. */
const LAPS_OPEN_W = 210;
const LAPS_FOLDED_W = 22;
const PANEL_GAP = 8;
const LINE_WIDTH = 1.2;
/** Opacity of a merge preview outside the picked part's stretch, and line width within it. */
const DIM = 0.25;
const BRIGHT_WIDTH = 2;

function channels(c: SeriesConfig): StreamKey[] {
  return [...new Set(c.panels.flat())];
}

/** The streams to fetch: the shown ones, with pace fetched as its speed. */
function fetched(c: SeriesConfig): StreamKey[] {
  return [...new Set(channels(c).map(sourceStream))];
}

/** Whether any panel of a tile's settings shows pace. */
function showsPace(config: Record<string, unknown>): boolean {
  return Array.isArray(config.panels) && config.panels.flat().some((k) => paceSpeed(k) !== null);
}

function streamsRequest(c: SeriesConfig, ctx: ChartContext, window?: [number, number]): DataRequest {
  return {
    kind: "streams",
    activity: ctx.activity!.id,
    channels: fetched(c),
    x_axis: ctx.xAxis,
    window: window ?? null,
    // Smoothing needs every sample; otherwise a few thousand points per
    // channel are plenty for the width of a window.
    max_points: c.smoothing > 0 || window ? 200_000 : 3000,
    units: c.units,
  };
}

export const activitySeries: ChartType<SeriesConfig> = {
  id: "activity-series",
  name: "Activity series",
  scope: "activity",
  configSchema: {
    type: "object",
    properties: {
      panels: { type: "array", title: "Panels", format: "channel-groups", items: { type: "array", items: { type: "string" } } },
      layout: { type: "string", title: "Layout", enum: ["stacked", "combined"], enumTitles: ["Stacked", "Combined"] },
      smoothing: {
        type: "integer",
        title: "Smoothing (s)",
        description: "Seconds each point averages over; 0 draws every sample as recorded",
        minimum: 0,
        maximum: MAX_SMOOTHING_S,
        examples: [0, 3, 5, 10, 30, 60],
      },
      shade_zones: { type: "boolean", title: "Shade zones" },
      units: { type: "string", title: "Power", enum: ["watts", "watts_per_kg"], enumTitles: ["W", "W/kg"] },
      pace_unit: {
        type: "string",
        title: "Pace",
        enum: [...PACE_CHOICES],
        enumTitles: PACE_CHOICES.map((p) => (p === "auto" ? "For the sport" : PACE_UNITS[p].label)),
        visible: showsPace,
      },
      lap_table: { type: "boolean", title: "Laps table" },
      colours: { type: "object", title: "Colours", format: "stream-colours" },
    },
  },
  defaultConfig: {
    panels: [["hr"], ["power"], ["speed"], ["alt"]],
    layout: "stacked",
    smoothing: 0,
    shade_zones: true,
    units: "watts",
    pace_unit: "auto",
    lap_table: true,
    colours: {},
  },

  requests(config, ctx) {
    if (!ctx.activity) return [];
    const reqs: DataRequest[] = [
      streamsRequest(config, ctx),
      { kind: "laps", activity: ctx.activity.id },
      // Distance a second, to place laps on the distance axis and measure them.
      { kind: "streams", activity: ctx.activity.id, channels: ["distance"], max_points: 1_000_000 },
    ];
    if (config.shade_zones) {
      // Speed and pace share pace zones, so each kind is asked for once.
      const kinds = new Set(channels(config).map(zoneKindOf));
      for (const kind of kinds) {
        if (kind) {
          reqs.push({ kind: "zones", sport: ctx.activity.sport, zone_kind: kind, from: ctx.activity.date, to: ctx.activity.date });
        }
      }
    }
    return reqs;
  },

  mount(el, data, config, ctx) {
    // Axis labels grow with the text size, so the margins do too.
    let MARGIN = { ...BASE_MARGIN };
    let cfg = config;
    let results = data;
    /** The tile's width; the plots get what the laps table leaves. */
    let fullWidth = el.clientWidth || 600;
    let width = fullWidth;
    /** Where the plots start, right of the laps table. */
    let plotsLeft = 0;
    let height = el.clientHeight || 300;
    let lapsOpen = true;
    /** The laps and segments chosen in any list of the activity's pages. */
    let chosen: ChosenRange[] = [];
    /** The row shift-click ranges start from. */
    let anchor: string | null = null;
    // The shared zoom (set from the map) and the shown zoom, which the
    // wheel also changes.
    let sharedZoom: [number, number] | null = null;
    let zoom: [number, number] | null = null;
    let zoomed: DecodedSeries[] | null = null;
    let refetch: ReturnType<typeof setTimeout> | undefined;
    let drag: number | null = null;
    let dragNow: number | null = null;

    el.innerHTML = "";
    el.classList.add("chart");
    // The tile body is already positioned; making it static or relative
    // would collapse it to zero height, since everything inside is absolute.
    if (getComputedStyle(el).position === "static") el.style.position = "relative";
    const canvas = document.createElement("canvas");
    canvas.style.position = "absolute";
    canvas.style.left = "0";
    canvas.style.top = "0";
    el.appendChild(canvas);
    const svg = d3.select(el).append("svg").style("position", "absolute").style("left", "0").style("top", "0");
    const tooltip = document.createElement("div");
    Object.assign(tooltip.style, {
      position: "absolute",
      pointerEvents: "none",
      background: "var(--panel)",
      border: "1px solid var(--border)",
      borderRadius: "6px",
      padding: "3px 6px",
      fontSize: "calc(11px * var(--font-scale, 1))",
      display: "none",
      whiteSpace: "nowrap",
    });
    el.appendChild(tooltip);
    // The laps table: the list of laps above the numbers of the lap hovered
    // or the selection, which stay in view however long the list is.
    const lapsPanel = document.createElement("div");
    lapsPanel.className = "laps-panel";
    Object.assign(lapsPanel.style, {
      position: "absolute",
      top: "0",
      left: "0",
      bottom: "0",
      display: "flex",
      flexDirection: "column",
      overflow: "hidden",
      borderRight: "1px solid var(--border)",
      background: "var(--panel)",
      fontSize: "calc(11px * var(--font-scale, 1))",
    });
    const lapsList = document.createElement("div");
    Object.assign(lapsList.style, { flex: "1 1 auto", minHeight: "0", overflow: "auto" });
    el.appendChild(lapsPanel);

    /** The laps, and a group's parts, from the results. */
    const lapsData = () => {
      const r = pick(results, "laps");
      return { laps: r?.laps ?? [], parts: r?.parts ?? [] };
    };
    /** Distance a second (the third request), to place and measure laps. */
    const distance = (): ArrayLike<number> | null => {
      const r = results[2];
      return r?.kind === "streams" ? (r.series.find((s) => s.channel === "distance")?.y ?? null) : null;
    };
    /** A range of seconds on the x axis. */
    const toX = (r: { start_s: number; end_s: number }) => rangeToX(r, ctx.xAxis, distance());

    type LapRow = { key: string; label: string; start_s: number; end_s: number; part: boolean; colour: string | null };
    /** The table's rows: each part above its own laps, else the laps. */
    function lapRows(): LapRow[] {
      const { laps, parts } = lapsData();
      const lapRow = (l: Lap, label: string): LapRow => ({ key: `lap:${l.idx}`, label, start_s: l.start_s, end_s: l.end_s, part: false, colour: null });
      if (parts.length === 0) return laps.length > 1 ? laps.map((l) => lapRow(l, `Lap ${l.idx + 1}`)) : [];
      const { nested, loose } = nestLaps(laps, parts);
      return [
        ...nested.flatMap(({ part, laps: own }) => [
          {
            key: `part:${part.idx}`,
            label: part.name,
            start_s: part.start_s,
            end_s: part.end_s,
            part: true,
            colour: part.sport ? SPORT_COLOURS[part.sport] : null,
          },
          ...own.map((l, k) => lapRow(l, `Lap ${k + 1}`)),
        ]),
        ...loose.map((l) => lapRow(l, `Lap ${l.idx + 1}`)),
      ];
    }

    /** What a stretch is called when it is one of the table's rows. */
    const labelFor = (r: SecondsRange) => lapRows().find((l) => Math.abs(l.start_s - r.start_s) < 1 && Math.abs(l.end_s - r.end_s) < 1)?.label ?? null;
    const stats = rangeStatsPane(ctx, { distance, labelFor });
    /** Shown with laps to list, or for the numbers (built-in charts only). */
    const lapsWidth = () =>
      cfg.lap_table !== false && (lapRows().length > 0 || ctx.actions) ? (lapsOpen ? LAPS_OPEN_W : LAPS_FOLDED_W) : 0;

    /**
     * Chooses a lap or part for every page of the activity (shift-click for
     * a run, cmd/ctrl-click to add); clicking the only one chosen unchooses
     * it. The plots zoom to the choice.
     */
    function chooseLap(key: string, e: MouseEvent) {
      anchor = chooseByClick(ctx, chosen, anchor, lapRows(), key, e, distance());
    }

    function drawLaps() {
      const w = lapsWidth();
      lapsPanel.style.display = w > 0 ? "flex" : "none";
      lapsPanel.style.width = `${w}px`;
      lapsPanel.innerHTML = "";
      if (w === 0) return;
      const head = document.createElement("div");
      Object.assign(head.style, { flex: "none", display: "flex", alignItems: "center" });
      const toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "laps-toggle";
      toggle.title = lapsOpen ? "Fold the laps table" : "Show the laps table";
      toggle.textContent = lapsOpen ? "▾ Laps" : "▸";
      Object.assign(toggle.style, { flex: "1", textAlign: "left", border: "none", background: "none", padding: "3px 4px", fontWeight: "600" });
      toggle.onclick = () => {
        lapsOpen = !lapsOpen;
        render();
      };
      head.appendChild(toggle);
      if (lapsOpen && (chosen.length > 0 || sel)) {
        const clear = document.createElement("button");
        clear.type = "button";
        clear.textContent = "Clear";
        clear.title = "Unchoose the laps, clear the selection and show the whole activity";
        Object.assign(clear.style, { padding: "0 6px", margin: "0 4px", fontSize: "inherit" });
        clear.onclick = () => applyChoice(ctx, [], null);
        head.appendChild(clear);
      }
      lapsPanel.appendChild(head);
      if (!lapsOpen) return;
      lapsList.innerHTML = "";
      lapsPanel.append(lapsList, stats.el);
      const dist = distance();
      const rows = lapRows();
      if (rows.length === 0) {
        const none = document.createElement("p");
        none.className = "muted";
        Object.assign(none.style, { margin: "2px 6px" });
        none.textContent = "No laps.";
        lapsList.appendChild(none);
      }
      for (const r of rows) {
        const row = document.createElement("div");
        row.className = "lap-row";
        row.dataset.key = r.key;
        const metres = coveredMetres(r, dist);
        const len = metres && metres > 0 ? ` · ${distanceText(metres, ctx.units, 2)}` : "";
        row.innerHTML = `<span class="lap-name">${esc(r.label)}</span><span class="lap-len">${duration(r.end_s - r.start_s)}${len}</span>`;
        const on = chosen.some((c) => c.key === r.key);
        Object.assign(row.style, {
          display: "flex",
          justifyContent: "space-between",
          gap: "6px",
          cursor: "pointer",
          padding: r.part ? "3px 4px" : "2px 4px 2px 16px",
          fontWeight: r.part ? "600" : "normal",
          borderLeft: `3px solid ${r.colour ?? "transparent"}`,
          background: on ? "var(--selection)" : r.part ? "color-mix(in srgb, var(--accent) 8%, transparent)" : "transparent",
          userSelect: "none",
        });
        row.dataset.start = String(r.start_s);
        row.dataset.end = String(r.end_s);
        row.onclick = (e) => chooseLap(r.key, e);
        row.onmouseenter = () => ctx.setHoverRange?.({ start_s: r.start_s, end_s: r.end_s });
        row.onmouseleave = () => ctx.setHoverRange?.(null);
        lapsList.appendChild(row);
      }
      markHoveredRow();
    }

    /** The lap or part hovered here or in another list (the map's, the laps table's). */
    let hovLap: SecondsRange | null = null;

    /** Outlines the table's row for the hovered lap or part. */
    function markHoveredRow() {
      lapsPanel.querySelectorAll<HTMLElement>(".lap-row").forEach((row) => {
        const on = hovLap !== null && Number(row.dataset.start) === hovLap.start_s && Number(row.dataset.end) === hovLap.end_s;
        row.classList.toggle("hovered", on);
        row.style.outline = on ? "1px solid var(--accent)" : "";
      });
    }

    /** Lights up the hovered lap or part across the plots. */
    function drawLapHover() {
      const rect = svg.select<SVGRectElement>("rect.lap-hover");
      const range = hovLap ? toX(hovLap) : null;
      if (!range) {
        rect.attr("width", 0);
        return;
      }
      const [x0, x1] = x.range();
      const a = Math.max(x0, x(range[0]));
      const b = Math.min(x1, x(range[1]));
      rect.attr("x", a).attr("width", Math.max(0, b - a));
    }

    /** The seconds of a merge preview the picked part fills, if any. */
    let stretch: [number, number] | null = null;
    /** On a Stack merge's pages, how far the whole merge reaches. */
    let pin: MergeExtent | null = null;
    let x = d3.scaleLinear();
    let panels: { channels: StreamKey[]; top: number; height: number; y: Map<StreamKey, d3.ScaleLinear<number, number>> }[] = [];
    let series = new Map<StreamKey, { x: Float32Array; y: Float32Array; unit?: string | null }>();

    /** A stream's colour: this tile's, else the one set in Settings. */
    const colourOf = (ch: StreamKey) => cfg.colours?.[ch] ?? streamColour(ch);

    /** The distance pace is given per, chosen on the tile or following the sport. */
    const pace = () => paceUnit(cfg.pace_unit, ctx.activity, ctx.units);

    /** A stream's display units; a field's come with its samples. */
    const display = (ch: StreamKey) =>
      paceSpeed(ch) ? paceDisplay(pace()) : streamDisplay(ch, ctx.units, cfg.units === "watts_per_kg", series.get(ch)?.unit);

    /** A stream's value as text, with its unit. */
    const valueText = (ch: StreamKey, v: number) => {
      const disp = display(ch);
      return `${disp.format ? disp.format(v) : d3.format(",.1~f")(disp.scale(v))} ${disp.unit}`;
    };

    /** A y axis domain: pace from the slowest (bottom) to the fastest, ignoring the odd stop or GPS spike. */
    function yDomain(ch: StreamKey, ys: Float32Array): [number, number] {
      const finite = ys.filter(Number.isFinite);
      if (paceSpeed(ch)) {
        const fast = d3.quantile(finite, 0.01) ?? 0;
        const slow = d3.quantile(finite, 0.99) ?? 1;
        const pad = (slow - fast) * 0.05 || 1;
        return [slow + pad, Math.max(0, fast - pad)];
      }
      const [lo, hi] = d3.extent(finite) as [number, number];
      const pad = (hi - lo) * 0.05 || 1;
      // Fields (stance time, oscillation, ...) sit far from zero, so
      // their axes start near their lowest value, like altitude's.
      const fromZero = isChannel(ch) && !["alt", "temp", "grade"].includes(ch);
      return [fromZero ? Math.min(0, lo) : lo - pad, hi + pad];
    }

    /** The x range of the whole activity; on a Stack merge's pages, of the whole merge. */
    function fullExtent(): [number, number] {
      const ends = [...series.values()].flatMap((s) => [s.x[0], s.x[s.x.length - 1]]).filter(Number.isFinite);
      return pinnedDomain(d3.extent(ends) as [number, number], ctx.xAxis === "time" ? pin?.seconds : pin?.metres);
    }

    function prepare(): boolean {
      const streams = pick(results, "streams");
      if (!streams) {
        const err = results.find((r) => r.kind === "error");
        message(el, err && err.kind === "error" ? err.message : "No data for this activity.");
        return false;
      }
      const source = zoomed ?? streams.series;
      series = new Map(
        source.map((s) => [s.channel, { x: s.x, y: smooth(s.x, s.y, cfg.smoothing), unit: s.unit }] as const),
      );
      // Pace from the smoothed speed, so smoothing averages speed, not pace.
      for (const ch of channels(cfg)) {
        const from = paceSpeed(ch);
        const speed = from && series.get(from);
        if (speed) series.set(ch, { x: speed.x, y: toPace(speed.y, pace()) });
      }
      const groups = (cfg.layout === "combined" ? [channels(cfg)] : cfg.panels)
        .map((g) => g.filter((c) => series.has(c)))
        .filter((g) => g.length > 0);
      if (groups.length === 0) {
        message(el, "This activity has none of the chosen channels.");
        return false;
      }
      x = d3.scaleLinear().domain(zoom ?? fullExtent()).range([MARGIN.left, width - MARGIN.right]);
      const plotHeight = height - MARGIN.top - MARGIN.bottom - PANEL_GAP * (groups.length - 1);
      const each = Math.max(30, plotHeight / groups.length);
      panels = groups.map((g, i) => {
        const top = MARGIN.top + i * (each + PANEL_GAP);
        const y = new Map(g.map((c) => [c, d3.scaleLinear().domain(yDomain(c, series.get(c)!.y)).range([top + each, top])] as const));
        return { channels: g, top, height: each, y };
      });
      return true;
    }

    function drawCanvas() {
      const dpr = window.devicePixelRatio || 1;
      canvas.width = width * dpr;
      canvas.height = height * dpr;
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      const c2 = canvas.getContext("2d");
      if (!c2) return;
      c2.setTransform(dpr, 0, 0, dpr, 0, 0);
      c2.clearRect(0, 0, width, height);
      const [x0, x1] = x.range();

      // Lap bands: every other lap lightly shaded, placed by the distance
      // covered on the distance axis.
      const { laps } = lapsData();
      c2.fillStyle = cssVar("--grid", "rgba(0,0,0,0.06)");
      laps.forEach((lap, i) => {
        if (i % 2 === 0) return;
        const range = toX(lap);
        if (!range) return;
        const a = Math.max(x0, x(range[0]));
        const b = Math.min(x1, x(range[1]));
        if (b > a) c2.fillRect(a, MARGIN.top, b - a, height - MARGIN.top - MARGIN.bottom);
      });

      for (const p of panels) {
        // Zone shading behind the first HR, power or speed channel of the panel.
        const zc = p.channels.find((c) => zoneKindOf(c) !== null);
        if (cfg.shade_zones && zc) {
          const kind = zoneKindOf(zc);
          const zr = results.filter((r) => r.kind === "zones").find((r) => r.kind === "zones" && r.sets[0]?.kind === kind);
          if (zr && zr.kind === "zones" && zr.sets.length > 0) {
            const set = zr.sets[zr.sets.length - 1];
            const bounds = zr.bound_values[zr.sets.length - 1];
            const y = p.y.get(zc)!;
            const [d0, d1] = d3.extent(y.domain()) as [number, number];
            const clamp = (v: number) => y(Math.max(d0, Math.min(v, d1)));
            if (bounds) {
              zoneBands(set, bounds).forEach((speedBand, i) => {
                // Pace zones are bounded by speeds; a pace axis needs them as paces.
                const band = paceSpeed(zc) ? paceRange(speedBand, pace()) : speedBand;
                const top = Math.min(clamp(band.from), clamp(band.to));
                const bottom = Math.max(clamp(band.from), clamp(band.to));
                if (bottom <= top) return;
                c2.globalAlpha = 0.18;
                c2.fillStyle = ZONE_COLOURS[i % ZONE_COLOURS.length];
                c2.fillRect(x0, top, x1 - x0, bottom - top);
                c2.globalAlpha = 1;
              });
            }
          }
        }
        for (const ch of p.channels) {
          const s = series.get(ch)!;
          const y = p.y.get(ch)!;
          const clipTo = (a: number, b: number) => {
            c2.beginPath();
            c2.rect(a, p.top, b - a, p.height);
            c2.clip();
          };
          const trace = (alpha: number, lineWidth: number) => {
            c2.globalAlpha = alpha;
            c2.lineWidth = lineWidth;
            c2.beginPath();
            let pen = false;
            for (let i = 0; i < s.x.length; i++) {
              const v = s.y[i];
              if (!Number.isFinite(v)) {
                pen = false;
                continue;
              }
              const px = x(s.x[i]);
              const py = y(v);
              if (pen) c2.lineTo(px, py);
              else c2.moveTo(px, py);
              pen = true;
            }
            c2.stroke();
          };
          c2.strokeStyle = colourOf(ch);
          c2.save();
          clipTo(x0, x1);
          // The stretch is in seconds, so only the time axis shows it.
          const range = stretch && ctx.xAxis === "time" ? stretch : null;
          if (range) {
            trace(DIM, LINE_WIDTH);
            clipTo(Math.max(x0, x(range[0])), Math.min(x1, x(range[1])));
            trace(1, BRIGHT_WIDTH);
          } else {
            trace(1, LINE_WIDTH);
          }
          c2.restore();
        }
      }
    }

    function drawAxes() {
      svg.attr("width", width).attr("height", height);
      svg.selectAll("*").remove();
      for (const p of panels) {
        p.channels.slice(0, 2).forEach((ch, i) => {
          const y = p.y.get(ch)!;
          const disp = display(ch);
          const axis = (i === 0 ? d3.axisLeft(y) : d3.axisRight(y))
            .ticks(Math.max(2, Math.floor(p.height / 28)))
            .tickFormat((v) => (disp.format ? disp.format(Number(v)) : d3.format("~r")(Number(disp.scale(Number(v)).toPrecision(3)))));
          svg
            .append("g")
            .attr("transform", `translate(${i === 0 ? MARGIN.left : width - MARGIN.right},0)`)
            .call(axis)
            .append("text")
            .attr("x", i === 0 ? 4 : -4)
            .attr("y", p.top + 9)
            .attr("text-anchor", i === 0 ? "start" : "end")
            .attr("fill", colourOf(ch))
            .text(disp.unit ? `${streamLabel(ch)} (${disp.unit})` : streamLabel(ch));
        });
      }
      const partsH = lapsData().parts.length > 0 ? PARTS_H : 0;
      svg
        .append("g")
        .attr("transform", `translate(0,${height - MARGIN.bottom + partsH})`)
        .call(d3.axisBottom(x).ticks(Math.max(2, Math.floor(width / 90))).tickFormat((v) => formatX(Number(v), ctx.xAxis, ctx.units)));
      drawParts();
      svg.append("rect").attr("class", "selection").attr("fill", "var(--selection)").attr("y", MARGIN.top).attr("height", height - MARGIN.top - MARGIN.bottom);
      svg
        .append("rect")
        .attr("class", "lap-hover")
        .attr("fill", "var(--accent)")
        .attr("opacity", 0.16)
        .attr("y", MARGIN.top)
        .attr("height", height - MARGIN.top - MARGIN.bottom)
        .attr("width", 0)
        .style("pointer-events", "none");
      svg.append("g").attr("class", "marks").style("pointer-events", "none");
      svg.append("line").attr("class", "hover").attr("stroke", "var(--hover-line)").attr("y1", MARGIN.top).attr("y2", height - MARGIN.bottom).style("display", "none");
      svg
        .append("rect")
        .attr("class", "overlay")
        .attr("x", MARGIN.left)
        .attr("y", MARGIN.top)
        .attr("width", Math.max(0, width - MARGIN.left - MARGIN.right))
        .attr("height", Math.max(0, height - MARGIN.top - MARGIN.bottom))
        .attr("fill", "transparent")
        .style("cursor", "crosshair")
        .on("pointermove", (e: PointerEvent) => {
          const v = x.invert(d3.pointer(e)[0]);
          if (drag !== null) {
            dragNow = v;
            drawSelection(sel);
          }
          ctx.setHover(v);
        })
        .on("pointerdown", (e: PointerEvent) => {
          drag = x.invert(d3.pointer(e)[0]);
          dragNow = drag;
          (e.target as Element).setPointerCapture?.(e.pointerId);
        })
        .on("pointerup", () => {
          if (drag !== null && dragNow !== null && Math.abs(x(dragNow) - x(drag)) > 3) {
            // A brushed range is selected and zoomed to, as a chosen lap is.
            const range: [number, number] = [Math.min(drag, dragNow), Math.max(drag, dragNow)];
            ctx.setSelection(range);
            if (ctx.setZoom) ctx.setZoom(padRange(range));
            else zoomTo(padRange(range));
          } else if (sel || chosen.length > 0) {
            // A click clears the selection and zooms back out, as Escape does.
            applyChoice(ctx, [], null);
          }
          drag = null;
          dragNow = null;
        })
        .on("pointerleave", () => ctx.setHover(null))
        .on("dblclick", () => {
          zoom = null;
          zoomed = null;
          render();
          ctx.setZoom?.(null);
        })
        .on("wheel", (e: WheelEvent) => {
          e.preventDefault();
          const [d0, d1] = x.domain();
          const at = x.invert(d3.pointer(e)[0]);
          const k = e.deltaY > 0 ? 1.25 : 0.8;
          const full = fullExtent();
          let next: [number, number] = [at - (at - d0) * k, at + (d1 - at) * k];
          if (next[1] - next[0] >= (full[1] - full[0]) * 0.98) {
            zoom = null;
            zoomed = null;
          } else {
            next = [Math.max(next[0], full[0]), Math.min(next[1], full[1])];
            zoom = next;
            clearTimeout(refetch);
            refetch = setTimeout(() => fetchWindow(next), 250);
          }
          render();
        });
      drawSelection(sel);
      drawLapHover();
      drawHover(hov);
      drawMarks(marks);
    }

    /** A group's parts as bars along the x axis, in their sports' colours. */
    function drawParts() {
      const { parts } = lapsData();
      if (parts.length === 0) return;
      const [x0, x1] = x.range();
      const top = height - MARGIN.bottom + 2;
      const g = svg.append("g").attr("class", "parts");
      for (const p of parts) {
        const range = toX(p);
        if (!range) continue;
        const a = Math.max(x0, x(range[0]));
        const b = Math.min(x1, x(range[1]));
        if (b - a < 1) continue;
        const bar = g
          .append("g")
          .attr("class", "part")
          .style("cursor", "pointer")
          .on("click", (e: MouseEvent) => chooseLap(`part:${p.idx}`, e))
          .on("mouseenter", () => ctx.setHoverRange?.({ start_s: p.start_s, end_s: p.end_s }))
          .on("mouseleave", () => ctx.setHoverRange?.(null));
        bar
          .append("rect")
          .attr("x", a)
          .attr("y", top)
          .attr("width", b - a)
          .attr("height", PARTS_H - 4)
          .attr("rx", 2)
          .attr("fill", p.sport ? SPORT_COLOURS[p.sport] : "var(--muted)")
          .attr("opacity", chosen.length > 0 && !chosen.some((c) => c.key === `part:${p.idx}`) ? 0.45 : 0.9);
        if (b - a > 36) {
          bar
            .append("text")
            .attr("x", a + 3)
            .attr("y", top + PARTS_H - 7)
            .attr("font-size", 9)
            .attr("fill", "white")
            .style("pointer-events", "none")
            .text(p.name);
        }
        bar.append("title").text(`${p.name} · ${duration(p.end_s - p.start_s)}`);
      }
    }

    /** Shows a zoom window, then fetches it at full resolution. */
    function zoomTo(w: [number, number] | null) {
      zoom = w;
      zoomed = null;
      render();
      if (w) fetchWindow(w);
    }

    async function fetchWindow(w: [number, number]) {
      if (!ctx.activity) return;
      const [r] = await ctx.fetch([streamsRequest(cfg, ctx, w)]);
      if (r?.kind === "streams" && zoom === w) {
        zoomed = r.series;
        render();
      }
    }

    let sel: [number, number] | null = null;
    let hov: number | null = null;
    let marks: number[] = [];

    /** Every pass of the map's cursor: a dashed line, its time or distance, and a dot on each channel. */
    function drawMarks(xs: number[]) {
      const g = svg.select<SVGGElement>("g.marks");
      g.selectAll("*").remove();
      const [d0, d1] = x.domain();
      for (const m of xs.length > 1 ? xs : []) {
        if (m < d0 || m > d1) continue;
        const px = x(m);
        g.append("line")
          .attr("x1", px)
          .attr("x2", px)
          .attr("y1", MARGIN.top)
          .attr("y2", height - MARGIN.bottom)
          .attr("stroke", "var(--hover-line)")
          .attr("stroke-dasharray", "3 3");
        g.append("text")
          .attr("x", px + 3)
          .attr("y", height - MARGIN.bottom - 4)
          .text(formatX(m, ctx.xAxis, ctx.units));
        for (const p of panels) {
          for (const ch of p.channels) {
            const s = series.get(ch)!;
            const v = s.y[nearestIndex(s.x, m)];
            if (!Number.isFinite(v)) continue;
            g.append("circle").attr("cx", px).attr("cy", p.y.get(ch)!(v)).attr("r", 3.5).attr("fill", colourOf(ch)).attr("stroke", "var(--panel)");
          }
        }
      }
    }

    function drawSelection(s: [number, number] | null) {
      const rect = svg.select<SVGRectElement>("rect.selection");
      const live = drag !== null && dragNow !== null ? ([Math.min(drag, dragNow), Math.max(drag, dragNow)] as [number, number]) : s;
      if (!live) {
        rect.attr("width", 0);
        return;
      }
      const [a, b] = [Math.max(x(live[0]), MARGIN.left), Math.min(x(live[1]), width - MARGIN.right)];
      rect.attr("x", a).attr("width", Math.max(0, b - a));
    }

    function drawHover(h: number | null) {
      const line = svg.select<SVGLineElement>("line.hover");
      if (h === null || h < x.domain()[0] || h > x.domain()[1]) {
        line.style("display", "none");
        tooltip.style.display = "none";
        return;
      }
      const px = x(h);
      line.style("display", null).attr("x1", px).attr("x2", px);
      const rows = panels.flatMap((p) =>
        p.channels.map((ch) => {
          const s = series.get(ch)!;
          const v = s.y[nearestIndex(s.x, h)];
          return `<span style="color:${colourOf(ch)}">${esc(streamLabel(ch))}</span> ${Number.isFinite(v) ? esc(valueText(ch, v)) : "–"}`;
        }),
      );
      tooltip.innerHTML = `<b>${formatX(h, ctx.xAxis, ctx.units)}</b><br>${rows.join("<br>")}`;
      tooltip.style.display = "block";
      tooltip.style.left = `${plotsLeft + Math.min(px + 10, width - 160)}px`;
      tooltip.style.top = `${MARGIN.top + 4}px`;
    }

    function render() {
      const k = currentFontScale();
      const partsH = lapsData().parts.length > 0 ? PARTS_H : 0;
      MARGIN = { left: BASE_MARGIN.left * k, right: BASE_MARGIN.right * k, top: BASE_MARGIN.top, bottom: BASE_MARGIN.bottom * k + partsH };
      // The laps table sits left of the plots, which move over for it.
      plotsLeft = lapsWidth();
      width = fullWidth - plotsLeft;
      canvas.style.left = `${plotsLeft}px`;
      svg.style("left", `${plotsLeft}px`);
      drawLaps();
      // Nothing sensible fits; wait for a real size from resize().
      if (width < MARGIN.left + MARGIN.right + 20 || height < MARGIN.top + MARGIN.bottom + 20) return;
      if (!prepare()) return;
      if (!el.contains(canvas)) {
        el.innerHTML = "";
        el.append(canvas, svg.node()!, tooltip, lapsPanel);
      }
      drawCanvas();
      drawAxes();
    }

    const subs: Unsubscriber[] = [
      ctx.hover.subscribe((h) => {
        hov = h;
        drawHover(h);
      }),
      ctx.selection.subscribe((s) => {
        // The table's Clear shows while there is a selection.
        const toggled = (sel === null) !== (s === null);
        sel = s;
        drawSelection(s);
        if (toggled) drawLaps();
      }),
    ];
    if (ctx.chosen) {
      // Laps chosen here or in another list (the map's, the laps table's).
      subs.push(
        ctx.chosen.subscribe((c) => {
          chosen = c;
          if (!c.some((r) => r.key === anchor)) anchor = c.at(-1)?.key ?? null;
          drawLaps();
          if (panels.length > 0 && lapsData().parts.length > 0) drawAxes();
        }),
      );
    }
    if (ctx.hoverRange) {
      subs.push(
        ctx.hoverRange.subscribe((r) => {
          hovLap = r;
          drawLapHover();
          markHoveredRow();
        }),
      );
    }
    if (ctx.hoverMarks) {
      subs.push(
        ctx.hoverMarks.subscribe((xs) => {
          marks = xs;
          drawMarks(xs);
        }),
      );
    }
    subs.push(
      mergeFieldHighlights.subscribe((h) => {
        stretch = h && ctx.activity && h.previewId === ctx.activity.id ? (h.stretch ?? null) : null;
        if (panels.length > 0) drawCanvas();
      }),
      mergeExtent.subscribe((e) => {
        pin = mergeExtentFor(e, ctx.activity?.id);
        if (panels.length > 0) render();
      }),
    );
    if (ctx.zoom) {
      subs.push(
        ctx.zoom.subscribe((z) => {
          if (z === sharedZoom) return;
          sharedZoom = z;
          zoomTo(z);
        }),
      );
    }
    render();

    return {
      update(next: DataResult[], nextConfig: SeriesConfig) {
        results = next;
        cfg = nextConfig;
        zoomTo(sharedZoom);
      },
      resize(w, h) {
        fullWidth = w;
        height = h;
        render();
      },
      destroy() {
        clearTimeout(refetch);
        stats.destroy();
        subs.forEach((u) => u());
        el.innerHTML = "";
      },
    };
  },
};
