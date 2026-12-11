// Pure helpers for unifying saved CP fits, GoldenCheetah CP imports, and
// manually entered CP thresholds into an active-CP timeline, non-bridging
// overlap groups, and Gantt schedule.
//
// Model preference order: eCP (extended) > 3P Morton (three_param) > 2P (two_param) > GC > Manual.

import type { CpModel, SavedCpFit, Sport, Threshold } from "../api/bindings";
import { isoDate, parseDate } from "./format";

export type CpModelKind = CpModel | "gc" | "manual";

export const CP_MODEL_COLOURS: Record<CpModelKind, string> = {
  extended: "#59a14f",
  three_param: "#f28e2b",
  two_param: "#b07aa1",
  gc: "#4e79a7",
  manual: "#e15759",
};

export const CP_MODEL_LABELS: Record<CpModelKind, string> = {
  extended: "eCP",
  three_param: "3P Morton",
  two_param: "2P",
  gc: "GC",
  manual: "Manual",
};

export function isGcSource(source: string): boolean {
  return source.startsWith("goldencheetah");
}

/** Preference rank (lower is preferred): eCP > 3P Morton > 2P > GC > Manual. */
export function cpModelRank(kind: CpModelKind): number {
  switch (kind) {
    case "extended":
      return 0;
    case "three_param":
      return 1;
    case "two_param":
      return 2;
    case "gc":
      return 3;
    case "manual":
      return 4;
  }
}

export interface SpannedGroupRef {
  groupIndex: number;
  label: string;
  startDate: string;
  endDate: string;
}

export interface CpTimelineEntry {
  key: string;
  fitId: number | null;
  sport: Sport | null;
  subSport: string | null;
  model: CpModelKind;
  /** Raw threshold source string (e.g. "cp_fit:3", "goldencheetah:power.zones", "manual"). */
  source: string;
  cp: number;
  wPrime: number | null;
  pmax: number | null;
  /** Data span the fit came from (or valid_from for manual entries). */
  dataFrom: string;
  dataTo: string;
  createdAt: number;
  /** Earliest active start date if committed as a dated CP threshold. */
  activeFrom: string | null;
  /** End date of the primary active span, or null if exploratory. */
  activeTo: string | null;
  /** Every active threshold span backed by this fit (can be > 1 when split across groups). */
  activeSpans: ActiveCpSpan[];
  thresholdId: number | null;
  wPrimeThresholdId: number | null;
  /** Subsequent contiguous overlap groups that this fit also spans across (for split-apply). */
  spannedLaterGroups: SpannedGroupRef[];
}

export interface ActiveCpSpan {
  thresholdId: number | null;
  wPrimeThresholdId: number | null;
  fitId: number | null;
  model: CpModelKind;
  cp: number;
  wPrime: number | null;
  pmax: number | null;
  from: string;
  to: string;
  isCurrent: boolean;
}

export interface CpOverlapGroup {
  index: number;
  from: string;
  to: string;
  entries: CpTimelineEntry[];
  /** Key of the entry recommended by model preference (eCP > 3P > 2P > Manual). */
  recommendedKey: string;
  /** Key of the entry currently active within this group's window, if any. */
  activeEntryKey: string | null;
}

/** Formats an entry's active span(s) as `YYYY-MM-DD – YYYY-MM-DD` (or `present` for the current span). */
export function formatActiveSpansRange(entry: CpTimelineEntry): string {
  return entry.activeSpans
    .map((sp) => `${sp.from} – ${sp.isCurrent ? "present" : sp.to}`)
    .join(", ");
}

/**
 * Assigns sequential 1-based display numbers only to groups with 2+ entries.
 * Singleton groups are rendered standalone without a group header.
 */
export function visibleGroupNumbers(groups: CpOverlapGroup[]): Map<number, number> {
  const map = new Map<number, number>();
  let next = 1;
  for (const g of groups) {
    if (g.entries.length > 1) {
      map.set(g.index, next++);
    }
  }
  return map;
}

/** Stable fold-state key for a group within a sport. */
export function cpGroupFoldKey(sport: Sport, group: CpOverlapGroup): string {
  return `${sport}:${group.from}:${group.to}`;
}

function spanDays(from: string, to: string): number {
  return Math.max(0, Math.round((parseDate(to).getTime() - parseDate(from).getTime()) / 86_400_000));
}

function rangesOverlap(aFrom: string, aTo: string, bFrom: string, bTo: string): boolean {
  return aFrom <= bTo && bFrom <= aTo;
}

/**
 * Clusters entries into contiguous overlapping time groups without letting a single
 * wide multi-year fit merge two otherwise disjoint narrower groups.
 *
 * - Entries are processed shortest-span-first so focused seasonal/block groups form first.
 * - If a wider entry overlaps 2+ distinct groups, it is placed ONLY in the FIRST
 *   (earliest) group and records `spannedLaterGroups` for the later groups so the UI
 *   can offer one-click split-apply at each subsequent group's start date.
 */
export function groupOverlappingEntries(entries: CpTimelineEntry[]): CpOverlapGroup[] {
  if (entries.length === 0) return [];

  // Clone entries with empty spannedLaterGroups before assigning.
  const cloned = entries.map((e) => ({ ...e, spannedLaterGroups: [] as SpannedGroupRef[] }));

  // Process shortest duration first so narrow seasonal/block groups establish core ranges
  // before wide multi-year spans are placed.
  const byDuration = [...cloned].sort(
    (a, b) =>
      spanDays(a.dataFrom, a.dataTo) - spanDays(b.dataFrom, b.dataTo) ||
      a.dataFrom.localeCompare(b.dataFrom) ||
      cpModelRank(a.model) - cpModelRank(b.model),
  );

  interface RawGroup {
    coreFrom: string;
    coreTo: string;
    entries: CpTimelineEntry[];
  }
  const rawGroups: RawGroup[] = [];
  const spanningAssignments: { entry: CpTimelineEntry; laterGroups: RawGroup[] }[] = [];

  for (const e of byDuration) {
    const overlapping = rawGroups
      .filter((g) => rangesOverlap(e.dataFrom, e.dataTo, g.coreFrom, g.coreTo))
      .sort((a, b) => a.coreFrom.localeCompare(b.coreFrom));

    if (overlapping.length === 0) {
      rawGroups.push({ coreFrom: e.dataFrom, coreTo: e.dataTo, entries: [e] });
    } else if (overlapping.length === 1) {
      const g = overlapping[0];
      g.entries.push(e);
      if (e.dataFrom < g.coreFrom) g.coreFrom = e.dataFrom;
      if (e.dataTo > g.coreTo) g.coreTo = e.dataTo;
    } else {
      // Spanning fit: place ONLY in the earliest overlapped group; do not merge groups!
      overlapping[0].entries.push(e);
      spanningAssignments.push({ entry: e, laterGroups: overlapping.slice(1) });
    }
  }

  rawGroups.sort((a, b) => a.coreFrom.localeCompare(b.coreFrom) || a.coreTo.localeCompare(b.coreTo));
  const indexByGroup = new Map<RawGroup, number>(rawGroups.map((g, i) => [g, i + 1]));

  for (const { entry, laterGroups } of spanningAssignments) {
    entry.spannedLaterGroups = laterGroups
      .sort((a, b) => a.coreFrom.localeCompare(b.coreFrom))
      .map((g) => ({
        groupIndex: indexByGroup.get(g) ?? 1,
        label: `${g.coreFrom} – ${g.coreTo}`,
        startDate: g.coreFrom,
        endDate: g.coreTo,
      }));
  }

  return rawGroups.map((g, i) => {
    const sorted = [...g.entries].sort(
      (a, b) =>
        cpModelRank(a.model) - cpModelRank(b.model) ||
        (b.activeFrom ? 1 : 0) - (a.activeFrom ? 1 : 0) ||
        b.createdAt - a.createdAt,
    );
    // Active entry whose active span starts inside or covers this group's core start.
    const active =
      sorted.find((e) =>
        e.activeSpans.some((s) => s.from >= g.coreFrom && s.from <= g.coreTo),
      ) ??
      sorted.find((e) => e.activeFrom !== null) ??
      null;
    return {
      index: i + 1,
      from: g.coreFrom,
      to: g.coreTo,
      entries: sorted,
      recommendedKey: sorted[0].key,
      activeEntryKey: active?.key ?? null,
    };
  });
}

/**
 * Combines saved CP fits and dated CP/W′ thresholds for a sport into:
 * - `activeSchedule`: the exact piecewise-constant active CP schedule (used for load & zones)
 * - `entries`: every saved fit and manual CP threshold with active status & data range
 * - `groups`: non-bridging overlap groups for radio-style active CP selection
 */
export function buildCpTimeline(
  fits: SavedCpFit[],
  thresholds: Threshold[],
  sport: Sport,
  today = isoDate(new Date()),
): { activeSchedule: ActiveCpSpan[]; entries: CpTimelineEntry[]; groups: CpOverlapGroup[] } {
  const matchesSport = (s: Sport | null) => s === sport || s === null;

  const cpThresholds = thresholds
    .filter((t) => t.kind === "cp" && matchesSport(t.sport))
    .sort((a, b) => a.valid_from.localeCompare(b.valid_from) || (a.id ?? 0) - (b.id ?? 0));

  const wpThresholds = thresholds
    .filter((t) => t.kind === "w_prime" && matchesSport(t.sport))
    .sort((a, b) => a.valid_from.localeCompare(b.valid_from) || (a.id ?? 0) - (b.id ?? 0));

  const fitById = new Map<number, SavedCpFit>();
  for (const f of fits) {
    if (f.sport === sport) fitById.set(f.id, f);
  }

  // Deduplicate same-date thresholds: latest id wins on a given valid_from.
  const effectiveByDate = new Map<string, Threshold>();
  for (const t of cpThresholds) {
    effectiveByDate.set(t.valid_from, t);
  }
  const orderedActive = [...effectiveByDate.values()].sort((a, b) =>
    a.valid_from.localeCompare(b.valid_from),
  );

  // Compute active schedule spans.
  const activeSchedule: ActiveCpSpan[] = orderedActive.map((t, i) => {
    const next = orderedActive[i + 1];
    const fitId = t.source.startsWith("cp_fit:") ? Number(t.source.slice("cp_fit:".length)) : null;
    const linked = fitId !== null && Number.isFinite(fitId) ? fitById.get(fitId) ?? null : null;
    const wpRow = linked
      ? wpThresholds.find((w) => w.source === `cp_fit:${linked.id}` && w.valid_from === t.valid_from) ?? null
      : wpThresholds.find((w) => w.valid_from === t.valid_from && w.source === t.source) ??
        wpThresholds.find((w) => w.valid_from === t.valid_from && !w.source.startsWith("cp_fit:")) ??
        null;
    const wp =
      linked?.fit.w_prime ??
      wpRow?.value ??
      wpThresholds.filter((w) => w.valid_from <= t.valid_from).at(-1)?.value ??
      null;
    const to = next ? next.valid_from : today >= t.valid_from ? today : t.valid_from;
    const model: CpModelKind = linked
      ? linked.request.model
      : isGcSource(t.source)
        ? "gc"
        : "manual";
    return {
      thresholdId: t.id,
      wPrimeThresholdId: wpRow?.id ?? null,
      fitId: linked?.id ?? null,
      model,
      cp: t.value,
      wPrime: wp,
      pmax: linked?.fit.pmax ?? null,
      from: t.valid_from,
      to,
      isCurrent: i === orderedActive.length - 1,
    };
  });

  // Collect ALL active spans referencing each fitId (supports split-applied fits).
  const activeSpansByFit = new Map<number, ActiveCpSpan[]>();
  for (const span of activeSchedule) {
    if (span.fitId !== null) {
      const list = activeSpansByFit.get(span.fitId) ?? [];
      list.push(span);
      activeSpansByFit.set(span.fitId, list);
    }
  }

  const entries: CpTimelineEntry[] = [];

  for (const f of fits) {
    if (f.sport !== sport) continue;
    const spans = activeSpansByFit.get(f.id) ?? [];
    const primary = spans[0] ?? null;
    const effDates = f.fit.efforts
      .filter((e) => !e.excluded && e.date)
      .map((e) => e.date!)
      .sort();
    const dataFrom =
      f.request.from && f.request.from !== "2000-01-01"
        ? f.request.from
        : effDates[0] ?? primary?.from ?? today;
    const dataTo = f.request.to ?? effDates[effDates.length - 1] ?? dataFrom;

    entries.push({
      key: `fit:${f.id}`,
      fitId: f.id,
      sport: f.sport,
      subSport: f.sub_sport,
      model: f.request.model,
      source: `cp_fit:${f.id}`,
      cp: f.fit.cp,
      wPrime: f.fit.w_prime,
      pmax: f.fit.pmax,
      dataFrom,
      dataTo: dataTo >= dataFrom ? dataTo : dataFrom,
      createdAt: f.created_at,
      activeFrom: primary?.from ?? null,
      activeTo: primary?.to ?? null,
      activeSpans: spans,
      thresholdId: primary?.thresholdId ?? null,
      wPrimeThresholdId: primary?.wPrimeThresholdId ?? null,
      spannedLaterGroups: [],
    });
  }

  // Include GC-imported and manually entered CP thresholds (and thresholds whose fit was deleted).
  for (const span of activeSchedule) {
    if (span.fitId !== null) continue;
    const t = orderedActive.find((x) => x.id === span.thresholdId);
    entries.push({
      key: `${span.model}:${span.thresholdId ?? span.from}`,
      fitId: null,
      sport: t?.sport ?? sport,
      subSport: t?.sub_sport ?? null,
      model: span.model,
      source: t?.source ?? (span.model === "gc" ? "goldencheetah" : "manual"),
      cp: span.cp,
      wPrime: span.wPrime,
      pmax: null,
      dataFrom: span.from,
      dataTo: span.to,
      createdAt: 0,
      activeFrom: span.from,
      activeTo: span.to,
      activeSpans: [span],
      thresholdId: span.thresholdId,
      wPrimeThresholdId: span.wPrimeThresholdId,
      spannedLaterGroups: [],
    });
  }

  entries.sort((a, b) => {
    const da = a.activeFrom ?? a.dataFrom;
    const db = b.activeFrom ?? b.dataFrom;
    if (da !== db) return da.localeCompare(db);
    const rankDiff = cpModelRank(a.model) - cpModelRank(b.model);
    if (rankDiff !== 0) return rankDiff;
    return b.createdAt - a.createdAt;
  });

  const groups = groupOverlappingEntries(entries);
  return { activeSchedule, entries, groups };
}

function padDateRange(dates: Date[], now = new Date()): [Date, Date] {
  if (dates.length === 0) {
    return [new Date(now.getFullYear(), 0, 1), now];
  }
  let lo = dates[0].getTime();
  let hi = dates[0].getTime();
  for (const d of dates) {
    const t = d.getTime();
    if (t < lo) lo = t;
    if (t > hi) hi = t;
  }
  const spanMs = Math.max(86_400_000 * 30, hi - lo);
  const padMs = spanMs * 0.04;
  return [new Date(lo - padMs), new Date(hi + padMs)];
}

/** Full padded date bounds covering every active span and timeline entry. */
export function computeFullTimelineBounds(
  activeSchedule: ActiveCpSpan[],
  entries: CpTimelineEntry[],
  now = new Date(),
): [Date, Date] {
  const dates: Date[] = [];
  for (const s of activeSchedule) {
    dates.push(parseDate(s.from), parseDate(s.to));
  }
  for (const e of entries) {
    dates.push(parseDate(e.dataFrom), parseDate(e.dataTo));
  }
  return padDateRange(dates, now);
}

/**
 * Default initial Gantt timeline bounds:
 * 1. Full range contained by saved CP fits (data spans + their active spans) when fits exist.
 * 2. Otherwise, all entries/spans strictly after 1900 (so GoldenCheetah's 1900-01-01 baseline
 *    sentinel does not stretch an otherwise recent timeline across a century).
 * 3. Fallback to the full bounds across all entries.
 */
export function computeInitialTimelineBounds(
  activeSchedule: ActiveCpSpan[],
  entries: CpTimelineEntry[],
  now = new Date(),
): [Date, Date] {
  const fitDates: Date[] = [];
  for (const e of entries) {
    if (e.fitId === null) continue;
    fitDates.push(parseDate(e.dataFrom), parseDate(e.dataTo));
    for (const sp of e.activeSpans) {
      fitDates.push(parseDate(sp.from), parseDate(sp.to));
    }
  }
  if (fitDates.length > 0) {
    return padDateRange(fitDates, now);
  }

  const modernDates: Date[] = [];
  const pushModern = (d: string) => {
    if (d > "1900-12-31") modernDates.push(parseDate(d));
  };
  for (const s of activeSchedule) {
    pushModern(s.from);
    pushModern(s.to);
  }
  for (const e of entries) {
    pushModern(e.dataFrom);
    pushModern(e.dataTo);
  }
  if (modernDates.length > 0) {
    return padDateRange(modernDates, now);
  }

  return computeFullTimelineBounds(activeSchedule, entries, now);
}

/** Clips a projected `[x0, x1]` bar interval to `[0, width]` for zoomed Gantt rendering. */
export function clampBarRect(
  x0: number,
  x1: number,
  width: number,
  minWidth = 6,
): { x: number; w: number; visible: boolean } {
  const hi = Math.max(x1, x0 + minWidth);
  if (hi < 0 || x0 > width) {
    return { x: 0, w: 0, visible: false };
  }
  const cx0 = Math.max(0, x0);
  const cx1 = Math.min(width, hi);
  return { x: cx0, w: Math.max(minWidth, cx1 - cx0), visible: true };
}
