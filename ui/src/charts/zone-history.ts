// Active training zones & selected threshold over time.
// Draws shaded horizontal zone bands across the time axis that step whenever
// either the zone set or the active threshold (CP/FTP, LTHR, threshold pace)
// changes, overlaid with the selected active threshold line.

import * as d3 from "d3";
import type { DataRequest, Sport, ZoneHistorySegment, ZoneKind } from "../api/bindings";
import { parseDate } from "../lib/format";
import { PACE_UNITS, scopePaceUnit } from "../lib/pace";
import type { ChartType, DataResult } from "./types";
import {
  ZONE_COLOURS,
  attachTimeInteraction,
  channelDisplay,
  drawAnnotations,
  esc,
  errors,
  frame,
  message,
  pick,
  plotClip,
  zoneRange,
  zoomAfterUpdate,
} from "./util";

type ZoneHistoryConfig = {
  zone_kind: ZoneKind;
  sport: Sport;
  show_threshold: boolean;
  show_annotations: boolean;
};

type ParsedSeg = ZoneHistorySegment & { d0: Date; d1: Date; ms0: number; ms1: number };

export const zoneHistory: ChartType<ZoneHistoryConfig> = {
  id: "zone-history",
  name: "Active zones & threshold over time",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      zone_kind: {
        type: "string",
        title: "Zone type",
        enum: ["power", "hr", "pace"],
        enumTitles: ["Power", "Heart rate", "Pace"],
      },
      sport: {
        type: "string",
        title: "Sport",
        enum: ["bike", "run", "swim", "row", "ski"],
      },
      show_threshold: { type: "boolean", title: "Overlay active threshold (CP / LTHR / pace)" },
      show_annotations: { type: "boolean", title: "Show events and notes" },
    },
  },
  defaultConfig: {
    zone_kind: "power",
    sport: "bike",
    show_threshold: true,
    show_annotations: true,
  },
  requests(c, ctx) {
    if (!ctx.range) return [];
    const reqs: DataRequest[] = [
      {
        kind: "zone-history",
        sport: c.sport,
        zone_kind: c.zone_kind,
        from: ctx.range.from,
        to: ctx.range.to,
      },
    ];
    if (c.show_annotations) {
      reqs.push({ kind: "annotations", from: ctx.range.from, to: ctx.range.to });
    }
    return reqs;
  },
  mount(el, data, config, ctx) {
    const state = {
      data,
      config,
      width: el.clientWidth || 540,
      height: el.clientHeight || 260,
      zoom: null as [Date, Date] | null,
    };

    const setZoom = (z: [Date, Date] | null) => {
      state.zoom = z;
      draw();
    };

    const draw = () => {
      const res = pick(state.data, "zone-history");
      const rawSegs: ZoneHistorySegment[] = res?.segments ?? [];
      if (rawSegs.length === 0) {
        return message(
          el,
          errors(state.data)[0] ??
            `No active ${state.config.zone_kind} zones or thresholds for ${state.config.sport} in this range.`,
        );
      }

      const segs: ParsedSeg[] = rawSegs.map((s) => {
        const d0 = parseDate(s.from);
        const d1 = parseDate(s.to);
        return { ...s, d0, d1, ms0: d0.getTime(), ms1: d1.getTime() };
      });

      const { svg, g, margin } = frame(el, { top: 22, right: 56, bottom: 26, left: 54 });
      const w = Math.max(120, state.width - margin.left - margin.right);
      const h = Math.max(80, state.height - margin.top - margin.bottom);
      svg.attr("width", state.width).attr("height", state.height);

      const isAllTime = ctx.range?.from === "2000-01-01";
      const baseDomain: [Date, Date] =
        isAllTime || !ctx.range
          ? [segs[0].d0, segs[segs.length - 1].d1]
          : [parseDate(ctx.range.from), parseDate(ctx.range.to)];
      const x = d3
        .scaleTime()
        .domain(state.zoom ?? baseDomain)
        .range([0, w]);
      const [xMinMs, xMaxMs] = x.domain().map((d) => d.getTime());

      const visSegs = segs.filter((s) => s.ms1 >= xMinMs && s.ms0 <= xMaxMs);
      const refSegs = visSegs.length > 0 ? visSegs : segs;

      const allVals: number[] = [];
      for (const s of refSegs) {
        for (const b of s.bounds) if (b > 0) allVals.push(b);
        if (s.threshold_value !== null && s.threshold_value > 0) allVals.push(s.threshold_value);
      }
      const maxVal = d3.max(allVals) ?? 100;
      const minPos = d3.min(allVals) ?? 0;
      const yTop = maxVal * 1.25;
      const yBottom = state.config.zone_kind === "power" ? 0 : Math.max(0, minPos * 0.75);
      const y = d3.scaleLinear().domain([yBottom, yTop]).nice().range([h, 0]);

      const units = ctx.unitsFor(state.config.sport);
      const disp =
        state.config.zone_kind === "power"
          ? channelDisplay("power", units)
          : state.config.zone_kind === "hr"
            ? channelDisplay("hr", units)
            : channelDisplay("speed", units);

      const fmtVal = (v: number): string => {
        if (state.config.zone_kind === "pace") {
          if (v <= 0) return "–";
          const unit = PACE_UNITS[scopePaceUnit(state.config.sport, null, units)];
          const per = Math.round(unit.metres / v);
          return `${Math.floor(per / 60)}:${String(per % 60).padStart(2, "0")} ${unit.label.replace(/^min/, "")}`;
        }
        return `${Math.round(disp.scale(v))} ${disp.unit}`;
      };

      g.append("g")
        .attr("class", "grid")
        .call(d3.axisLeft(y).tickSize(-w).tickFormat(() => ""));
      g.append("g")
        .attr("transform", `translate(0,${h})`)
        .call(d3.axisBottom(x).ticks(Math.max(2, w / 90)));
      g.append("g").call(d3.axisLeft(y).ticks(5).tickFormat((v) => fmtVal(Number(v))));

      const clipId = plotClip(svg, w, h);
      const body = g.append("g").attr("clip-path", `url(#${clipId})`);

      // Draw shaded zone bands for each piecewise-constant segment.
      for (const s of refSegs) {
        const x0 = Math.max(0, x(s.d0));
        const x1 = Math.min(w, x(s.d1));
        if (x1 <= x0 || s.bounds.length === 0) continue;
        for (let i = 0; i < s.bounds.length; i++) {
          const lo = Math.max(y.domain()[0], s.bounds[i]);
          const hi = i + 1 < s.bounds.length ? s.bounds[i + 1] : y.domain()[1];
          if (hi <= lo) continue;
          const colour = ZONE_COLOURS[i % ZONE_COLOURS.length];
          body
            .append("rect")
            .attr("class", "zone-band")
            .attr("x", x0)
            .attr("width", Math.max(1, x1 - x0))
            .attr("y", y(hi))
            .attr("height", Math.max(0, y(lo) - y(hi)))
            .attr("fill", colour)
            .attr("fill-opacity", 0.38)
            .attr("stroke", colour)
            .attr("stroke-opacity", 0.35)
            .attr("stroke-width", 0.5);
        }
      }

      // Zone name labels along the right edge for the latest visible segment.
      const lastSeg = refSegs[refSegs.length - 1];
      if (lastSeg.bounds.length > 0) {
        for (let i = 0; i < lastSeg.bounds.length; i++) {
          const lo = Math.max(y.domain()[0], lastSeg.bounds[i]);
          const hi = i + 1 < lastSeg.bounds.length ? lastSeg.bounds[i + 1] : y.domain()[1];
          if (hi <= lo) continue;
          const midY = 0.5 * (y(lo) + y(hi));
          g.append("text")
            .attr("x", w + 5)
            .attr("y", midY + 3)
            .attr("font-size", 10)
            .attr("fill", "var(--muted)")
            .text(lastSeg.zone_names[i] ?? `Z${i + 1}`);
        }
      }

      // Overlay active threshold step line (selected CP/FTP, LTHR, or threshold pace).
      if (state.config.show_threshold) {
        const stepPts: { d: Date; v: number }[] = [];
        for (const s of refSegs) {
          if (s.threshold_value === null) continue;
          stepPts.push({ d: s.d0, v: s.threshold_value });
          stepPts.push({ d: s.d1, v: s.threshold_value });
        }
        if (stepPts.length >= 2) {
          body
            .append("path")
            .datum(stepPts)
            .attr("class", "active-threshold-line")
            .attr("fill", "none")
            .attr("stroke", "var(--fg)")
            .attr("stroke-width", 2.2)
            .attr(
              "d",
              d3
                .line<{ d: Date; v: number }>()
                .x((p) => x(p.d))
                .y((p) => y(p.v)),
            );
        }
      }

      const headerLabel = [
        `${state.config.sport} ${state.config.zone_kind} zones`,
        lastSeg.threshold_value !== null && lastSeg.threshold_label
          ? `active ${lastSeg.threshold_label}: ${fmtVal(lastSeg.threshold_value)}`
          : null,
      ]
        .filter(Boolean)
        .join(" · ");
      g.append("text").attr("x", 4).attr("y", -6).attr("font-size", 11).text(headerLabel);

      if (state.config.show_annotations) {
        drawAnnotations(body, x, h, pick(state.data, "annotations"));
      }

      attachTimeInteraction({
        el,
        g,
        margin,
        w,
        h,
        x,
        zoomed: state.zoom !== null,
        onZoom: setZoom,
        tooltip(date, xPx) {
          const ms = date.getTime();
          const seg =
            refSegs.find((s) => ms >= s.ms0 && ms <= s.ms1) ??
            refSegs.reduce((a, b) =>
              Math.abs(b.ms0 - ms) < Math.abs(a.ms0 - ms) ? b : a,
            );
          if (!seg) return null;
          const dateStr = date.toISOString().slice(0, 10);
          const lines = [`<div style="font-weight:600;margin-bottom:3px">${esc(dateStr)}</div>`];
          if (seg.threshold_value !== null && seg.threshold_label) {
            lines.push(
              `<div style="margin-bottom:3px">Active ${esc(seg.threshold_label)}: <b>${esc(fmtVal(seg.threshold_value))}</b></div>`,
            );
          }
          for (let i = seg.bounds.length - 1; i >= 0; i--) {
            const fromV = seg.bounds[i];
            const toV = seg.bounds[i + 1] ?? Infinity;
            const col = ZONE_COLOURS[i % ZONE_COLOURS.length];
            const name = seg.zone_names[i] ?? `Z${i + 1}`;
            lines.push(
              `<div><span style="display:inline-block;width:8px;height:8px;border-radius:2px;background:${col};margin-right:5px"></span>${esc(name)}: <b>${esc(zoneRange(state.config.zone_kind, { from: fromV, to: toV }, ctx.unitsFor(state.config.sport), scopePaceUnit(state.config.sport, null, ctx.unitsFor(state.config.sport))))}</b></div>`,
            );
          }
          const markers =
            state.config.show_threshold && seg.threshold_value !== null
              ? [{ cy: y(seg.threshold_value), colour: "var(--fg)" }]
              : [];
          return { xPx, markers, html: lines.join("") };
        },
      });
    };

    draw();
    return {
      update(d: DataResult[], c: ZoneHistoryConfig) {
        state.zoom = zoomAfterUpdate(state.zoom, state.config, c);
        state.data = d;
        state.config = c;
        draw();
      },
      resize(w: number, h: number) {
        state.width = w;
        state.height = h;
        draw();
      },
      destroy() {
        el.innerHTML = "";
      },
    };
  },
};
