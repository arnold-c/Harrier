// Rolling Kalman-smoothed CP / W′ / Pmax history chart.
// Computes weekly trailing-window eCP estimates and smooths them through a
// Student-t / censored Kalman filter + RTS smoother so multi-year CP evolution
// stays accurate without Frankenstein all-time fits or saved thresholds.

import * as d3 from "d3";
import type { DataRequest, KalmanCpPoint, Sport } from "../api/bindings";
import { parseDate } from "../lib/format";
import type { ChartType, DataResult } from "./types";
import { drawAnnotations, errors, frame, message, pick } from "./util";

const Z80 = 1.28155;

type KalmanCpConfig = {
  sport: Sport;
  window_days: number;
  show_w_prime: boolean;
  show_pmax: boolean;
  show_raw: boolean;
  show_annotations: boolean;
};

export const kalmanCp: ChartType<KalmanCpConfig> = {
  id: "kalman-cp",
  name: "Rolling CP / W′ / Pmax (Kalman)",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      sport: { type: "string", title: "Sport", enum: ["bike", "run", "ski", "row"] },
      window_days: { type: "number", title: "Rolling window (days)" },
      show_w_prime: { type: "boolean", title: "Show W′ (kJ)" },
      show_pmax: { type: "boolean", title: "Show Pmax (W)" },
      show_raw: { type: "boolean", title: "Show raw rolling eCP points" },
      show_annotations: { type: "boolean", title: "Show events and notes" },
    },
  },
  defaultConfig: {
    sport: "bike",
    window_days: 60,
    show_w_prime: true,
    show_pmax: false,
    show_raw: true,
    show_annotations: true,
  },
  requests(c, ctx) {
    if (!ctx.range) return [];
    const reqs: DataRequest[] = [
      {
        kind: "kalman-cp",
        sport: c.sport,
        from: ctx.range.from,
        to: ctx.range.to,
        window_days: Math.max(14, Math.min(365, Math.round(c.window_days || 60))),
      },
    ];
    if (c.show_annotations) {
      reqs.push({ kind: "annotations", from: ctx.range.from, to: ctx.range.to });
    }
    return reqs;
  },
  mount(el, data, config, ctx) {
    const state = { data, config, width: el.clientWidth || 540, height: el.clientHeight || 260 };

    const draw = () => {
      const res = pick(state.data, "kalman-cp");
      const pts: KalmanCpPoint[] = res?.points ?? [];
      if (pts.length === 0) {
        return message(
          el,
          errors(state.data)[0] ??
            `No rolling ${state.config.sport} power data in this range to estimate CP.`,
        );
      }

      const rightAxis = state.config.show_w_prime || state.config.show_pmax;
      const { svg, g, margin } = frame(el, {
        top: 22,
        right: rightAxis ? 48 : 16,
        bottom: 26,
        left: 48,
      });
      const w = Math.max(120, state.width - margin.left - margin.right);
      const h = Math.max(80, state.height - margin.top - margin.bottom);
      svg.attr("width", state.width).attr("height", state.height);

      const dates = pts.map((p) => parseDate(p.date));
      const isAllTime = ctx.range?.from === "2000-01-01";
      const xDomain: [Date, Date] =
        isAllTime || !ctx.range
          ? (d3.extent(dates) as [Date, Date])
          : [parseDate(ctx.range.from), parseDate(ctx.range.to)];
      const x = d3.scaleTime().domain(xDomain).range([0, w]);

      const cpVals = pts.flatMap((p) => [
        Math.max(0, p.cp - Z80 * p.cp_sd),
        p.cp + Z80 * p.cp_sd,
        ...(state.config.show_raw && p.raw_cp != null ? [p.raw_cp] : []),
      ]);
      const [cpMin, cpMax] = d3.extent(cpVals) as [number, number];
      const cpPad = Math.max(10, (cpMax - cpMin) * 0.12);
      const yCp = d3
        .scaleLinear()
        .domain([Math.max(0, cpMin - cpPad), cpMax + cpPad])
        .nice()
        .range([h, 0]);

      g.append("g")
        .attr("class", "grid")
        .call(d3.axisLeft(yCp).tickSize(-w).tickFormat(() => ""));
      g.append("g")
        .attr("transform", `translate(0,${h})`)
        .call(d3.axisBottom(x).ticks(Math.max(2, w / 90)));
      g.append("g").call(d3.axisLeft(yCp).ticks(5).tickFormat((d) => `${d} W`));

      // 80% uncertainty band for CP.
      const area = d3
        .area<KalmanCpPoint>()
        .x((p) => x(parseDate(p.date)))
        .y0((p) => yCp(Math.max(0, p.cp - Z80 * p.cp_sd)))
        .y1((p) => yCp(p.cp + Z80 * p.cp_sd));
      g.append("path")
        .datum(pts)
        .attr("fill", "var(--ctl)")
        .attr("fill-opacity", 0.16)
        .attr("d", area);

      // Optional raw rolling-window eCP estimates.
      if (state.config.show_raw) {
        g.selectAll("circle.raw-cp")
          .data(pts.filter((p) => p.raw_cp != null))
          .join("circle")
          .attr("class", "raw-cp")
          .attr("cx", (p) => x(parseDate(p.date)))
          .attr("cy", (p) => yCp(p.raw_cp!))
          .attr("r", 2.4)
          .attr("fill", "var(--ctl)")
          .attr("fill-opacity", 0.45);
      }

      // Smoothed CP line.
      g.append("path")
        .datum(pts)
        .attr("fill", "none")
        .attr("stroke", "var(--ctl)")
        .attr("stroke-width", 2.2)
        .attr(
          "d",
          d3
            .line<KalmanCpPoint>()
            .x((p) => x(parseDate(p.date)))
            .y((p) => yCp(p.cp)),
        );

      // Optional W′ (kJ) on right axis.
      if (state.config.show_w_prime) {
        const wVals = pts.map((p) => p.w_prime / 1000);
        const [wMin, wMax] = d3.extent(wVals) as [number, number];
        const wPad = Math.max(2, (wMax - wMin) * 0.15);
        const yW = d3
          .scaleLinear()
          .domain([Math.max(0, wMin - wPad), wMax + wPad])
          .nice()
          .range([h, 0]);
        g.append("g")
          .attr("transform", `translate(${w},0)`)
          .call(d3.axisRight(yW).ticks(4).tickFormat((d) => `${d} kJ`));
        g.append("path")
          .datum(pts)
          .attr("fill", "none")
          .attr("stroke", "#f28e2b")
          .attr("stroke-width", 1.6)
          .attr("stroke-dasharray", "4 3")
          .attr(
            "d",
            d3
              .line<KalmanCpPoint>()
              .x((p) => x(parseDate(p.date)))
              .y((p) => yW(p.w_prime / 1000)),
          );
      }

      // Optional Pmax (W) on secondary right scale (or independent axis if W′ hidden).
      if (state.config.show_pmax) {
        const pVals = pts.map((p) => p.pmax);
        const [pMin, pMax] = d3.extent(pVals) as [number, number];
        const pPad = Math.max(40, (pMax - pMin) * 0.15);
        const yP = d3
          .scaleLinear()
          .domain([Math.max(0, pMin - pPad), pMax + pPad])
          .nice()
          .range([h, 0]);
        if (!state.config.show_w_prime) {
          g.append("g")
            .attr("transform", `translate(${w},0)`)
            .call(d3.axisRight(yP).ticks(4).tickFormat((d) => `${d} W`));
        }
        g.append("path")
          .datum(pts)
          .attr("fill", "none")
          .attr("stroke", "#b07aa1")
          .attr("stroke-width", 1.5)
          .attr("stroke-dasharray", "2 2")
          .attr(
            "d",
            d3
              .line<KalmanCpPoint>()
              .x((p) => x(parseDate(p.date)))
              .y((p) => yP(p.pmax)),
          );
      }

      const last = pts[pts.length - 1];
      const summary = [
        `CP ${Math.round(last.cp)} ± ${Math.round(last.cp_sd)} W`,
        ...(state.config.show_w_prime
          ? [`W′ ${(last.w_prime / 1000).toFixed(1)} kJ`]
          : []),
        ...(state.config.show_pmax ? [`Pmax ${Math.round(last.pmax)} W`] : []),
        `(${res?.window_days ?? state.config.window_days}d Kalman)`,
      ].join(" · ");
      g.append("text")
        .attr("x", 4)
        .attr("y", -6)
        .attr("font-size", 11)
        .text(summary);

      if (state.config.show_annotations) {
        drawAnnotations(g, x, h, pick(state.data, "annotations"));
      }
    };

    draw();
    return {
      update(d: DataResult[], c: KalmanCpConfig) {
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
