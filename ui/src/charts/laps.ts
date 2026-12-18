// Laps and, on a group's combined activity, its parts (a triathlon's legs
// and transitions), which hold the parts' own laps. Shared by the laps
// table, the activity plots and the map.

import type { ActivityPart, Lap, XAxis } from "../api/bindings";

/** A part with the laps that lie within it. */
export type PartLaps = { part: ActivityPart; laps: Lap[] };

/**
 * Each part with the laps whose middle lies within it, and the laps in no
 * part. A part's single lap spanning it is left out: it is the part.
 */
export function nestLaps(laps: Lap[], parts: ActivityPart[]): { nested: PartLaps[]; loose: Lap[] } {
  const inside = (l: Lap, p: ActivityPart) => {
    const mid = (l.start_s + l.end_s) / 2;
    return mid >= p.start_s && mid < p.end_s;
  };
  const nested = parts.map((part) => {
    const own = laps.filter((l) => inside(l, part));
    return { part, laps: own.length > 1 ? own : [] };
  });
  const loose = laps.filter((l) => !parts.some((p) => inside(l, p)));
  return { nested, loose };
}

/**
 * Seconds after the start as an x value of the plots: on the distance
 * axis, the distance covered by then (`distance` holds one sample a second).
 */
export function secondsToX(seconds: number, xAxis: XAxis, distance: ArrayLike<number> | null): number {
  if (xAxis === "time") return seconds;
  if (!distance || distance.length === 0) return Number.NaN;
  const i = Math.max(0, Math.min(distance.length - 1, Math.round(seconds)));
  // Before the first distance sample (a pause, a swim with none yet), the
  // first one known after it.
  for (let j = i; j < distance.length; j++) if (Number.isFinite(distance[j])) return distance[j];
  for (let j = i; j >= 0; j--) if (Number.isFinite(distance[j])) return distance[j];
  return Number.NaN;
}

/** A range of seconds on the x axis, or null where it cannot be placed. */
export function rangeToX(
  r: { start_s: number; end_s: number },
  xAxis: XAxis,
  distance: ArrayLike<number> | null,
): [number, number] | null {
  const a = secondsToX(r.start_s, xAxis, distance);
  const b = secondsToX(r.end_s, xAxis, distance);
  return Number.isFinite(a) && Number.isFinite(b) && b >= a ? [a, b] : null;
}

/** A range with a margin of 5 % each side, to zoom to it. */
export function padRange(r: [number, number]): [number, number] {
  const pad = (r[1] - r[0]) * 0.05;
  return [r[0] - pad, r[1] + pad];
}

/** Metres covered over a range, from the distance a second; null without distance. */
export function coveredMetres(r: { start_s: number; end_s: number }, distance: ArrayLike<number> | null): number | null {
  const range = rangeToX(r, "distance", distance);
  return range ? range[1] - range[0] : null;
}
