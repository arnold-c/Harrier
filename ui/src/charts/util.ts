// Helpers shared by the built-in charts.

import * as d3 from "d3";
import type { StreamChannel as Channel, XAxis, ZoneSet } from "../api/bindings";
import type { DataResult } from "./types";
import type { Units } from "../lib/format";
import { currentFontScale } from "../lib/display";

export const CHANNEL_COLOURS: Partial<Record<Channel, string>> = {
  hr: "#d1495b",
  power: "#8e44ad",
  speed: "#2f6fb0",
  alt: "#7f8c8d",
  cadence: "#16a085",
  temp: "#e67e22",
  grade: "#95a5a6",
  distance: "#34495e",
};

export const CHANNEL_LABELS: Partial<Record<Channel, string>> = {
  hr: "Heart rate",
  power: "Power",
  speed: "Speed",
  alt: "Altitude",
  cadence: "Cadence",
  temp: "Temperature",
  grade: "Grade",
  distance: "Distance",
};

/** Converts a stored channel value for display, with its unit label. */
export function channelDisplay(c: Channel, units: Units, perKg = false): { scale: (v: number) => number; unit: string } {
  const imperial = units === "imperial";
  switch (c) {
    case "speed":
      return imperial ? { scale: (v) => (v * 3.6) / 1.609344, unit: "mph" } : { scale: (v) => v * 3.6, unit: "km/h" };
    case "alt":
      return imperial ? { scale: (v) => v * 3.28084, unit: "ft" } : { scale: (v) => v, unit: "m" };
    case "distance":
      return imperial ? { scale: (v) => v / 1609.344, unit: "mi" } : { scale: (v) => v / 1000, unit: "km" };
    case "power":
      return { scale: (v) => v, unit: perKg ? "W/kg" : "W" };
    case "hr":
      return { scale: (v) => v, unit: "bpm" };
    case "cadence":
      return { scale: (v) => v, unit: "rpm" };
    case "temp":
      return { scale: (v) => v, unit: "°C" };
    case "grade":
      return { scale: (v) => v, unit: "%" };
    default:
      return { scale: (v) => v, unit: "" };
  }
}

/** Formats an x value: h:mm:ss for time, distance in the user's units. */
export function formatX(x: number, mode: XAxis, units: Units): string {
  if (mode === "distance") {
    const d = channelDisplay("distance", units);
    return `${d.scale(x).toFixed(2)} ${d.unit}`;
  }
  const s = Math.max(0, Math.round(x));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}` : `${m}:${String(sec).padStart(2, "0")}`;
}

/** Trailing mean over `window` x-units, ignoring gaps; gaps stay gaps. */
export function smooth(x: Float32Array, y: Float32Array, window: number): Float32Array {
  if (window <= 0) return y;
  const out = new Float32Array(y.length);
  let start = 0;
  let sum = 0;
  let count = 0;
  for (let i = 0; i < y.length; i++) {
    if (Number.isFinite(y[i])) {
      sum += y[i];
      count++;
    }
    while (x[i] - x[start] >= window) {
      if (Number.isFinite(y[start])) {
        sum -= y[start];
        count--;
      }
      start++;
    }
    out[i] = Number.isFinite(y[i]) && count > 0 ? sum / count : NaN;
  }
  return out;
}

/** Index of the sample nearest `x` in a sorted array. */
export function nearestIndex(xs: ArrayLike<number>, x: number): number {
  let lo = 0;
  let hi = xs.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (xs[mid] < x) lo = mid + 1;
    else hi = mid;
  }
  if (lo > 0 && Math.abs(xs[lo - 1] - x) <= Math.abs(xs[lo] - x)) return lo - 1;
  return lo;
}

/** Zone bands in absolute units, lowest first. */
export function zoneBands(set: ZoneSet, anchor: number): { from: number; to: number; name: string }[] {
  return set.bounds.map((b, i) => ({
    from: (b / 100) * anchor,
    to: i + 1 < set.bounds.length ? (set.bounds[i + 1] / 100) * anchor : Infinity,
    name: set.names[i] ?? `Z${i + 1}`,
  }));
}

export const ZONE_COLOURS = ["#9ecae1", "#a1d99b", "#fdd0a2", "#fdae6b", "#fc9272", "#de2d26", "#a50f15"];

/** First result of a kind, typed. */
export function pick<K extends DataResult["kind"]>(
  data: DataResult[],
  kind: K,
  nth = 0,
): Extract<DataResult, { kind: K }> | undefined {
  return data.filter((d): d is Extract<DataResult, { kind: K }> => d.kind === kind)[nth];
}

/** Error messages among results, for display. */
export function errors(data: DataResult[]): string[] {
  return data.flatMap((d) => (d.kind === "error" ? [d.message] : []));
}

/** An SVG sized to its container, with a margin convention. */
export function frame(el: HTMLElement, base = { top: 10, right: 40, bottom: 22, left: 44 }) {
  // Axis labels grow with the text size, so the margins do too.
  const k = currentFontScale();
  const margin = { top: base.top * k, right: base.right * k, bottom: base.bottom * k, left: base.left * k };
  el.innerHTML = "";
  el.classList.add("chart");
  const svg = d3.select(el).append("svg").style("display", "block");
  const g = svg.append("g").attr("transform", `translate(${margin.left},${margin.top})`);
  return { svg, g, margin };
}

/** A message in place of a chart. */
export function message(el: HTMLElement, text: string): void {
  el.innerHTML = "";
  const p = document.createElement("p");
  p.className = "muted";
  p.style.padding = "8px";
  p.textContent = text;
  el.appendChild(p);
}

/** CSS variable from the document, for canvas drawing. */
export function cssVar(name: string, fallback: string): string {
  if (typeof getComputedStyle === "undefined") return fallback;
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

/** Vertical event and season markers on a date axis. */
export function drawAnnotations(
  g: d3.Selection<SVGGElement, unknown, null, undefined>,
  x: d3.ScaleTime<number, number>,
  height: number,
  annotations: Extract<DataResult, { kind: "annotations" }> | undefined,
  today = new Date(),
): void {
  if (!annotations) return;
  const layer = g.append("g").attr("class", "annotations");
  const [d0, d1] = x.domain();
  const inside = (d: Date) => d >= d0 && d <= d1;
  for (const e of annotations.events) {
    const d = new Date(`${e.date}T12:00:00`);
    if (!inside(d)) continue;
    const future = d > today;
    layer
      .append("line")
      .attr("x1", x(d))
      .attr("x2", x(d))
      .attr("y1", 0)
      .attr("y2", height)
      .attr("stroke", e.priority === "A" ? "var(--danger)" : "var(--muted)")
      .attr("stroke-dasharray", future ? "4 3" : null);
    layer.append("text").attr("x", x(d) + 3).attr("y", 10).text(e.name);
  }
  for (const n of annotations.notes) {
    const d = new Date(`${n.date}T12:00:00`);
    if (!inside(d)) continue;
    layer
      .append("circle")
      .attr("cx", x(d))
      .attr("cy", height - 4)
      .attr("r", 3)
      .attr("fill", "var(--tsb)")
      .append("title")
      .text(`${n.tags.join(", ")}: ${n.text}`);
  }
}
