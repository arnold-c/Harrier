// Geometry for highlighting stretches of a route and replaying segment
// efforts side by side. Each effort is placed on one reference path by the
// fraction of its own distance covered, so every effort starts together and
// reaches the end of the path exactly when its elapsed time runs out.

import type { StreamChannel as Channel, DataRequest, Route, SegmentEffort } from "../api/bindings";
import type { DecodedResult } from "../api/raw";

export type LngLat = [number, number];

/** The route between two stream samples, with the points either side. */
export function routeSlice(route: Route, startS: number, endS: number): LngLat[] {
  const { index, coordinates } = route;
  if (index.length === 0) return [];
  let a = 0;
  while (a + 1 < index.length && index[a + 1] <= startS) a++;
  let b = index.length - 1;
  while (b - 1 >= 0 && index[b - 1] >= endS) b--;
  return b >= a ? coordinates.slice(a, b + 1) : [];
}

/** Ground distance in metres between two points; fine at segment scale. */
function metres([lon0, lat0]: LngLat, [lon1, lat1]: LngLat): number {
  const k = Math.cos((((lat0 + lat1) / 2) * Math.PI) / 180);
  return Math.hypot((lon1 - lon0) * k * 111_320, (lat1 - lat0) * 110_540);
}

/** Distance along the path at each point, from 0. */
export function cumulative(coords: LngLat[]): number[] {
  const out = coords.length ? [0] : [];
  for (let i = 1; i < coords.length; i++) out.push(out[i - 1] + metres(coords[i - 1], coords[i]));
  return out;
}

/** The point at fraction `f` (0–1) of the path's length. */
export function pointAlong(coords: LngLat[], cum: number[], f: number): LngLat {
  if (coords.length === 1) return coords[0];
  const total = cum[cum.length - 1];
  const at = Math.min(1, Math.max(0, f)) * total;
  let i = 1;
  while (i < cum.length - 1 && cum[i] < at) i++;
  const span = cum[i] - cum[i - 1];
  const k = span > 0 ? (at - cum[i - 1]) / span : 0;
  const [a, b] = [coords[i - 1], coords[i]];
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
}

/** Fraction of an effort's distance covered `t[i]` seconds after its start. */
export type Progress = { t: number[]; f: number[]; elapsed: number };

function interpolate(xs: ArrayLike<number>, ys: ArrayLike<number>, x: number): number {
  let i = 0;
  while (i + 1 < xs.length && xs[i + 1] < x) i++;
  if (i + 1 >= xs.length) return ys[xs.length - 1];
  const span = xs[i + 1] - xs[i];
  const k = span > 0 ? Math.min(1, Math.max(0, (x - xs[i]) / span)) : 0;
  return ys[i] + (ys[i + 1] - ys[i]) * k;
}

/**
 * An effort's progress from its time (s) and distance (m) samples, which
 * should cover `startS..endS`. Null without at least two samples or any
 * distance covered.
 */
export function effortProgress(x: ArrayLike<number>, d: ArrayLike<number>, startS: number, endS: number): Progress | null {
  const xs: number[] = [];
  const ds: number[] = [];
  for (let i = 0; i < x.length; i++) {
    if (Number.isFinite(x[i]) && Number.isFinite(d[i])) {
      xs.push(x[i]);
      ds.push(d[i]);
    }
  }
  if (xs.length < 2) return null;
  const d0 = interpolate(xs, ds, startS);
  const d1 = interpolate(xs, ds, endS);
  if (!(d1 > d0)) return null;
  const t = [0];
  const f = [0];
  let best = 0;
  xs.forEach((xi, i) => {
    if (xi <= startS || xi >= endS) return;
    // Distance never goes backwards, so neither does a rider.
    best = Math.max(best, Math.min(1, (ds[i] - d0) / (d1 - d0)));
    t.push(xi - startS);
    f.push(best);
  });
  t.push(endS - startS);
  f.push(1);
  return { t, f, elapsed: endS - startS };
}

/** Samples of an effort's distance (and other channels), a second either side. */
export function effortRequest(e: SegmentEffort, channels: Channel[] = []): DataRequest {
  return {
    kind: "streams",
    activity: e.activity_id,
    channels: ["distance", ...channels.filter((c) => c !== "distance")],
    window: [Math.floor(e.start_s) - 1, Math.ceil(e.end_s) + 1],
    max_points: 1_000_000,
  };
}

/** An effort's progress from the result of its `effortRequest`. */
export function progressFrom(r: DecodedResult | undefined, e: SegmentEffort): Progress | null {
  const d = r?.kind === "streams" ? r.series.find((s) => s.channel === "distance") : undefined;
  return d ? effortProgress(d.x, d.y, e.start_s, e.end_s) : null;
}

/** The time at which a fraction of the distance was first covered. */
export function timeAt(p: Progress, f: number): number {
  if (f <= 0) return 0;
  if (f >= 1) return p.elapsed;
  let i = 1;
  while (i < p.f.length - 1 && p.f[i] < f) i++;
  const span = p.f[i] - p.f[i - 1];
  const k = span > 0 ? (f - p.f[i - 1]) / span : 0;
  return p.t[i - 1] + (p.t[i] - p.t[i - 1]) * k;
}

/** Fraction covered `t` seconds after the start; 1 once finished. */
export function fractionAt(p: Progress, t: number): number {
  if (t <= 0) return 0;
  if (t >= p.elapsed) return 1;
  return interpolate(p.t, p.f, t);
}

/** One pass of a route near a point: along segment `i` to `i + 1`, at fraction `k`, `d` metres away. */
export type Pass = { i: number; k: number; d: number };

/**
 * Each pass of the route within `radiusM` of a point, at its nearest spot,
 * in route order. A pass is a run of consecutive route segments within the
 * radius, so an out-and-back road gives two passes.
 */
export function passesNear(coords: LngLat[], at: LngLat, radiusM: number): Pass[] {
  const kx = Math.cos((at[1] * Math.PI) / 180) * 111_320;
  const ky = 110_540;
  const local = (c: LngLat) => [(c[0] - at[0]) * kx, (c[1] - at[1]) * ky];
  const out: Pass[] = [];
  let current: Pass | null = null;
  for (let i = 0; i + 1 < coords.length; i++) {
    const [ax, ay] = local(coords[i]);
    const [bx, by] = local(coords[i + 1]);
    const [dx, dy] = [bx - ax, by - ay];
    const len2 = dx * dx + dy * dy;
    const k = len2 > 0 ? Math.min(1, Math.max(0, -(ax * dx + ay * dy) / len2)) : 0;
    const d = Math.hypot(ax + dx * k, ay + dy * k);
    if (d <= radiusM) {
      if (!current || d < current.d) current = { i, k, d };
    } else if (current) {
      out.push(current);
      current = null;
    }
  }
  if (current) out.push(current);
  return out;
}

/** South-west and north-east corners of some points. */
export function boundsOf(coords: LngLat[]): [LngLat, LngLat] | null {
  if (coords.length === 0) return null;
  const lons = coords.map((c) => c[0]);
  const lats = coords.map((c) => c[1]);
  return [
    [Math.min(...lons), Math.min(...lats)],
    [Math.max(...lons), Math.max(...lats)],
  ];
}
