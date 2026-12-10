// Pure helpers for unifying saved CP fits and manually entered CP thresholds
// into an active-CP timeline and Gantt schedule.
//
// Model preference order: eCP (extended) > 3P Morton (three_param) > 2P (two_param) > Manual.

import type { CpModel, SavedCpFit, Sport, Threshold } from "../api/bindings";
import { isoDate } from "./format";

export type CpModelKind = CpModel | "manual";

export const CP_MODEL_COLOURS: Record<CpModelKind, string> = {
  extended: "#59a14f",
  three_param: "#f28e2b",
  two_param: "#b07aa1",
  manual: "#e15759",
};

export const CP_MODEL_LABELS: Record<CpModelKind, string> = {
  extended: "eCP",
  three_param: "3P Morton",
  two_param: "2P",
  manual: "Manual",
};

/** Preference rank (lower is preferred): eCP > 3P Morton > 2P > Manual. */
export function cpModelRank(kind: CpModelKind): number {
  switch (kind) {
    case "extended":
      return 0;
    case "three_param":
      return 1;
    case "two_param":
      return 2;
    case "manual":
      return 3;
  }
}

export interface CpTimelineEntry {
  key: string;
  fitId: number | null;
  sport: Sport | null;
  subSport: string | null;
  model: CpModelKind;
  cp: number;
  wPrime: number | null;
  pmax: number | null;
  /** Data span the fit came from (or valid_from for manual entries). */
  dataFrom: string;
  dataTo: string;
  createdAt: number;
  /** Non-null when this entry is currently committed as an active dated CP threshold. */
  activeFrom: string | null;
  /** Exclusive end date (next active threshold's valid_from), or null if active through today. */
  activeTo: string | null;
  thresholdId: number | null;
  wPrimeThresholdId: number | null;
}

export interface ActiveCpSpan {
  thresholdId: number | null;
  fitId: number | null;
  model: CpModelKind;
  cp: number;
  wPrime: number | null;
  pmax: number | null;
  from: string;
  to: string;
  isCurrent: boolean;
}

/**
 * Combines saved CP fits and dated CP/W′ thresholds for a sport into:
 * - `activeSchedule`: the exact piecewise-constant active CP schedule (used for load & zones)
 * - `entries`: every saved fit and manual CP threshold with active status & data range,
 *   sorted by date and suggested preference order (`eCP > 3P > 2P > Manual`).
 */
export function buildCpTimeline(
  fits: SavedCpFit[],
  thresholds: Threshold[],
  sport: Sport,
  today = isoDate(new Date()),
): { activeSchedule: ActiveCpSpan[]; entries: CpTimelineEntry[] } {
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
    const wp =
      linked?.fit.w_prime ??
      wpThresholds.filter((w) => w.valid_from <= t.valid_from).at(-1)?.value ??
      null;
    const to = next ? next.valid_from : today >= t.valid_from ? today : t.valid_from;
    return {
      thresholdId: t.id,
      fitId: linked?.id ?? null,
      model: linked ? linked.request.model : "manual",
      cp: t.value,
      wPrime: wp,
      pmax: linked?.fit.pmax ?? null,
      from: t.valid_from,
      to,
      isCurrent: i === orderedActive.length - 1,
    };
  });

  // Map fitId -> most recent active span referencing that fit.
  const activeSpanByFit = new Map<number, ActiveCpSpan>();
  for (const span of activeSchedule) {
    if (span.fitId !== null) activeSpanByFit.set(span.fitId, span);
  }

  const entries: CpTimelineEntry[] = [];

  for (const f of fits) {
    if (f.sport !== sport) continue;
    const span = activeSpanByFit.get(f.id) ?? null;
    const effDates = f.fit.efforts
      .filter((e) => !e.excluded && e.date)
      .map((e) => e.date!)
      .sort();
    const dataFrom = f.request.from && f.request.from !== "2000-01-01"
      ? f.request.from
      : effDates[0] ?? span?.from ?? today;
    const dataTo = f.request.to ?? effDates[effDates.length - 1] ?? dataFrom;
    const wpRow = span
      ? wpThresholds.find((w) => w.source === `cp_fit:${f.id}` && w.valid_from === span.from) ?? null
      : null;

    entries.push({
      key: `fit:${f.id}`,
      fitId: f.id,
      sport: f.sport,
      subSport: f.sub_sport,
      model: f.request.model,
      cp: f.fit.cp,
      wPrime: f.fit.w_prime,
      pmax: f.fit.pmax,
      dataFrom,
      dataTo: dataTo >= dataFrom ? dataTo : dataFrom,
      createdAt: f.created_at,
      activeFrom: span?.from ?? null,
      activeTo: span?.to ?? null,
      thresholdId: span?.thresholdId ?? null,
      wPrimeThresholdId: wpRow?.id ?? null,
    });
  }

  // Include manually entered CP thresholds (and thresholds whose fit was deleted).
  for (const span of activeSchedule) {
    if (span.fitId !== null) continue;
    const t = orderedActive.find((x) => x.id === span.thresholdId);
    const wpRow = wpThresholds.find((w) => w.valid_from === span.from && !w.source.startsWith("cp_fit:")) ?? null;
    entries.push({
      key: `manual:${span.thresholdId ?? span.from}`,
      fitId: null,
      sport: t?.sport ?? sport,
      subSport: t?.sub_sport ?? null,
      model: "manual",
      cp: span.cp,
      wPrime: span.wPrime,
      pmax: null,
      dataFrom: span.from,
      dataTo: span.to,
      createdAt: 0,
      activeFrom: span.from,
      activeTo: span.to,
      thresholdId: span.thresholdId,
      wPrimeThresholdId: wpRow?.id ?? null,
    });
  }

  // Sort chronologically by start date, then preferred model order (eCP > 3P > 2P > Manual).
  entries.sort((a, b) => {
    const da = a.activeFrom ?? a.dataFrom;
    const db = b.activeFrom ?? b.dataFrom;
    if (da !== db) return da.localeCompare(db);
    const rankDiff = cpModelRank(a.model) - cpModelRank(b.model);
    if (rankDiff !== 0) return rankDiff;
    return b.createdAt - a.createdAt;
  });

  return { activeSchedule, entries };
}
