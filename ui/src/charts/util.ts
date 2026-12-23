// Helpers shared by the built-in charts.

import * as d3 from "d3";
import type { StreamChannel as Channel, Sport, StreamKey, XAxis, ZoneKind, ZoneSet } from "../api/bindings";
import type { ChartContext, DataResult } from "./types";
import { duration } from "../lib/format";
import type { Units } from "../lib/format";
import { PACE_UNITS } from "../lib/pace";
import type { PaceUnit } from "../lib/pace";
import { currentFontScale } from "../lib/display";
import { fieldColour, fieldLabel } from "../scripts/runtime.js";

/** Units for a chart filtered to `sports`: that sport's if there is just one, else the page's. */
export function unitsForSports(ctx: Pick<ChartContext, "units" | "unitsFor">, sports: readonly Sport[]): Units {
  return sports.length === 1 ? ctx.unitsFor(sports[0]) : ctx.units;
}

/** Each channel's colour unless the colour theme changes it. */
export const DEFAULT_CHANNEL_COLOURS: Readonly<Partial<Record<Channel, string>>> = {
  hr: "#d1495b",
  power: "#8e44ad",
  speed: "#2f6fb0",
  alt: "#7f8c8d",
  cadence: "#16a085",
  temp: "#e67e22",
  grade: "#95a5a6",
  distance: "#34495e",
  gap_speed: "#5b8fd1",
  np_power: "#b07cc6",
  xpower: "#6c3483",
};

/** Each channel's colour, with the colour theme's changes. */
export const CHANNEL_COLOURS: Partial<Record<Channel, string>> = { ...DEFAULT_CHANNEL_COLOURS };

/** The colour theme's colours of fields read from files, by key. */
const FIELD_COLOURS: Record<string, string> = {};

/** Uses a colour theme's stream colours (channels and fields, by key) from now on. */
export function setStreamColours(colours: Record<string, string>): void {
  for (const k of Object.keys(CHANNEL_COLOURS) as Channel[]) delete CHANNEL_COLOURS[k];
  for (const k of Object.keys(FIELD_COLOURS)) delete FIELD_COLOURS[k];
  Object.assign(CHANNEL_COLOURS, DEFAULT_CHANNEL_COLOURS);
  for (const [k, v] of Object.entries(colours)) {
    if (isChannel(k)) CHANNEL_COLOURS[k] = v;
    else FIELD_COLOURS[k] = v;
  }
}

export const CHANNEL_LABELS: Partial<Record<Channel, string>> = {
  hr: "Heart rate",
  power: "Power",
  speed: "Speed",
  alt: "Altitude",
  cadence: "Cadence",
  temp: "Temperature",
  grade: "Grade",
  distance: "Distance",
  gap_speed: "Grade-adjusted speed",
  np_power: "NP power (30 s)",
  xpower: "xPower",
};

/** Every built-in channel; any other stream key names a field from the file. */
export const CHANNELS: readonly Channel[] = [
  "distance",
  "lat",
  "lon",
  "alt",
  "hr",
  "speed",
  "power",
  "cadence",
  "temp",
  "grade",
  "moving",
  "gap_speed",
  "np_power",
  "xpower",
];

/** Channels worth plotting against time or distance; the last three are worked out from the others. */
export const PLOT_CHANNELS: readonly Channel[] = ["hr", "power", "speed", "alt", "cadence", "temp", "grade", "gap_speed", "np_power", "xpower"];

export function isChannel(key: StreamKey): key is Channel {
  return (CHANNELS as readonly string[]).includes(key);
}

/** Pace streams, worked out in the plots from the speed channel each names. */
export const PACE_STREAMS: Readonly<Record<string, { speed: Channel; label: string; colour: string }>> = {
  pace: { speed: "speed", label: "Pace", colour: "#1f4e8c" },
  gap_pace: { speed: "gap_speed", label: "Grade-adjusted pace", colour: "#7aa6e0" },
};

export const PACE_KEYS: readonly StreamKey[] = Object.keys(PACE_STREAMS);

/** The speed channel a pace stream comes from, or null for any other stream. */
export function paceSpeed(key: StreamKey): Channel | null {
  return Object.hasOwn(PACE_STREAMS, key) ? PACE_STREAMS[key].speed : null;
}

/** The stream a key is fetched as: a pace stream's speed channel, else the key. */
export function sourceStream(key: StreamKey): StreamKey {
  return paceSpeed(key) ?? key;
}

/** A stream's colour unless the colour theme changes it. */
export function defaultStreamColour(key: StreamKey): string {
  if (isChannel(key)) return DEFAULT_CHANNEL_COLOURS[key] ?? "#888";
  return paceSpeed(key) ? PACE_STREAMS[key].colour : fieldColour(key);
}

/** A channel's colour, or a field's: the colour theme's, else a stable one. */
export function streamColour(key: StreamKey): string {
  return isChannel(key) ? (CHANNEL_COLOURS[key] ?? "#888") : (FIELD_COLOURS[key] ?? defaultStreamColour(key));
}

/** A channel's label, or a field's key made readable: "stance_time" → "Stance time". */
export function streamLabel(key: StreamKey): string {
  if (isChannel(key)) return CHANNEL_LABELS[key] ?? key;
  return paceSpeed(key) ? PACE_STREAMS[key].label : fieldLabel(key);
}

/** Short forms of units files spell out. */
const FIELD_UNITS: Record<string, string> = {
  percent: "%",
  watts: "W",
  milliseconds: "ms",
  millimeters: "mm",
  centimeters: "cm",
  meters: "m",
  "breaths/min": "br/min",
};

/**
 * How a stream's values show: converted by `scale` and labelled with
 * `unit`, or written by `format` when plain numbers do not suit (pace).
 */
export type StreamDisplay = { scale: (v: number) => number; unit: string; format?: (v: number) => string };

/** Pace in seconds per `unit` distance, written as minutes and seconds. */
export function paceDisplay(unit: PaceUnit): StreamDisplay {
  return { scale: (v) => v, unit: PACE_UNITS[unit].label, format: duration };
}

/**
 * Converts a stream value for display: channels into the user's units,
 * fields as stored with the file's unit (`fieldUnit`).
 */
export function streamDisplay(key: StreamKey, units: Units, perKg = false, fieldUnit?: string | null): StreamDisplay {
  if (isChannel(key)) return channelDisplay(key, units, perKg);
  const unit = fieldUnit ?? "";
  return { scale: (v) => v, unit: FIELD_UNITS[unit.toLowerCase()] ?? unit };
}

/** Converts a stored channel value for display, with its unit label. */
export function channelDisplay(c: Channel, units: Units, perKg = false): { scale: (v: number) => number; unit: string } {
  const imperial = units === "imperial";
  switch (c) {
    case "speed":
    case "gap_speed":
      return imperial ? { scale: (v) => (v * 3.6) / 1.609344, unit: "mph" } : { scale: (v) => v * 3.6, unit: "km/h" };
    case "alt":
      return imperial ? { scale: (v) => v * 3.28084, unit: "ft" } : { scale: (v) => v, unit: "m" };
    case "distance":
      return imperial ? { scale: (v) => v / 1609.344, unit: "mi" } : { scale: (v) => v / 1000, unit: "km" };
    case "power":
    case "np_power":
    case "xpower":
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

/** The kind of zones that divide a stream: pace zones divide speed and pace. */
export function zoneKindOf(c: StreamKey): ZoneKind | null {
  const s = sourceStream(c);
  return s === "hr" ? "hr" : s === "power" ? "power" : s === "speed" || s === "gap_speed" ? "pace" : null;
}

/**
 * A zone band's range for a label: "150–170", or "6:24–5:41 /km" for pace,
 * in `pace` (the sport's, see `scopePaceUnit`) or else per km or mile.
 */
export function zoneRange(kind: ZoneKind, band: { from: number; to: number }, units: Units, pace?: PaceUnit): string {
  if (kind !== "pace") return `${Math.round(band.from)}–${band.to === Infinity ? "" : Math.round(band.to)}`;
  const unit = PACE_UNITS[pace ?? (units === "imperial" ? "mi" : "km")];
  const text = (mps: number) => (mps > 0 && Number.isFinite(mps) ? duration(unit.metres / mps) : "");
  return `${text(band.from)}–${text(band.to)} ${unit.label.replace(/^min/, "")}`;
}

/** Zone bands from a set's lower bounds (as worked out for a date), lowest first. */
export function zoneBands(set: ZoneSet, bounds: number[]): { from: number; to: number; name: string }[] {
  return bounds.map((from, i) => ({ from, to: bounds[i + 1] ?? Infinity, name: set.names[i] ?? `Z${i + 1}` }));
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
  // Preserve absolute positioning on `.tile-body` (inset: 0); only set
  // `relative` when the host has static positioning so overlays anchor cleanly.
  if (typeof getComputedStyle === "undefined" || getComputedStyle(el).position === "static") {
    el.style.position = "relative";
  }
  const svg = d3.select(el).append("svg").style("display", "block");
  const g = svg.append("g").attr("transform", `translate(${margin.left},${margin.top})`);
  return { svg, g, margin };
}

let clipSeq = 0;

/** Creates an SVG `<clipPath>` over `[0, w] × [0, h]` and returns its id. */
export function plotClip(
  svg: d3.Selection<SVGSVGElement, unknown, null, undefined>,
  w: number,
  h: number,
): string {
  const id = `harrier-clip-${++clipSeq}`;
  svg
    .append("defs")
    .append("clipPath")
    .attr("id", id)
    .append("rect")
    .attr("x", 0)
    .attr("y", 0)
    .attr("width", Math.max(0, w))
    .attr("height", Math.max(0, h));
  return id;
}

export interface TimeTooltipPayload {
  /** Snapped x coordinate in plot space (`0..w`). */
  xPx: number;
  /** Optional highlight markers rendered on the plot (`cx = xPx`, `cy`, `colour`). */
  markers?: { cy: number; colour: string }[];
  /** HTML content for the floating tooltip (caller must escape untrusted strings). */
  html: string;
}

export interface TimeInteractionOptions {
  el: HTMLElement;
  g: d3.Selection<SVGGElement, unknown, null, undefined>;
  margin: { top: number; right: number; bottom: number; left: number };
  w: number;
  h: number;
  x: d3.ScaleTime<number, number>;
  zoomed: boolean;
  onZoom: (domain: [Date, Date] | null) => void;
  /** Optional hover callback: return tooltip payload for the hovered date, or null to hide. */
  tooltip?: (date: Date, xPx: number) => TimeTooltipPayload | null;
}

/**
 * A date chart's x-zoom after an update: kept when only its data refreshed
 * (an event added, an import), cleared when its settings changed.
 */
export function zoomAfterUpdate<C>(zoom: [Date, Date] | null, before: C, after: C): [Date, Date] | null {
  return JSON.stringify(before) === JSON.stringify(after) ? zoom : null;
}

/** A floating tooltip box in `el` (which must be positioned), hidden until placed. */
export function tooltipBox(el: HTMLElement): HTMLDivElement {
  const tip = document.createElement("div");
  tip.className = "chart-tooltip";
  tip.style.cssText =
    "position:absolute;pointer-events:none;display:none;z-index:20;" +
    "background:var(--bg, #181a1f);color:var(--fg, #e6e8ec);border:1px solid var(--border, #3a3f4b);" +
    "border-radius:6px;padding:6px 8px;font-size:12px;line-height:1.35;" +
    "box-shadow:0 4px 12px rgba(0,0,0,0.28);white-space:nowrap";
  el.appendChild(tip);
  return tip;
}

/**
 * Shows a tooltip with `html` beside `leftPx` (right of it unless it would
 * leave `el`), `topPx` from the top.
 */
export function placeTooltip(tip: HTMLElement, el: HTMLElement, html: string, leftPx: number, topPx: number): void {
  tip.innerHTML = html;
  tip.style.display = "block";
  const tipW = tip.offsetWidth || 160;
  const placeLeft = leftPx + 12 + tipW > el.clientWidth - 4;
  tip.style.left = `${Math.max(4, placeLeft ? leftPx - tipW - 10 : leftPx + 12)}px`;
  tip.style.top = `${Math.max(4, topPx)}px`;
}

/**
 * Adds drag-to-zoom on the X axis (with double-click + "Reset zoom" button) and
 * an optional vertical crosshair + floating HTML tooltip on hover.
 */
export function attachTimeInteraction(opts: TimeInteractionOptions): void {
  const { el, g, margin, w, h, x, zoomed, onZoom, tooltip } = opts;
  if (w <= 0 || h <= 0) return;

  const uiLayer = g.append("g").attr("class", "interaction");

  // Drag selection box.
  const brushRect = uiLayer
    .append("rect")
    .attr("y", 0)
    .attr("height", h)
    .attr("fill", "var(--accent)")
    .attr("fill-opacity", 0.16)
    .attr("stroke", "var(--accent)")
    .attr("stroke-width", 1)
    .style("display", "none")
    .style("pointer-events", "none");

  // Hover crosshair + markers.
  const crossLine = uiLayer
    .append("line")
    .attr("y1", 0)
    .attr("y2", h)
    .attr("stroke", "var(--muted)")
    .attr("stroke-width", 1)
    .attr("stroke-dasharray", "3 3")
    .style("display", "none")
    .style("pointer-events", "none");

  const markerGroup = uiLayer.append("g").style("pointer-events", "none");

  const tipEl = tooltip ? tooltipBox(el) : null;

  if (zoomed) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "chart-reset-zoom";
    btn.textContent = "Reset zoom";
    btn.style.position = "absolute";
    btn.style.top = `${Math.max(2, margin.top - 4)}px`;
    btn.style.right = `${Math.max(4, margin.right + 4)}px`;
    btn.style.zIndex = "15";
    btn.style.fontSize = "11px";
    btn.style.padding = "2px 7px";
    btn.style.cursor = "pointer";
    btn.onclick = (ev) => {
      ev.stopPropagation();
      onZoom(null);
    };
    el.appendChild(btn);
  }

  const hideHover = () => {
    crossLine.style("display", "none");
    markerGroup.selectAll("*").remove();
    if (tipEl) tipEl.style.display = "none";
  };

  let dragStartPx: number | null = null;

  const overlay = uiLayer
    .append("rect")
    .attr("class", "zoom-overlay")
    .attr("x", 0)
    .attr("y", 0)
    .attr("width", w)
    .attr("height", h)
    .attr("fill", "transparent")
    .style("cursor", "crosshair");

  const localX = (ev: PointerEvent | MouseEvent): number => {
    const node = overlay.node();
    if (!node) return 0;
    const rect = node.getBoundingClientRect();
    return Math.max(0, Math.min(w, ev.clientX - rect.left));
  };

  overlay
    .on("pointerdown", (ev: PointerEvent) => {
      if (ev.button !== 0) return;
      dragStartPx = localX(ev);
      brushRect.attr("x", dragStartPx).attr("width", 0).style("display", null);
      hideHover();
      (ev.currentTarget as Element | null)?.setPointerCapture?.(ev.pointerId);
    })
    .on("pointermove", (ev: PointerEvent) => {
      const px = localX(ev);
      if (dragStartPx !== null) {
        const lo = Math.min(dragStartPx, px);
        const hi = Math.max(dragStartPx, px);
        brushRect.attr("x", lo).attr("width", hi - lo);
        return;
      }
      if (!tooltip || !tipEl) return;
      const date = x.invert(px);
      const info = tooltip(date, px);
      if (!info) {
        hideHover();
        return;
      }
      crossLine.attr("x1", info.xPx).attr("x2", info.xPx).style("display", null);
      markerGroup
        .selectAll("circle")
        .data(info.markers ?? [])
        .join("circle")
        .attr("cx", info.xPx)
        .attr("cy", (m) => m.cy)
        .attr("r", 3.5)
        .attr("fill", (m) => m.colour)
        .attr("stroke", "var(--bg, #181a1f)")
        .attr("stroke-width", 1.2);
      placeTooltip(tipEl, el, info.html, margin.left + info.xPx, margin.top + 8);
    })
    .on("pointerup", (ev: PointerEvent) => {
      if (dragStartPx === null) return;
      const endPx = localX(ev);
      const lo = Math.min(dragStartPx, endPx);
      const hi = Math.max(dragStartPx, endPx);
      dragStartPx = null;
      brushRect.style("display", "none");
      if (hi - lo >= 8) {
        const d0 = x.invert(lo);
        const d1 = x.invert(hi);
        if (d1.getTime() > d0.getTime()) {
          onZoom([d0, d1]);
        }
      }
    })
    .on("pointerleave", () => {
      if (dragStartPx === null) hideHover();
    })
    .on("dblclick", () => {
      if (zoomed) onZoom(null);
    });
}

/** Escapes text for HTML, such as names from files. */
export function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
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
