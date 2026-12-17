// Pure segment filtering helpers, session-scoped skipped route proposals,
// and the route candidates found by the last route discovery scan.

import { get, writable } from "svelte/store";
import type { RouteCandidate, RouteSegmentLink, SegmentInfo, Sport } from "../api/bindings";

export type SegmentKindFilter = "all" | "segments" | "routes";

export interface SegmentFilter {
  /** Words to find in the name or the places passed. */
  name: string;
  /** A full place ("Toronto, Ontario, CA") the segment must pass. */
  place: string;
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
  place: "",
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

/** Filters segments by name or place, (sub)sport (explicit or commonly affiliated), kind, length, and mean duration. */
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
      const hay = [s.name, ...(s.places ?? [])].join(" ").toLowerCase();
      if (!terms.every((t) => hay.includes(t))) return false;
    }

    if (f.place && !(s.places ?? []).includes(f.place)) return false;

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

/** Every place the segments pass, the most passed first, then by name. */
export function segmentPlaces(segments: SegmentInfo[]): string[] {
  const counts = new Map<string, number>();
  for (const s of segments) for (const p of s.places ?? []) counts.set(p, (counts.get(p) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([p]) => p);
}

/** A segment inside a route, with how it was found there. */
export interface RouteSegment {
  segment: SegmentInfo;
  link: RouteSegmentLink;
}

/** The route's segments in order along it, skipping links to unknown segments. */
export function routeSegments(links: RouteSegmentLink[], segments: SegmentInfo[]): RouteSegment[] {
  const byId = new Map(segments.map((s) => [s.id, s]));
  return links.flatMap((link) => {
    const segment = byId.get(link.segment_id);
    return segment ? [{ segment, link }] : [];
  });
}

/** Route candidates from the last discovery scan; `null` before any scan. */
export const routeCandidates = writable<RouteCandidate[] | null>(null);

/** Whether the activity list shows only activities with a route candidate. */
export const routeCandidatesOnly = writable(false);

/** Candidates the user has not skipped for this session. */
export function visibleCandidates(list: RouteCandidate[], skipped: Set<number>): RouteCandidate[] {
  return list.filter((c) => !c.matched_activity_ids.every((id) => skipped.has(id)));
}

/** The candidate whose matched activities include `activityId`. */
export function candidateFor(list: RouteCandidate[] | null, activityId: number): RouteCandidate | null {
  return list?.find((c) => c.matched_activity_ids.includes(activityId)) ?? null;
}

/** Every activity following one of the candidates. */
export function candidateActivityIds(list: RouteCandidate[]): Set<number> {
  return new Set(list.flatMap((c) => c.matched_activity_ids));
}

/** Drops the candidate following `activityId`, once it is created or skipped. */
export function dropCandidate(activityId: number): void {
  routeCandidates.update((list) => list?.filter((c) => !c.matched_activity_ids.includes(activityId)) ?? null);
}

/** How many candidates a scan proposes at most. */
export const DISCOVER_LIMIT = 60;

/** Scans for route candidates and keeps them for the dialog, the activity list and pane. */
export async function discoverRoutes(
  scan: (max: number) => Promise<RouteCandidate[]>,
): Promise<RouteCandidate[]> {
  const list = await scan(DISCOVER_LIMIT);
  routeCandidates.set(list);
  return list;
}

/** The candidates from the last scan, scanning first when there was none. */
export async function ensureRouteCandidates(
  scan: (max: number) => Promise<RouteCandidate[]>,
): Promise<RouteCandidate[]> {
  return get(routeCandidates) ?? discoverRoutes(scan);
}
