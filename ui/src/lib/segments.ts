// Pure segment filtering helpers and session-scoped skipped route proposals.

import { writable } from "svelte/store";
import type { SegmentInfo, Sport } from "../api/bindings";

export type SegmentKindFilter = "all" | "segments" | "routes";

export interface SegmentFilter {
  name: string;
  sport: Sport | "";
  subSport: string;
  kind: SegmentKindFilter;
  minLengthM: number | null;
  maxLengthM: number | null;
  minMeanS: number | null;
  maxMeanS: number | null;
  unconfirmedOnly: boolean;
}

export const EMPTY_SEGMENT_FILTER: SegmentFilter = {
  name: "",
  sport: "",
  subSport: "",
  kind: "all",
  minLengthM: null,
  maxLengthM: null,
  minMeanS: null,
  maxMeanS: null,
  unconfirmedOnly: false,
};

/** Activities whose route-segment proposal the user chose "Skip for now" on during this session. */
export const sessionSkippedRouteActivities = writable<Set<number>>(new Set());

export function skipRouteForNow(activityIds: number | number[]): void {
  const list = Array.isArray(activityIds) ? activityIds : [activityIds];
  sessionSkippedRouteActivities.update((prev) => {
    const next = new Set(prev);
    for (const id of list) next.add(id);
    return next;
  });
}

/** Explicit sub-sport when linked, otherwise the most common sub-sport among matched efforts. */
export function effectiveSubSport(s: SegmentInfo): string | null {
  return s.sub_sport || s.common_sub_sport || null;
}

/** Filters segments by name, (sub)sport (explicit or commonly affiliated), kind, length, and mean duration. */
export function filterSegments(segments: SegmentInfo[], f: SegmentFilter): SegmentInfo[] {
  const terms = f.name
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);

  return segments.filter((s) => {
    if (f.unconfirmedOnly && s.confirmed !== false) return false;
    const isRoute = Boolean(s.is_route);
    if (f.kind === "routes" && !isRoute) return false;
    if (f.kind === "segments" && isRoute) return false;

    if (terms.length > 0) {
      const hay = s.name.toLowerCase();
      if (!terms.every((t) => hay.includes(t))) return false;
    }

    if (f.sport && s.sport !== f.sport) return false;

    if (f.subSport) {
      const target = f.subSport.toLowerCase();
      const explicit = s.sub_sport?.toLowerCase();
      const common = s.common_sub_sport?.toLowerCase();
      if (explicit !== target && common !== target) return false;
    }

    if (f.minLengthM !== null && s.length_m < f.minLengthM) return false;
    if (f.maxLengthM !== null && s.length_m > f.maxLengthM) return false;

    if (f.minMeanS !== null || f.maxMeanS !== null) {
      const mean = s.mean_s ?? s.best_s ?? null;
      if (mean === null) return false;
      if (f.minMeanS !== null && mean < f.minMeanS) return false;
      if (f.maxMeanS !== null && mean > f.maxMeanS) return false;
    }

    return true;
  });
}
