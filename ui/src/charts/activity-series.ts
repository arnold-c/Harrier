// Activity plots: channels and fields (any stream the file had, such as
// running dynamics or Connect IQ data) stacked in panels or combined in
// one, sharing the x axis (time or distance), with lap bands, zone shading,
// a shared crosshair, brushing and wheel zoom that re-requests the visible
// window at full resolution. Lines are drawn on canvas; axes and overlays
// are SVG. On a merge preview with a part picked out, that part's streams
// (or, on the time axis, its stretch) are drawn strongly and the rest
// faded.

import * as d3 from "d3";
import type { Unsubscriber } from "svelte/store";
import type { DataRequest, PowerUnits, StreamKey } from "../api/bindings";
import type { DecodedSeries } from "../api/raw";
import { mergeFieldHighlights } from "../app/review";
import type { MergeEmphasis } from "../lib/merge";
import type { ChartContext, ChartType, DataResult } from "./types";
import {
  ZONE_COLOURS,
  cssVar,
  esc,
  formatX,
  isChannel,
  message,
  nearestIndex,
  pick,
  smooth,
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
};

const BASE_MARGIN = { left: 48, right: 48, top: 6, bottom: 22 };
const PANEL_GAP = 8;
/** Opacity and line width of streams from other merge parts, and of the picked part's. */
const FAINT = 0.25;
const STRONG_WIDTH = 2;

function channels(c: SeriesConfig): StreamKey[] {
  return [...new Set(c.panels.flat())];
}

function streamsRequest(c: SeriesConfig, ctx: ChartContext, window?: [number, number]): DataRequest {
  return {
    kind: "streams",
    activity: ctx.activity!.id,
    channels: channels(c),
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
      smoothing: { type: "integer", title: "Smoothing (s)", enum: [0, 5, 30] },
      shade_zones: { type: "boolean", title: "Shade zones" },
      units: { type: "string", title: "Power", enum: ["watts", "watts_per_kg"], enumTitles: ["W", "W/kg"] },
    },
  },
  defaultConfig: {
    panels: [["hr"], ["power"], ["speed"], ["alt"]],
    layout: "stacked",
    smoothing: 0,
    shade_zones: true,
    units: "watts",
  },

  requests(config, ctx) {
    if (!ctx.activity) return [];
    const reqs: DataRequest[] = [streamsRequest(config, ctx), { kind: "laps", activity: ctx.activity.id }];
    if (config.shade_zones) {
      for (const c of channels(config)) {
        const kind = zoneKindOf(c);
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
    let width = el.clientWidth || 600;
    let height = el.clientHeight || 300;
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

    /** What of a merge preview comes from the part picked out in the merge view, if any. */
    let emphasis: MergeEmphasis | null = null;
    let x = d3.scaleLinear();
    let panels: { channels: StreamKey[]; top: number; height: number; y: Map<StreamKey, d3.ScaleLinear<number, number>> }[] = [];
    let series = new Map<StreamKey, { x: Float32Array; y: Float32Array; unit?: string | null }>();

    /** A stream's display units; a field's come with its samples. */
    const display = (ch: StreamKey) => streamDisplay(ch, ctx.units, cfg.units === "watts_per_kg", series.get(ch)?.unit);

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
      const groups = (cfg.layout === "combined" ? [channels(cfg)] : cfg.panels)
        .map((g) => g.filter((c) => series.has(c)))
        .filter((g) => g.length > 0);
      if (groups.length === 0) {
        message(el, "This activity has none of the chosen channels.");
        return false;
      }
      const all = [...series.values()];
      const extent = d3.extent(all.flatMap((s) => [s.x[0], s.x[s.x.length - 1]]).filter(Number.isFinite)) as [number, number];
      x = d3.scaleLinear().domain(zoom ?? extent).range([MARGIN.left, width - MARGIN.right]);
      const plotHeight = height - MARGIN.top - MARGIN.bottom - PANEL_GAP * (groups.length - 1);
      const each = Math.max(30, plotHeight / groups.length);
      panels = groups.map((g, i) => {
        const top = MARGIN.top + i * (each + PANEL_GAP);
        const y = new Map(
          g.map((c) => {
            const s = series.get(c)!;
            const [lo, hi] = d3.extent(s.y.filter(Number.isFinite)) as [number, number];
            const pad = (hi - lo) * 0.05 || 1;
            // Fields (stance time, oscillation, ...) sit far from zero, so
            // their axes start near their lowest value, like altitude's.
            const fromZero = isChannel(c) && !["alt", "temp", "grade"].includes(c);
            const domain: [number, number] = [fromZero ? Math.min(0, lo) : lo - pad, hi + pad];
            return [c, d3.scaleLinear().domain(domain).range([top + each, top])] as const;
          }),
        );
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

      // Lap bands: every other lap lightly shaded. Laps are in seconds, so
      // they are only drawn on the time axis.
      const laps = ctx.xAxis === "time" ? (pick(results, "laps")?.laps ?? []) : [];
      c2.fillStyle = cssVar("--grid", "rgba(0,0,0,0.06)");
      laps.forEach((lap, i) => {
        if (i % 2 === 0) return;
        const a = Math.max(x0, x(lap.start_s));
        const b = Math.min(x1, x(lap.end_s));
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
            if (bounds) {
              zoneBands(set, bounds).forEach((band, i) => {
                const top = y(Math.min(band.to, y.domain()[1]));
                const bottom = y(Math.max(band.from, y.domain()[0]));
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
          c2.strokeStyle = streamColour(ch);
          c2.save();
          clipTo(x0, x1);
          // A picked-out merge part: its stretch (Extend, time axis only, as
          // the stretch is in seconds) or its streams (Stack) strongly.
          const range = emphasis?.range && ctx.xAxis === "time" ? emphasis.range : null;
          const own = !emphasis?.streams || emphasis.streams.includes(ch);
          if (range) {
            trace(FAINT, 1.2);
            clipTo(Math.max(x0, x(range[0])), Math.min(x1, x(range[1])));
            trace(1, STRONG_WIDTH);
          } else {
            trace(own ? 1 : FAINT, emphasis && own ? STRONG_WIDTH : 1.2);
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
            .tickFormat((v) => d3.format("~r")(Number(disp.scale(Number(v)).toPrecision(3))));
          svg
            .append("g")
            .attr("transform", `translate(${i === 0 ? MARGIN.left : width - MARGIN.right},0)`)
            .call(axis)
            .append("text")
            .attr("x", i === 0 ? 4 : -4)
            .attr("y", p.top + 9)
            .attr("text-anchor", i === 0 ? "start" : "end")
            .attr("fill", streamColour(ch))
            .text(disp.unit ? `${streamLabel(ch)} (${disp.unit})` : streamLabel(ch));
        });
      }
      svg
        .append("g")
        .attr("transform", `translate(0,${height - MARGIN.bottom})`)
        .call(d3.axisBottom(x).ticks(Math.max(2, Math.floor(width / 90))).tickFormat((v) => formatX(Number(v), ctx.xAxis, ctx.units)));
      svg.append("rect").attr("class", "selection").attr("fill", "var(--selection)").attr("y", MARGIN.top).attr("height", height - MARGIN.top - MARGIN.bottom);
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
            ctx.setSelection([Math.min(drag, dragNow), Math.max(drag, dragNow)]);
          } else {
            ctx.setSelection(null);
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
          const full = d3.extent([...series.values()].flatMap((s) => [s.x[0], s.x[s.x.length - 1]])) as [number, number];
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
      drawHover(hov);
      drawMarks(marks);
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
            g.append("circle").attr("cx", px).attr("cy", p.y.get(ch)!(v)).attr("r", 3.5).attr("fill", streamColour(ch)).attr("stroke", "var(--panel)");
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
          const disp = display(ch);
          return `<span style="color:${streamColour(ch)}">${esc(streamLabel(ch))}</span> ${
            Number.isFinite(v) ? `${d3.format(",.1~f")(disp.scale(v))} ${esc(disp.unit)}` : "–"
          }`;
        }),
      );
      tooltip.innerHTML = `<b>${formatX(h, ctx.xAxis, ctx.units)}</b><br>${rows.join("<br>")}`;
      tooltip.style.display = "block";
      tooltip.style.left = `${Math.min(px + 10, width - 160)}px`;
      tooltip.style.top = `${MARGIN.top + 4}px`;
    }

    function render() {
      const k = currentFontScale();
      MARGIN = { left: BASE_MARGIN.left * k, right: BASE_MARGIN.right * k, top: BASE_MARGIN.top, bottom: BASE_MARGIN.bottom * k };
      // Nothing sensible fits; wait for a real size from resize().
      if (width < MARGIN.left + MARGIN.right + 20 || height < MARGIN.top + MARGIN.bottom + 20) return;
      if (!prepare()) return;
      if (!el.contains(canvas)) {
        el.innerHTML = "";
        el.append(canvas, svg.node()!, tooltip);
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
        sel = s;
        drawSelection(s);
      }),
    ];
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
        emphasis = h && ctx.activity && h.previewId === ctx.activity.id ? (h.emphasis ?? null) : null;
        if (panels.length > 0) drawCanvas();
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
        width = w;
        height = h;
        render();
      },
      destroy() {
        clearTimeout(refetch);
        subs.forEach((u) => u());
        el.innerHTML = "";
      },
    };
  },
};
